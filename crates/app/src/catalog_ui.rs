//! Model catalogs built on matching local DBD definitions and verified CASC DB2 files.
use crate::{SourceView, sources::ActiveBuild};
use gpui::{AppContext, Context, IntoElement, PathPromptOptions, Role, div, prelude::*, rgb};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::{
    catalog::{CatalogKind, Table, build_catalog},
    wdc::Wdc,
};
use wow_export_storage::listfile::Listfile;

pub(super) struct TableContext<'a> {
    pub(super) build: &'a ActiveBuild,
    pub(super) list: &'a Listfile,
    pub(super) dir: Option<&'a Path>,
    pub(super) cache: Option<&'a Path>,
    pub(super) version: Option<&'a str>,
    pub(super) locale: u32,
    pub(super) cancel: &'a AtomicBool,
}
pub(super) fn read_table(
    context: &TableContext,
    table: &str,
    fields: &[&str],
) -> io::Result<Table> {
    let TableContext {
        build,
        list,
        dir,
        cache,
        version,
        locale,
        cancel,
    } = context;
    let (version, locale) = (*version, *locale);
    if cancel.load(Ordering::Relaxed) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "catalog cancelled",
        ));
    }
    let name = format!("dbfilesclient/{table}.db2");
    let id = build
        .resolve_name(&name, Some(list))
        .ok_or_else(|| io::Error::other(format!("Listfile missing {name}")))?;
    let bytes = build.read_file(id, locale, cancel)?;
    let decoded = Wdc::parse(&bytes).map_err(|e| io::Error::other(format!("{table}: {e}")))?;
    let schema = crate::schema_source::load(
        table,
        version,
        Some(decoded.layout_hash),
        *dir,
        *cache,
        cancel,
    )
    .map_err(|e| io::Error::other(format!("{table}: {e}")))?;
    let indices = fields
        .iter()
        .map(|name| {
            schema
                .fields
                .iter()
                .position(|f| f.name == *name)
                .ok_or_else(|| io::Error::other(format!("{table}: missing column {name}")))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let mut rows = BTreeMap::new();
    let mut allocated = 0usize;
    decoded.visit_typed(&schema, |id, values| {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "catalog cancelled",
            ));
        }
        if rows.len() >= 1_000_000 {
            return Err(io::Error::other("catalog row limit exceeded"));
        }
        let projected = indices
            .iter()
            .map(|&i| values[i].clone())
            .collect::<Vec<_>>();
        allocated = allocated
            .checked_add(projected.iter().map(String::len).sum())
            .ok_or_else(|| io::Error::other("catalog memory limit exceeded"))?;
        if allocated > 128 * 1024 * 1024 {
            return Err(io::Error::other("catalog projection exceeds memory limit"));
        }
        rows.insert(id, projected);
        Ok(())
    })?;
    Ok(rows)
}

impl SourceView {
    pub(super) fn schema_directory(&self) -> Option<PathBuf> {
        self.schema_dir.clone().or_else(|| {
            self.installation
                .as_ref()
                .map(|p| p.join("definitions"))
                .filter(|p| p.is_dir())
        })
    }

    pub(super) fn choose_schema_directory(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.t("Select local WoWDBDefs directory").into()),
        });
        self.loading = true;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                Ok(Ok(None)) => Ok(None),
                Ok(Err(e)) => Err(e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                match picked {
                    Ok(Some(path)) => {
                        view.prefs.remember_schema(&path);
                        view.schema_dir = Some(path);
                    }
                    Ok(None) => {}
                    Err(e) => view.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn load_catalog(
        &mut self,
        kind: CatalogKind,
        force_pick: bool,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        let Some(build) = self.active_build.clone() else {
            return;
        };
        if matches!(build, ActiveBuild::Mpq(_)) {
            self.error = Some("Modern DB2 catalogs require a CASC build".into());
            cx.notify();
            return;
        }
        let Some(list) = self.listfile.clone() else {
            self.error = Some("Import the CASC listfile before loading game catalogs".into());
            cx.notify();
            return;
        };
        let current = if force_pick {
            None
        } else {
            self.schema_directory()
        };
        let cache = self.prefs.schema_cache();
        let receiver = force_pick.then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.t("Select local WoWDBDefs directory").into()),
            })
        });
        let version = if self.builds.len() == 1 {
            Some(self.builds[0].version.clone())
        } else {
            None
        };
        let locale = self.locale;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                    Ok(Ok(None)) => Ok(None),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                },
                None => Ok(current),
            };
            let result = match picked {
                Ok(None) if force_pick => Ok(None),
                Ok(path) => {
                    cx.background_spawn(async move {
                        build_catalog(kind, |table, fields| {
                            read_table(
                                &TableContext {
                                    build: &build,
                                    list: &list,
                                    dir: path.as_deref(),
                                    cache: cache.as_deref(),
                                    version: version.as_deref(),
                                    locale,
                                    cancel: &token,
                                },
                                table,
                                fields,
                            )
                        })
                        .map(|catalog| Some((path, catalog)))
                        .map_err(|e| e.to_string())
                    })
                    .await
                }
                Err(e) => Err(e),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(Some((path, catalog))) => {
                        if force_pick && let Some(path) = path {
                            view.prefs.remember_schema(&path);
                            view.schema_dir = Some(path);
                        }
                        view.clear_install();
                        view.reset_category();
                        view.selected.clear();
                        view.clear_filter();
                        view.catalog = Some(catalog);
                        view.catalog_page = 0;
                    }
                    Ok(None) => {}
                    Err(e) => view.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn catalog_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel =
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_1()
                .rounded_md()
                .bg(rgb(0x3c4147))
                .child(
                    div().flex().flex_wrap().gap_1().children(
                        [
                            CatalogKind::Characters,
                            CatalogKind::Creatures,
                            CatalogKind::Items,
                            CatalogKind::ItemSets,
                            CatalogKind::Decor,
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, kind)| {
                            div()
                                .id(("catalog-kind", i))
                                .role(Role::Button)
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(0x22b549))
                                .cursor_pointer()
                                .child(self.t(kind.title()))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.load_catalog(kind, false, cx)
                                }))
                        }),
                    ),
                );
        if let Some(catalog) = &self.catalog {
            let kind = catalog.kind;
            let matcher = crate::search_filter::Matcher::new(
                self.search_query.trim(),
                self.prefs.regex_filters,
            );
            let matches = |entry: &&wow_export_core::catalog::Entry| {
                matcher.empty()
                    || matcher.matches(&entry.name)
                    || matcher.matches_id(entry.id)
                    || entry.models.iter().any(|&id| matcher.matches_id(id))
                    || entry.item_members.iter().any(|&id| matcher.matches_id(id))
            };
            let count = catalog.entries.iter().filter(matches).count();
            let pages = count.div_ceil(5).max(1);
            let page = self.catalog_page.min(pages - 1);
            panel =
                panel.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(self.fmt(
                            "{0}: {1}/{2} entries | {3} missing links | {4}/{5}",
                            &[
                                &self.t(kind.title()),
                                &count,
                                &catalog.entries.len(),
                                &catalog.missing_links,
                                &(page + 1),
                                &pages,
                            ],
                        ))
                        .child(
                            div()
                                .id("catalog-prev")
                                .role(Role::Button)
                                .cursor_pointer()
                                .child(self.t("Previous"))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.catalog_page = page.saturating_sub(1);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("catalog-next")
                                .role(Role::Button)
                                .cursor_pointer()
                                .child(self.t("Next"))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.catalog_page = (page + 1).min(pages - 1);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("catalog-schema")
                                .role(Role::Button)
                                .cursor_pointer()
                                .child(self.t("Change DBD folder"))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.load_catalog(kind, true, cx)
                                })),
                        )
                        .child(
                            div()
                                .id("catalog-close")
                                .role(Role::Button)
                                .cursor_pointer()
                                .child(self.t("Close catalog"))
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.catalog = None;
                                    cx.notify();
                                })),
                        ),
                );
            for warning in &catalog.warnings {
                panel = panel.child(
                    div()
                        .text_sm()
                        .text_color(rgb(0xefab85))
                        .child(self.t(warning).to_owned()),
                );
            }
            panel = panel.children(
                catalog
                    .entries
                    .iter()
                    .filter(matches)
                    .skip(page * 5)
                    .take(5)
                    .enumerate()
                    .map(|(i, entry)| {
                        let mut row = div().flex().flex_wrap().gap_1().child(self.fmt(
                            "{0} [{1}] display {2} | {3} models / {4} textures",
                            &[
                                &entry.name,
                                &entry.id,
                                &entry.display_id,
                                &entry.models.len(),
                                &entry.textures.iter().filter(|&&id| id != 0).count(),
                            ],
                        ));
                        if !entry.item_members.is_empty() {
                            row = row.child(self.fmt(
                                "{0} member items: {1}",
                                &[
                                    &entry.item_members.len(),
                                    &format!("{:?}", entry.item_members),
                                ],
                            ));
                        }
                        for (j, &id) in entry.models.iter().take(8).enumerate() {
                            let character = entry.character_model.map(|model| {
                                (model, (kind == CatalogKind::Characters).then_some(entry.id))
                            });
                            let npc_display = (kind == CatalogKind::Creatures)
                                .then_some((entry.display_id, entry.id));
                            let variants = if entry.creature_variants {
                                entry.textures.clone()
                            } else {
                                Vec::new()
                            };
                            row = row.child(
                                div()
                                    .id(("catalog-model", i * 16 + j))
                                    .role(Role::Button)
                                    .px_1()
                                    .bg(rgb(0x22b549))
                                    .cursor_pointer()
                                    .child(self.fmt("Model {0}", &[&id]))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.inspect_variant(
                                            id,
                                            None,
                                            variants.clone(),
                                            character,
                                            npc_display,
                                            cx,
                                        )
                                    })),
                            );
                        }
                        for (j, &id) in entry
                            .textures
                            .iter()
                            .filter(|&&id| id != 0)
                            .take(4)
                            .enumerate()
                        {
                            row = row.child(
                                div()
                                    .id(("catalog-texture", i * 16 + j))
                                    .role(Role::Button)
                                    .px_1()
                                    .bg(rgb(0x3c4147))
                                    .cursor_pointer()
                                    .child(self.fmt("Texture {0}", &[&id]))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.inspect_resource(id, cx)
                                    })),
                            );
                        }
                        row
                    }),
            );
        }
        panel
    }
}
