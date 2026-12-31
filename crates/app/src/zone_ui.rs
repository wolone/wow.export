//! Native zone directory, phase selection, rendered map and PNG export.
use crate::{
    SourceView, assets,
    catalog_ui::{TableContext, read_table},
    sources::ActiveBuild,
};
use gpui::{
    AppContext, Context, IntoElement, ObjectFit, PathPromptOptions, RenderImage, Role, Window, div,
    img, prelude::*, px, rgb,
};
use image::{Frame, RgbaImage};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::{
    blp::{write_png, write_webp},
    zone::{self, Phase, Zone},
};

pub(super) struct ZonePreview {
    pub area: u32,
    pub phase: u32,
    pub source: Arc<RgbaImage>,
    pub image: Arc<RenderImage>,
    loaded: usize,
    missing: usize,
    overlay_unavailable: bool,
}
fn zone_filename(zone: &Zone, phase: &Phase, webp: bool) -> String {
    fn component(name: &str) -> String {
        let value = name
            .chars()
            .filter(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '_' | '-') || c.is_ascii_whitespace()
            })
            .map(|c| if c.is_ascii_whitespace() { '_' } else { c })
            .take(64)
            .collect::<String>();
        if value.is_empty() {
            "unknown".into()
        } else {
            value
        }
    }
    let suffix = if phase.id == 0 {
        String::new()
    } else {
        format!("_Phase{}", phase.id)
    };
    format!(
        "Zone_{}_{}_{}{}.{}",
        zone.id,
        component(&zone.name),
        component(&zone.internal_name),
        suffix,
        if webp { "webp" } else { "png" }
    )
}
fn export_zone_batch(
    dir: &Path,
    items: &[(Zone, Phase)],
    context: &TableContext<'_>,
    webp: bool,
    overwrite: bool,
) -> assets::BatchReport {
    let mut report = assets::BatchReport::default();
    for (entry, phase) in items {
        if context.cancel.load(Ordering::Relaxed) {
            report.cancelled += 1;
            report.retry.push(entry.id);
            continue;
        }
        let result = (|| -> io::Result<()> {
            // Export full map art and overlays, independent of preview visibility.
            let plan = zone::load_plan(
                entry.ui_map,
                phase,
                zone::Options::default(),
                |table, fields| read_table(context, table, fields),
            )?;
            let rendered = zone::render(&plan, context.cancel, |id| {
                context.build.read_file(id, context.locale, context.cancel)
            })?;
            assets::write_atomic(
                &dir.join(zone_filename(entry, phase, webp)),
                overwrite,
                context.cancel,
                |f| {
                    if webp {
                        write_webp(&rendered.image, f)
                    } else {
                        write_png(&rendered.image, f)
                    }
                    .map_err(io::Error::other)
                },
            )
        })();
        match result {
            Ok(()) => report.written += 1,
            Err(e) => {
                report.retry.push(entry.id);
                if context.cancel.load(Ordering::Relaxed) {
                    report.cancelled += 1;
                } else {
                    report.failed += 1;
                    if report.first_failure.is_none() {
                        report.first_failure = Some(format!("Zone {}: {e}", entry.id));
                    }
                }
            }
        }
    }
    report
}
impl SourceView {
    fn clear_zone_preview(&mut self) {
        if let Some(preview) = self.zone_preview.take() {
            self.retired_images.push(preview.image);
        }
    }
    pub(super) fn clear_zones(&mut self) {
        self.clear_zone_preview();
        self.zone_catalog = None;
        self.zone_selected.clear();
        self.zone_area = None;
        self.zone_phase = None;
        self.zone_page = 0;
        self.zone_expansion = None;
        self.zone_menu_open = false;
    }
    pub(super) fn load_zones(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let (Some(build), Some(list)) = (self.active_build.clone(), self.listfile.clone()) else {
            self.error = Some("Load Listfile before selecting a resource category".into());
            cx.notify();
            return;
        };
        if matches!(build, ActiveBuild::Mpq(_)) {
            return;
        }
        let dir = self.schema_directory();
        let cache = self.prefs.schema_cache();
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
            let result = cx
                .background_spawn(async move {
                    let context = TableContext {
                        build: &build,
                        list: &list,
                        dir: dir.as_deref(),
                        cache: cache.as_deref(),
                        version: version.as_deref(),
                        locale,
                        cancel: &token,
                    };
                    zone::load_catalog(|table, fields| read_table(&context, table, fields))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(zones) => {
                        view.select_raw_section(cx);
                        view.zone_catalog = Some(Arc::new(zones));
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn select_zone(&mut self, id: u32, phase: Option<u32>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(entry) = self
            .zone_catalog
            .as_ref()
            .and_then(|zones| zones.iter().find(|z| z.id == id))
        else {
            return;
        };
        let Some(phase) = phase
            .and_then(|phase| entry.phases.iter().find(|p| p.id == phase))
            .or_else(|| entry.phases.first())
            .cloned()
        else {
            self.error = Some("No map art available for this zone".into());
            self.clear_zone_preview();
            self.zone_area = Some(id);
            self.zone_phase = None;
            cx.notify();
            return;
        };
        let ui_map = entry.ui_map;
        let options = self.zone_options;
        let (Some(build), Some(list)) = (self.active_build.clone(), self.listfile.clone()) else {
            return;
        };
        let dir = self.schema_directory();
        let cache = self.prefs.schema_cache();
        let version = if self.builds.len() == 1 {
            Some(self.builds[0].version.clone())
        } else {
            None
        };
        let locale = self.locale;
        self.clear_zone_preview();
        self.zone_area = Some(id);
        self.zone_phase = Some(phase.id);
        if let Some(selected) = self.zone_selected.get_mut(&id) {
            *selected = phase.id;
        }
        self.zone_menu_open = false;
        self.loading = true;
        self.error = None;
        self.export_status = None;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let context = TableContext {
                        build: &build,
                        list: &list,
                        dir: dir.as_deref(),
                        cache: cache.as_deref(),
                        version: version.as_deref(),
                        locale,
                        cancel: &token,
                    };
                    let plan = zone::load_plan(ui_map, &phase, options, |table, fields| {
                        read_table(&context, table, fields)
                    })?;
                    let rendered =
                        zone::render(&plan, &token, |id| build.read_file(id, locale, &token))?;
                    let mut preview = image::imageops::thumbnail(&rendered.image, 1024, 1024);
                    for pixel in preview.pixels_mut() {
                        pixel.0.swap(0, 2);
                    }
                    Ok::<_, std::io::Error>(ZonePreview {
                        area: id,
                        phase: phase.id,
                        source: Arc::new(rendered.image),
                        image: Arc::new(RenderImage::new([Frame::new(preview)])),
                        loaded: rendered.loaded,
                        missing: rendered.missing,
                        overlay_unavailable: plan.overlay_unavailable,
                    })
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(preview) => {
                        view.zone_preview = Some(preview);
                        view.compact_preview = true;
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn export_zone_png(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(preview) = self.zone_preview.as_ref() else {
            return;
        };
        let source = preview.source.clone();
        let overwrite = self.overwrite;
        let suggested = format!("zone_{}_phase_{}.png", preview.area, preview.phase);
        let receiver = path.is_none().then(|| {
            let dir = std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .map(|p| p.join("Documents"))
                .filter(|p| p.is_dir())
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            cx.prompt_for_new_path(&dir, Some(&suggested))
        });
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        self.export_status = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(r) => match r.await {
                    Ok(Ok(p)) => Ok(p),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                },
                None => Ok(path),
            };
            let result = match picked {
                Ok(Some(path)) => {
                    cx.background_spawn(async move {
                        assets::write_atomic(&path, overwrite, &token, |f| {
                            write_png(&source, f).map_err(std::io::Error::other)
                        })
                        .map(|()| Some(path))
                        .map_err(|e| e.to_string())
                    })
                    .await
                }
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(Some(path)) => {
                        view.export_status =
                            Some(crate::i18n::Notice::new("Exported {0}", &[&path.display()]))
                    }
                    Ok(None) => {}
                    Err(e) => view.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn toggle_zone_selection(&mut self, id: u32, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if self.zone_selected.remove(&id).is_none()
            && let Some(entry) = self
                .zone_catalog
                .as_ref()
                .and_then(|zones| zones.iter().find(|z| z.id == id))
        {
            let phase = if self.zone_area == Some(id) {
                self.zone_phase
                    .and_then(|phase| entry.phases.iter().find(|p| p.id == phase))
            } else {
                None
            }
            .or_else(|| entry.phases.first());
            if let Some(phase) = phase {
                self.zone_selected.insert(id, phase.id);
            }
        }
        cx.notify();
    }
    pub(super) fn export_selected_zones(&mut self, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let (Some(build), Some(list), Some(zones)) = (
            self.active_build.clone(),
            self.listfile.clone(),
            self.zone_catalog.as_ref(),
        ) else {
            return;
        };
        let items: Vec<_> = zones
            .iter()
            .filter_map(|zone| {
                let id = self.zone_selected.get(&zone.id)?;
                let phase = zone.phases.iter().find(|p| p.id == *id)?;
                Some((zone.clone(), phase.clone()))
            })
            .collect();
        if items.is_empty() {
            return;
        }
        let schema_dir = self.schema_directory();
        let cache = self.prefs.schema_cache();
        let version = if self.builds.len() == 1 {
            Some(self.builds[0].version.clone())
        } else {
            None
        };
        let locale = self.locale;
        let webp = self.zone_batch_webp;
        let overwrite = self.overwrite;
        let receiver = dir.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.t("Select zone export directory").into()),
            })
        });
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        self.export_status = None;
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
                        let context = TableContext {
                            build: &build,
                            list: &list,
                            dir: schema_dir.as_deref(),
                            cache: cache.as_deref(),
                            version: version.as_deref(),
                            locale,
                            cancel: &token,
                        };
                        export_zone_batch(&dir, &items, &context, webp, overwrite)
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
                        view.export_status = Some(crate::i18n::Notice::new(
                            "Exported {0} | Failed {1} | Cancelled {2}{3}",
                            &[
                                &report.written,
                                &report.failed,
                                &report.cancelled,
                                &report
                                    .first_failure
                                    .map_or(String::new(), |e| format!(" | {e}")),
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
    pub(super) fn set_zone_options(&mut self, options: zone::Options, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.zone_options = options;
        if let Some(area) = self.zone_area {
            self.select_zone(area, self.zone_phase, cx);
        } else {
            cx.notify();
        }
    }
    pub(super) fn select_zone_expansion(&mut self, expansion: Option<u32>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.zone_expansion = expansion;
        self.zone_page = 0;
        self.zone_area = None;
        self.zone_phase = None;
        self.clear_zone_preview();
        self.compact_preview = false;
        cx.notify();
    }
    pub(super) fn filtered_zones(&self) -> Vec<&Zone> {
        let query = self.search_query.trim().to_lowercase();
        self.zone_catalog
            .as_ref()
            .into_iter()
            .flat_map(|zones| zones.iter())
            .filter(|zone| {
                (self.zone_expansion.is_none() || self.zone_expansion == Some(zone.expansion))
                    && (query.is_empty()
                        || query.parse::<u32>().is_ok_and(|id| id == zone.id)
                        || zone.label.to_lowercase().contains(&query))
            })
            .collect()
    }
    pub(super) fn zone_workspace(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let zones = self.filtered_zones();
        let pages = zones.len().max(1).div_ceil(80);
        let page = self.zone_page.min(pages - 1);
        let wide = crate::wide_workspace(window.viewport_size().width);
        let button = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .role(Role::Button)
                .px_2()
                .py_2()
                .rounded_md()
                .bg(rgb(if active { 0x22b549 } else { 0x3c4147 }))
                .cursor_pointer()
                .child(self.t(label))
        };
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .gap_2()
            .when(wide || !self.compact_preview, |p| {
                p.child(
                    div()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .min_w_0()
                        .gap_2()
                        .p_2()
                        .when(wide, |p| {
                            p.w(window.viewport_size().width * 0.33).flex_shrink_0()
                        })
                        .when(!wide, |p| p.flex_1())
                        .child(div().text_lg().child(self.t("Zones")))
                        .child(self.expansion_buttons(
                            "zone-expansion-buttons",
                            self.zone_expansion,
                            SourceView::select_zone_expansion,
                            cx,
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(self.fmt(
                                    "{0} zones | Page {1}/{2}",
                                    &[&zones.len(), &(page + 1), &pages],
                                ))
                                .child(button("zone-prev", "Previous", page > 0).on_click(
                                    cx.listener(move |view, _, _, cx| {
                                        view.zone_page = page.saturating_sub(1);
                                        cx.notify();
                                    }),
                                ))
                                .child(button("zone-next", "Next", page + 1 < pages).on_click(
                                    cx.listener(move |view, _, _, cx| {
                                        view.zone_page = (page + 1).min(pages - 1);
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .items_center()
                                .child(self.fmt("Selected zones {0}", &[&self.zone_selected.len()]))
                                .child(
                                    button(
                                        "zones-clear",
                                        "Clear selection",
                                        !self.zone_selected.is_empty(),
                                    )
                                    .on_click(cx.listener(
                                        |view, _, _, cx| {
                                            if !view.loading {
                                                view.zone_selected.clear();
                                                cx.notify();
                                            }
                                        },
                                    )),
                                )
                                .child(
                                    button("zones-format-png", "PNG", !self.zone_batch_webp)
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            if !view.loading {
                                                view.zone_batch_webp = false;
                                                cx.notify();
                                            }
                                        })),
                                )
                                .child(
                                    button("zones-format-webp", "WebP", self.zone_batch_webp)
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            if !view.loading {
                                                view.zone_batch_webp = true;
                                                cx.notify();
                                            }
                                        })),
                                )
                                .child(
                                    button(
                                        "zones-export",
                                        "Export selected zones",
                                        !self.zone_selected.is_empty(),
                                    )
                                    .on_click(cx.listener(
                                        |view, _, _, cx| view.export_selected_zones(None, cx),
                                    )),
                                ),
                        )
                        .when(!wide, |p| {
                            p.when_some(self.export_status.as_ref(), |p, status| {
                                p.child(status.render(self.prefs.language))
                            })
                        })
                        .child(
                            div()
                                .id("zone-list")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .children(zones.into_iter().skip(page * 80).take(80).map(|zone| {
                                    let id = zone.id;
                                    div()
                                        .id(("zone-row", id as usize))
                                        .role(Role::Button)
                                        .cursor_pointer()
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(if self.zone_area == Some(id) {
                                            0x2c563d
                                        } else {
                                            0x3c4147
                                        }))
                                        .hover(|s| s.bg(rgb(0x22b549)))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .when(!zone.phases.is_empty(), |p| {
                                                    p.child(
                                                        div()
                                                            .id(("zone-selected", id as usize))
                                                            .role(Role::Button)
                                                            .cursor_pointer()
                                                            .px_1()
                                                            .text_sm()
                                                            .child(
                                                                if self
                                                                    .zone_selected
                                                                    .contains_key(&id)
                                                                {
                                                                    "[x]"
                                                                } else {
                                                                    "[ ]"
                                                                },
                                                            )
                                                            .on_click(cx.listener(
                                                                move |view, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    view.toggle_zone_selection(
                                                                        id, cx,
                                                                    );
                                                                },
                                                            )),
                                                    )
                                                })
                                                .when_some(
                                                    self.expansion_icons
                                                        .get(zone.expansion as usize)
                                                        .and_then(Option::as_ref),
                                                    |p, image| {
                                                        p.child(
                                                            img(image.clone())
                                                                .w(px(20.))
                                                                .h(px(20.))
                                                                .object_fit(ObjectFit::Contain),
                                                        )
                                                    },
                                                )
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .truncate()
                                                        .child(zone.label.clone()),
                                                ),
                                        )
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.select_zone(id, None, cx)
                                        }))
                                })),
                        ),
                )
            })
            .when(wide || self.compact_preview, |p| {
                p.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_2()
                        .when_some(
                            self.zone_area.and_then(|id| {
                                self.zone_catalog
                                    .as_ref()
                                    .and_then(|zones| zones.iter().find(|z| z.id == id))
                            }),
                            |p, zone| {
                                p.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .child(zone.label.clone()),
                                        )
                                        .when(zone.phases.len() > 1, |p| {
                                            p.child(
                                                button("zone-phase-toggle", "Phase", true)
                                                    .on_click(cx.listener(|view, _, _, cx| {
                                                        view.zone_menu_open = !view.zone_menu_open;
                                                        cx.notify();
                                                    })),
                                            )
                                        }),
                                )
                                .when(self.zone_menu_open, |p| {
                                    p.child(div().flex().flex_wrap().gap_1().children(
                                        zone.phases.iter().map(|phase| {
                                            let (id, area) = (phase.id, zone.id);
                                            div()
                                                .id(("zone-phase", id as usize))
                                                .role(Role::Button)
                                                .cursor_pointer()
                                                .px_3()
                                                .py_1()
                                                .rounded_md()
                                                .bg(rgb(if self.zone_phase == Some(id) {
                                                    0x22b549
                                                } else {
                                                    0x3c4147
                                                }))
                                                .child(if id == 0 {
                                                    self.t("Default").to_owned()
                                                } else {
                                                    self.fmt("Phase {0}", &[&id])
                                                })
                                                .on_click(cx.listener(move |view, _, _, cx| {
                                                    view.select_zone(area, Some(id), cx)
                                                }))
                                        }),
                                    ))
                                })
                            },
                        )
                        .child(
                            div().flex().items_center().gap_2().flex_wrap().children(
                                [
                                    (
                                        "Show Base Map",
                                        self.zone_options.base,
                                        zone::Options {
                                            base: !self.zone_options.base,
                                            ..self.zone_options
                                        },
                                    ),
                                    (
                                        "Show Overlays",
                                        self.zone_options.overlays,
                                        zone::Options {
                                            overlays: !self.zone_options.overlays,
                                            ..self.zone_options
                                        },
                                    ),
                                ]
                                .into_iter()
                                .enumerate()
                                .map(
                                    |(i, (label, active, options))| {
                                        div()
                                            .id(("zone-layer-option", i))
                                            .role(Role::Button)
                                            .cursor_pointer()
                                            .text_sm()
                                            .child(format!(
                                                "{} {}",
                                                if active { "[x]" } else { "[ ]" },
                                                self.t(label)
                                            ))
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                view.set_zone_options(options, cx)
                                            }))
                                    },
                                ),
                            ),
                        )
                        .when_some(self.zone_preview.as_ref(), |p, preview| {
                            p.child(
                                div().flex_1().min_h_0().w_full().bg(rgb(0x2c3136)).child(
                                    img(preview.image.clone())
                                        .w_full()
                                        .h_full()
                                        .object_fit(ObjectFit::Contain),
                                ),
                            )
                            .child(div().text_sm().child(self.fmt(
                                "{0} x {1} | {2} tiles, {3} unavailable",
                                &[
                                    &preview.source.width(),
                                    &preview.source.height(),
                                    &preview.loaded,
                                    &preview.missing,
                                ],
                            )))
                            .when(preview.overlay_unavailable, |p| {
                                p.child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(0xefab85))
                                        .child(self.t("Zone overlay metadata unavailable")),
                                )
                            })
                            .child(div().flex().justify_end().child(
                                button("zone-export", "Export Map", true).on_click(
                                    cx.listener(|view, _, _, cx| view.export_zone_png(None, cx)),
                                ),
                            ))
                        })
                        .when(self.zone_preview.is_none(), |p| {
                            p.child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(self.t("Select a zone to preview its map.")),
                            )
                        })
                        .when_some(self.export_status.as_ref(), |p, status| {
                            p.child(status.render(self.prefs.language))
                        }),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zone_filename_is_safe_and_phase_specific() {
        let zone = Zone {
            id: 42,
            ui_map: 1,
            label: String::new(),
            name: "../A B".into(),
            internal_name: "X:Y".into(),
            expansion: 0,
            phases: vec![],
        };
        let phase = Phase {
            id: 7,
            arts: vec![],
        };
        assert_eq!(
            zone_filename(&zone, &phase, true),
            "Zone_42_A_B_XY_Phase7.webp"
        );
        assert_eq!(
            zone_filename(
                &zone,
                &Phase {
                    id: 0,
                    arts: vec![]
                },
                false
            ),
            "Zone_42_A_B_XY.png"
        );
    }
}
