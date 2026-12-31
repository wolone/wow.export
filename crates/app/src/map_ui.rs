//! GPUI map overview, tile selection and export using the existing source task.
use crate::{
    Asset, SourceView,
    map_export::{self, MapExport, MapTile},
};
use gpui::{Context, IntoElement, PathPromptOptions, Role, div, img, prelude::*, px, rgb};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};
use wow_export_core::terrain::{HeightFormat, Tile};

impl SourceView {
    pub(super) fn map_controls(
        &self,
        asset: &Asset,
        cx: &mut Context<Self>,
        specialized: bool,
    ) -> impl IntoElement {
        let button =
            |id: &'static str, label: &'static str, format: MapExport, cx: &mut Context<Self>| {
                div()
                    .id(id)
                    .role(Role::Button)
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(0x22b549))
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, _, cx| view.export_map(format, None, cx)))
                    .child(self.t(label))
            };
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded_md()
            .bg(rgb(0x3c4147));
        if let Some((map, image)) = &asset.map {
            let page = self.map_page;
            let start = page * 16;
            let pages = map.tiles.len().div_ceil(16).max(1);
            let map_id = asset.id;
            let flags = map.flags;
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when(!specialized, |p| {
                        p.child(
                            img(image.clone())
                                .w_full()
                                .h(px(256.))
                                .object_fit(gpui::ObjectFit::Contain)
                                .bg(rgb(0x111820)),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(self.fmt(
                                "WDT: {0} tiles | {1} selected | Page {2}/{3}",
                                &[
                                    &map.tiles.len(),
                                    &self.map_selected.len(),
                                    &(page + 1),
                                    &pages,
                                ],
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("map-prev")
                                            .role(Role::Button)
                                            .cursor_pointer()
                                            .child(self.t("Previous"))
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.map_page = view.map_page.saturating_sub(1);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id("map-next")
                                            .role(Role::Button)
                                            .cursor_pointer()
                                            .child(self.t("Next"))
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                view.map_page = (view.map_page + 1).min(pages - 1);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id("map-clear")
                                            .role(Role::Button)
                                            .cursor_pointer()
                                            .child(self.t("Clear selection"))
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.map_selected.clear();
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(div().flex().flex_wrap().gap_1().children(
                                map.tiles.iter().skip(start).take(16).map(|&tile| {
                                    let id = tile.root_adt;
                                    let entry = MapTile {
                                        map_id,
                                        tile,
                                        flags,
                                    };
                                    div()
                                        .flex()
                                        .gap_1()
                                        .bg(rgb(0x3c4147))
                                        .rounded_md()
                                        .px_1()
                                        .py_1()
                                        .child(
                                            div()
                                                .id((
                                                    "map-select",
                                                    usize::from(tile.x) * 64 + usize::from(tile.y),
                                                ))
                                                .role(Role::Button)
                                                .cursor_pointer()
                                                .child(if self.map_selected.contains(&id) {
                                                    "[x]"
                                                } else {
                                                    "[ ]"
                                                })
                                                .on_click(cx.listener(move |view, _, _, cx| {
                                                    view.toggle_map_tile(id, cx)
                                                })),
                                        )
                                        .child(
                                            div()
                                                .id((
                                                    "map-open",
                                                    usize::from(tile.x) * 64 + usize::from(tile.y),
                                                ))
                                                .role(Role::Button)
                                                .cursor_pointer()
                                                .child(format!(
                                                    "{},{}{}",
                                                    tile.x,
                                                    tile.y,
                                                    if id == 0 { self.t(" (no ID)") } else { "" }
                                                ))
                                                .on_click(cx.listener(move |view, _, _, cx| {
                                                    if id != 0 {
                                                        view.inspect_map_tile(id, Some(entry), cx);
                                                    }
                                                })),
                                        )
                                }),
                            )),
                    ),
            );
        }
        if let Some(id) = asset.global_wmo_id {
            panel = panel
                .child(div().text_sm().child(self.fmt("Global WMO: {0}", &[&id])))
                .when(asset.wmo_doodads.is_some(), |panel| {
                    panel.child(self.child_collision_button(cx))
                })
                .child(
                    div()
                        .id("map-global-export")
                        .role(Role::Button)
                        .cursor_pointer()
                        .bg(rgb(0x22b549))
                        .child(self.t("Export Global WMO"))
                        .on_click(cx.listener(|view, _, _, cx| view.export_global_wmo(None, cx))),
                );
        }
        if let Some(terrain) = &asset.terrain {
            let (lo, hi) = terrain.height_range();
            panel = panel.child(self.fmt(
                "ADT: {0} chunks | Height {1} to {2}",
                &[
                    &terrain.chunk_count(),
                    &format!("{lo:.2}"),
                    &format!("{hi:.2}"),
                ],
            ));
            if let Some(entry) = asset.map_tile {
                panel = panel.child(
                    div()
                        .id("map-back")
                        .role(Role::Button)
                        .cursor_pointer()
                        .child(self.t("Back to WDT"))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.inspect_resource(entry.map_id, cx)
                        })),
                );
            }
        }
        panel.when(!specialized, |p| {
            p.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(button(
                        "map-raw-tiles",
                        "Export RAW tile files",
                        MapExport::Raw,
                        cx,
                    ))
                    .child(button(
                        "map-scene",
                        "Export scene OBJ",
                        MapExport::Scene,
                        cx,
                    ))
                    .child(button(
                        "map-height8",
                        "Height PNG 8-bit",
                        MapExport::Height(HeightFormat::Gray8),
                        cx,
                    ))
                    .child(button(
                        "map-height16",
                        "Height PNG 16-bit",
                        MapExport::Height(HeightFormat::Gray16),
                        cx,
                    ))
                    .child(button(
                        "map-height-float",
                        "Height FloatRGBA",
                        MapExport::Height(HeightFormat::FloatRgba),
                        cx,
                    )),
            )
        })
    }

    pub(super) fn export_map(
        &mut self,
        format: MapExport,
        directory: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        let Some(asset) = &self.inspected else { return };
        let Some(build) = self.active_build.clone() else {
            return;
        };
        let tiles: Vec<MapTile> = if let Some((map, _)) = &asset.map {
            map.tiles
                .iter()
                .filter(|t| t.root_adt != 0 && self.map_selected.contains(&t.root_adt))
                .map(|&tile| MapTile {
                    map_id: asset.id,
                    tile,
                    flags: map.flags,
                })
                .collect()
        } else if asset.terrain.is_some() {
            vec![asset.map_tile.unwrap_or(MapTile {
                map_id: 0,
                flags: 0,
                tile: Tile {
                    x: 0,
                    y: 0,
                    flags: 0,
                    root_adt: asset.id,
                    obj0_adt: 0,
                    obj1_adt: 0,
                    tex0_adt: 0,
                    lod_adt: 0,
                    map_texture: 0,
                    map_texture_normal: 0,
                    minimap_texture: 0,
                },
            })]
        } else {
            return;
        };
        if tiles.is_empty() {
            self.error = Some("Select one or more WDT tiles with FileDataIDs".into());
            cx.notify();
            return;
        }
        let list = self.listfile.clone();
        let options = self.prefs.terrain;
        let model_options = self.prefs.model_options;
        let (include_m2, include_wmo) = (self.map_include_m2, self.map_include_wmo);
        let (include_holes, include_liquid, include_collision) = (
            self.map_include_holes,
            self.map_include_liquid,
            self.model_export_collision,
        );
        let mut game_map_id = None;
        if format == MapExport::Scene && self.map_include_game_objects {
            game_map_id = tiles
                .first()
                .and_then(|t| self.map_entries.as_ref()?.get(&t.map_id)?.map_id);
            if game_map_id.is_none() || list.is_none() {
                self.error = Some("Game objects require a resolved Map DB2 ID and Listfile".into());
                cx.notify();
                return;
            }
        }
        let game_schema_dir = self.schema_directory();
        let game_cache = self.prefs.schema_cache();
        let game_version = if self.builds.len() == 1 {
            Some(self.builds[0].version.clone())
        } else {
            None
        };
        let raw_name = tiles.first().and_then(|entry| {
            self.map_entries
                .as_ref()
                .and_then(|entries| entries.get(&entry.map_id))
                .map(|m| m.path.clone())
                .or_else(|| {
                    self.listfile
                        .as_ref()
                        .and_then(|l| l.name(entry.map_id))
                        .map(str::to_owned)
                })
        });
        let locale = self.locale;
        let overwrite = self.overwrite;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        let directory = directory.or_else(|| self.prefs.configured_export_directory());
        let receiver = directory.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.t("Select terrain export directory").into()),
            })
        });
        self.loading = true;
        self.error = None;
        self.export_status = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                    Ok(Ok(None)) => Ok(None),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                },
                None => Ok(directory),
            };
            let result = match picked {
                Ok(Some(path)) => {
                    cx.background_spawn(async move {
                        if format == MapExport::Raw {
                            map_export::export_raw_tiles(
                                &path,
                                &tiles,
                                raw_name.as_deref(),
                                overwrite,
                                &token,
                                |id| build.read_file(id, locale, &token),
                            )
                        } else {
                            let (game_objects, game_object_missing) =
                                if let Some(map_id) = game_map_id {
                                    let context = crate::catalog_ui::TableContext {
                                        build: &build,
                                        list: list
                                            .as_deref()
                                            .ok_or_else(|| "Listfile not available".to_owned())?,
                                        dir: game_schema_dir.as_deref(),
                                        cache: game_cache.as_deref(),
                                        version: game_version.as_deref(),
                                        locale,
                                        cancel: &token,
                                    };
                                    let objects = crate::catalog_ui::read_table(
                                        &context,
                                        "GameObjects",
                                        &["OwnerID", "DisplayID", "Pos", "Rot", "Scale"],
                                    )
                                    .map_err(|e| e.to_string())?;
                                    let displays = crate::catalog_ui::read_table(
                                        &context,
                                        "GameObjectDisplayInfo",
                                        &["FileDataID"],
                                    )
                                    .map_err(|e| e.to_string())?;
                                    let selection =
                                        tiles.iter().map(|t| (t.tile.x, t.tile.y)).collect();
                                    wow_export_core::terrain_scene::game_objects(
                                        map_id, &selection, &objects, &displays,
                                    )
                                } else {
                                    Default::default()
                                };
                            map_export::export_tiles(
                                &path,
                                &tiles,
                                format,
                                overwrite,
                                map_export::MapSource {
                                    build: &build,
                                    list: list.as_deref(),
                                    locale,
                                    cancel: &token,
                                    options,
                                    map_name: raw_name.as_deref(),
                                    include_m2,
                                    include_wmo,
                                    include_holes,
                                    include_liquid,
                                    include_collision,
                                    model_options,
                                    game_objects: &game_objects,
                                    game_object_missing,
                                },
                            )
                        }
                        .map(Some)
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
                    Ok(Some((tiles, missing))) => {
                        view.export_status = Some(crate::i18n::Notice::new(
                            if format == MapExport::Raw {
                                "Exported {0} tiles | Unavailable or skipped files: {1}"
                            } else {
                                "Exported {0} tiles | Missing textures/placements: {1}"
                            },
                            &[&tiles, &missing],
                        ))
                    }
                    Ok(None) => {}
                    Err(e) => view.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        }));
    }
}
