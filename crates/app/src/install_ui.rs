use crate::{
    SourceView,
    assets::{self, Asset, ExportFormat, ExportOptions},
};
use gpui::{AppContext, Context, IntoElement, PathPromptOptions, Role, div, prelude::*, rgb};
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::table_data::InstallManifest;

struct Entry {
    name: String,
    key: [u8; 16],
    size: u32,
}
pub(super) struct Catalog {
    files: Vec<Entry>,
    tags: Vec<(String, Vec<u8>)>,
}
impl Catalog {
    fn parse(bytes: &[u8]) -> io::Result<Self> {
        let manifest = InstallManifest::parse(bytes)?;
        Ok(Self {
            files: manifest
                .files
                .into_iter()
                .map(|f| Entry {
                    name: f.name.to_owned(),
                    key: f.content_key.try_into().unwrap(),
                    size: f.size,
                })
                .collect(),
            tags: manifest
                .tags
                .into_iter()
                .map(|t| (t.name.to_owned(), t.mask.to_vec()))
                .collect(),
        })
    }
    fn matches(
        &self,
        index: usize,
        tag: Option<usize>,
        query: &crate::search_filter::Matcher,
    ) -> bool {
        tag.is_none_or(|t| self.tags[t].1[index / 8] & (1 << (7 - index % 8)) != 0)
            && query.matches(&self.files[index].name)
    }
}
impl SourceView {
    pub(super) fn clear_install(&mut self) {
        self.install_catalog = None;
        self.install_page = 0;
        self.install_tag = None;
        self.install_selected.clear();
    }
    pub(super) fn load_install(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(build) = self.active_build.clone() else {
            return;
        };
        self.loading = true;
        self.error = None;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let bytes = build.install_manifest(&token)?;
                    let catalog = Catalog::parse(&bytes)?;
                    if token.load(Ordering::Relaxed) {
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "Install read cancelled",
                        ));
                    }
                    let asset = Asset::inspect(
                        0,
                        bytes,
                        Some("install-manifest.bin"),
                        false,
                        &[],
                        |_| None,
                        |_| Err(io::Error::other("No dependent files")),
                    );
                    Ok::<_, io::Error>((Arc::new(catalog), asset))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok((catalog, asset)) => {
                        view.clear_install();
                        view.reset_category();
                        view.selected.clear();
                        view.clear_filter();
                        view.catalog = None;
                        view.clear_inspection();
                        view.install_catalog = Some(catalog);
                        view.inspected = Some(asset);
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn inspect_install(&mut self, index: u32, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let (Some(build), Some(catalog)) =
            (self.active_build.clone(), self.install_catalog.clone())
        else {
            return;
        };
        if index as usize >= catalog.files.len() {
            return;
        }
        let locale = self.locale;
        let list = self.listfile.clone();
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let entry = &catalog.files[index as usize];
                    build
                        .install_file(entry.key, entry.size, &token)
                        .map(|bytes| {
                            Asset::inspect(
                                0,
                                bytes,
                                Some(&entry.name),
                                false,
                                &[],
                                |name| build.resolve_name(name, list.as_deref()),
                                |id| build.read_file(id, locale, &token),
                            )
                        })
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(asset) => {
                        view.clear_inspection();
                        view.inspected = Some(asset);
                        view.compact_preview = true;
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn export_install(&mut self, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading || self.install_selected.is_empty() {
            return;
        }
        let (Some(build), Some(catalog)) =
            (self.active_build.clone(), self.install_catalog.clone())
        else {
            return;
        };
        let items = self
            .install_selected
            .iter()
            .filter_map(|&i| {
                let entry = catalog.files.get(i as usize)?;
                Some((i, ExportFormat::Raw.filename(i, Some(&entry.name))))
            })
            .collect();
        let options = ExportOptions {
            format: ExportFormat::Raw,
            level: 0,
            mask: 15,
            overwrite: self.overwrite,
        };
        let receiver = dir.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.t("Export install files to directory").into()),
            })
        });
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        self.batch_status = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(r) => match r.await {
                    Ok(Ok(paths)) => Ok(paths.and_then(|p| p.into_iter().next())),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                },
                None => Ok(dir),
            };
            let result = match picked {
                Ok(Some(dir)) => Ok(Some(
                    cx.background_spawn(async move {
                        assets::batch(&dir, items, options, &token, |i| {
                            let entry = &catalog.files[i as usize];
                            build.install_file(entry.key, entry.size, &token)
                        })
                    })
                    .await,
                )),
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(Some(report)) => {
                        view.install_selected = report.retry.into_iter().collect();
                        view.batch_status = Some(crate::i18n::Notice::new(
                            "Exported {0} | Failed {1} | Cancelled {2}{3}",
                            &[
                                &report.written,
                                &report.failed,
                                &report.cancelled,
                                &report.first_failure.map_or(String::new(), |e| {
                                    format!(" | {e}").replace("FileDataID", "Install index")
                                }),
                            ],
                        ));
                    }
                    Ok(None) => {}
                    Err(e) => view.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn install_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .rounded_md()
            .bg(rgb(0x3c4147))
            .child(
                div()
                    .id("load-install")
                    .role(Role::Button)
                    .cursor_pointer()
                    .child(self.t("Load CASC install manifest"))
                    .on_click(cx.listener(|view, _, _, cx| view.load_install(cx))),
            );
        if let Some(catalog) = &self.install_catalog {
            let query = crate::search_filter::Matcher::new(
                self.search_query.trim(),
                self.prefs.regex_filters,
            );
            let matched =
                (0..catalog.files.len()).filter(|&i| catalog.matches(i, self.install_tag, &query));
            let count = matched.clone().count();
            let pages = count.div_ceil(6).max(1);
            let page = self.install_page.min(pages - 1);
            let tag = self
                .install_tag
                .map_or(self.t("All tags"), |i| catalog.tags[i].0.as_str());
            panel = panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(self.fmt(
                        "Install: {0}/{1} files | {2}/{3} | {4} selected",
                        &[
                            &count,
                            &catalog.files.len(),
                            &(page + 1),
                            &pages,
                            &self.install_selected.len(),
                        ],
                    ))
                    .child(
                        div()
                            .id("install-tag")
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(self.fmt("Tag: {0}", &[&tag]))
                            .on_click(cx.listener(|v, _, _, cx| {
                                if let Some(c) = &v.install_catalog {
                                    v.install_tag = match v.install_tag {
                                        None if !c.tags.is_empty() => Some(0),
                                        Some(i) if i + 1 < c.tags.len() => Some(i + 1),
                                        _ => None,
                                    };
                                    v.install_page = 0;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        div()
                            .id("install-prev")
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(self.t("Previous"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.install_page = page.saturating_sub(1);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("install-next")
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(self.t("Next"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.install_page = (page + 1).min(pages - 1);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("install-export")
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(self.t("Export selected RAW"))
                            .on_click(cx.listener(|v, _, _, cx| v.export_install(None, cx))),
                    )
                    .child(
                        div()
                            .id("install-close")
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(self.t("Close"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.clear_install();
                                cx.notify();
                            })),
                    ),
            );
            panel = panel.children(matched.skip(page * 6).take(6).map(|i| {
                let entry = &catalog.files[i];
                let id = i as u32;
                let selected = self.install_selected.contains(&id);
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .id(("install-select", i))
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(if selected { "[x]" } else { "[ ]" })
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if !v.install_selected.remove(&id) {
                                    v.install_selected.insert(id);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id(("install-file", i))
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(self.fmt("{0} ({1} bytes)", &[&entry.name, &entry.size]))
                            .on_click(cx.listener(move |v, _, _, cx| v.inspect_install(id, cx))),
                    )
            }));
        }
        panel
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_and_names_preserve_manifest_indices() {
        let mut bytes = b"IN\x01\x10\x00\x01\x00\x00\x00\x02win\x00\x00\x01\x40".to_vec();
        for name in ["a.txt", "b.txt"] {
            bytes.extend(name.as_bytes());
            bytes.push(0);
            bytes.extend([1; 16]);
            bytes.extend(3u32.to_be_bytes());
        }
        let catalog = Catalog::parse(&bytes).unwrap();
        assert!(!catalog.matches(0, Some(0), &crate::search_filter::Matcher::new("", false)));
        assert!(catalog.matches(
            1,
            Some(0),
            &crate::search_filter::Matcher::new("b.txt", false)
        ));
        assert!(!catalog.matches(
            1,
            Some(0),
            &crate::search_filter::Matcher::new("a.txt", false)
        ));
    }
}
