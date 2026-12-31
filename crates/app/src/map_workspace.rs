//! Original-style map workspace: zoomable WDT tile grid and real export modes.
use crate::{
    SourceView,
    assets::{Asset, ExportFormat},
    map_export::MapExport,
};
use gpui::{
    AppContext, Bounds, Context, IntoElement, ObjectFit, Render, Role, Window, canvas, div, fill,
    img, point, prelude::*, px, rgb, rgba, size,
};
use wow_export_core::terrain::{HeightFormat, Tile, Wdt};

fn tile_position(tile: Tile, cell: f32) -> (f32, f32) {
    (f32::from(tile.y) * cell, f32::from(tile.x) * cell)
}
fn format_label(format: MapExport) -> &'static str {
    match format {
        MapExport::Scene => "Export scene OBJ",
        MapExport::Raw => "Export RAW tile files",
        MapExport::Height(HeightFormat::Gray8) => "Height PNG 8-bit",
        MapExport::Height(HeightFormat::Gray16) => "Height PNG 16-bit",
        MapExport::Height(HeightFormat::FloatRgba) => "Height FloatRGBA",
    }
}
struct TileTip(String);
impl Render for TileTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().bg(rgb(0x2c3136)).px_2().py_1().child(self.0.clone())
    }
}
fn marker_elements(
    asset: &Asset,
    width: f32,
    height: f32,
) -> impl Iterator<Item = impl IntoElement> + '_ {
    asset.encounter_markers.iter().map(move |marker| {
        let label = marker.label.clone();
        div()
            .id(("encounter", marker.id as usize))
            .absolute()
            .left(px(
                (marker.x as f32 * width - 5.).clamp(0., (width - 10.).max(0.))
            ))
            .top(px(
                (marker.y as f32 * height - 5.).clamp(0., (height - 10.).max(0.))
            ))
            .w(px(10.))
            .h(px(10.))
            .rounded_full()
            .border_1()
            .border_color(rgb(0xffffff))
            .bg(rgb(0xe34f42))
            .tooltip(move |_, cx| cx.new(|_| TileTip(label.clone())).into())
    })
}
impl SourceView {
    pub(super) fn toggle_map_tile(&mut self, id: u32, cx: &mut Context<Self>) {
        if self.loading
            || id == 0
            || !self
                .inspected
                .as_ref()
                .and_then(|asset| asset.map.as_ref())
                .is_some_and(|(map, _)| map.tiles.iter().any(|t| t.root_adt == id))
        {
            return;
        }
        if !self.map_selected.remove(&id) {
            self.map_selected.insert(id);
        }
        cx.notify();
    }
    pub(super) fn set_map_zoom(&mut self, zoom: u8, cx: &mut Context<Self>) {
        self.map_zoom = zoom.clamp(1, 4);
        cx.notify();
    }
    fn map_grid(
        &self,
        asset: &Asset,
        map: &Wdt,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let viewport = window.viewport_size();
        let height = (f32::from(viewport.height) - 320.).max(180.);
        let max_width = if crate::wide_workspace(viewport.width) {
            f32::from(viewport.width) * 0.44 - 64.
        } else {
            f32::from(viewport.width) - 64.
        };
        let cell = (height.min(max_width) / 64.).floor().max(3.) * f32::from(self.map_zoom);
        let side = cell * 64.;
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("map-zoom-out")
                            .role(Role::Button)
                            .px_2()
                            .py_1()
                            .bg(rgb(0x3c4147))
                            .cursor_pointer()
                            .child(self.t("Zoom -"))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.set_map_zoom(view.map_zoom.saturating_sub(1), cx)
                            })),
                    )
                    .child(format!("{}x", self.map_zoom))
                    .child(
                        div()
                            .id("map-zoom-in")
                            .role(Role::Button)
                            .px_2()
                            .py_1()
                            .bg(rgb(0x3c4147))
                            .cursor_pointer()
                            .child(self.t("Zoom +"))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.set_map_zoom(view.map_zoom + 1, cx)
                            })),
                    )
                    .child(
                        div()
                            .id("map-zoom-fit")
                            .role(Role::Button)
                            .px_2()
                            .py_1()
                            .bg(rgb(0x3c4147))
                            .cursor_pointer()
                            .child(self.t("Reset"))
                            .on_click(cx.listener(|view, _, _, cx| view.set_map_zoom(1, cx))),
                    ),
            )
            .child(
                div()
                    .id("map-grid-scroll")
                    .h(px(height))
                    .min_w_0()
                    .w_full()
                    .overflow_x_scroll()
                    .overflow_y_scroll()
                    .bg(rgb(0x2c3136))
                    .child(
                        div()
                            .relative()
                            .w(px(side))
                            .h(px(side))
                            .flex_shrink_0()
                            .bg(rgb(0x272727))
                            .when_some(asset.minimap.as_ref(), |p, preview| {
                                p.child(
                                    img(preview.image.clone())
                                        .absolute()
                                        .size_full()
                                        .object_fit(ObjectFit::Contain),
                                )
                            })
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    move |bounds, _, window, _| {
                                        for i in 0..64 {
                                            let at = i as f32 * cell;
                                            window.paint_quad(fill(
                                                Bounds::new(
                                                    bounds.origin + point(px(at), px(0.)),
                                                    size(px(1.), px(side)),
                                                ),
                                                rgb(0x3c4147),
                                            ));
                                            window.paint_quad(fill(
                                                Bounds::new(
                                                    bounds.origin + point(px(0.), px(at)),
                                                    size(px(side), px(1.)),
                                                ),
                                                rgb(0x3c4147),
                                            ));
                                        }
                                    },
                                )
                                .absolute()
                                .size_full(),
                            )
                            .children(map.tiles.iter().map(|&tile| {
                                let (left, top) = tile_position(tile, cell);
                                let id = tile.root_adt;
                                let selected = self.map_selected.contains(&id);
                                let has_image =
                                    asset.minimap.as_ref().is_some_and(|p| p.has_tile(tile));
                                let tip = format!("{},{} | #{}", tile.x, tile.y, id);
                                div()
                                    .id((
                                        "map-cell",
                                        usize::from(tile.x) * 64 + usize::from(tile.y),
                                    ))
                                    .role(Role::Button)
                                    .absolute()
                                    .left(px(left))
                                    .top(px(top))
                                    .w(px(cell))
                                    .h(px(cell))
                                    .border_1()
                                    .border_color(rgb(0x3c4147))
                                    .bg(if selected && has_image {
                                        rgba(0x9ff1a180)
                                    } else if has_image {
                                        rgba(0x00000000)
                                    } else {
                                        rgb(if selected {
                                            0x22b549
                                        } else if id != 0 {
                                            0x567f50
                                        } else {
                                            0x6c757d
                                        })
                                    })
                                    .hover(|s| s.border_color(rgb(0xffffff)))
                                    .when(id != 0, |p| p.cursor_pointer())
                                    .tooltip(move |_, cx| cx.new(|_| TileTip(tip.clone())).into())
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.toggle_map_tile(id, cx)
                                    }))
                            }))
                            .children(marker_elements(asset, side, side)),
                    ),
            )
            .when_some(asset.minimap.as_ref(), |p, preview| {
                p.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .items_center()
                        .text_sm()
                        .child(self.fmt(
                            "Minimaps {0}/{1} loaded | {2} unavailable",
                            &[&preview.loaded, &map.tiles.len(), &preview.missing],
                        ))
                        .when(preview.next < map.tiles.len(), |p| {
                            p.child(
                                div()
                                    .id("load-more-minimaps")
                                    .role(Role::Button)
                                    .px_2()
                                    .py_1()
                                    .bg(rgb(0x3c4147))
                                    .cursor_pointer()
                                    .child(self.t("Load more minimaps"))
                                    .on_click(
                                        cx.listener(|view, _, _, cx| view.load_more_minimaps(cx)),
                                    ),
                            )
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .child(div().w(px(12.)).h(px(12.)).bg(rgb(0x567f50)))
                    .child(self.t("Available tile"))
                    .child(div().w(px(12.)).h(px(12.)).bg(rgb(0x22b549)))
                    .child(self.t("Selected tile"))
                    .child(div().w(px(12.)).h(px(12.)).bg(rgb(0x6c757d)))
                    .child(self.t("Tile without FileDataID")),
            )
    }
    pub(super) fn map_workspace(
        &self,
        asset: &Asset,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let wide = crate::wide_workspace(window.viewport_size().width);
        let height = (f32::from(window.viewport_size().height) - 300.).max(180.);
        let mode = self.map_export_format;
        let enabled = asset.terrain.is_some() || !self.map_selected.is_empty();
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
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .gap_2()
                    .when(!wide, |p| p.flex_col())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .truncate()
                                    .child(self.resource_label(asset.id).to_owned()),
                            )
                            .when_some(asset.map.as_ref(), |p, (map, _)| {
                                if map.tiles.is_empty()
                                    && let Some(preview) = asset.wmo_minimap.as_ref()
                                {
                                    p.child(div().text_sm().child(self.fmt(
                                        "WMO minimap blocks: {0}/{1}",
                                        &[&preview.loaded, &preview.layout.tiles.len()],
                                    )))
                                    .child({
                                        let max_width = (if wide {
                                            f32::from(window.viewport_size().width) * 0.44 - 64.
                                        } else {
                                            f32::from(window.viewport_size().width) - 64.
                                        })
                                        .max(180.);
                                        let scale = (max_width / preview.layout.width as f32)
                                            .min(height / preview.layout.height as f32);
                                        let w = preview.layout.width as f32 * scale;
                                        let h = preview.layout.height as f32 * scale;
                                        div()
                                            .relative()
                                            .w(px(w))
                                            .h(px(h))
                                            .bg(rgb(0x2c3136))
                                            .child(
                                                img(preview.image.clone())
                                                    .size_full()
                                                    .object_fit(ObjectFit::Contain),
                                            )
                                            .children(marker_elements(asset, w, h))
                                    })
                                } else if map.tiles.is_empty()
                                    && let (Some(id), Some(model)) =
                                        (asset.global_wmo_id, asset.model.as_ref())
                                {
                                    p.child(
                                        div().text_sm().child(self.fmt("Global WMO: {0}", &[&id])),
                                    )
                                    .child(
                                        img(model.image.clone())
                                            .h(px(height))
                                            .w_full()
                                            .object_fit(ObjectFit::Contain)
                                            .bg(rgb(0x2c3136)),
                                    )
                                } else {
                                    p.child(self.map_grid(asset, map, window, cx))
                                }
                            })
                            .when_some(
                                asset.terrain.as_ref().and(asset.model.as_ref()),
                                |p, model| {
                                    p.child(
                                        img(model.image.clone())
                                            .h(px(height))
                                            .w_full()
                                            .object_fit(ObjectFit::Contain)
                                            .bg(rgb(0x2c3136)),
                                    )
                                },
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .justify_end()
                                    .when(asset.wmo_minimap.is_some(), |panel| {
                                        panel.child(self.wmo_minimap_button(cx))
                                    })
                                    .when(asset.global_wmo_id.is_some(), |panel| {
                                        panel
                                            .when(
                                                asset.wmo_doodads.is_some()
                                                    && mode != MapExport::Scene,
                                                |panel| {
                                                    panel.child(self.child_collision_button(cx))
                                                },
                                            )
                                            .child(
                                                button("map-global-wmo", "Export Global WMO", true)
                                                    .on_click(cx.listener(|view, _, _, cx| {
                                                        view.export_global_wmo(None, cx)
                                                    })),
                                            )
                                    })
                                    .child(button("map-menu-raw", "Export RAW", false).on_click(
                                        cx.listener(|view, _, _, cx| {
                                            view.export_asset(ExportFormat::Raw, None, cx)
                                        }),
                                    ))
                                    .child(
                                        button("map-menu-export", format_label(mode), enabled)
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                if enabled {
                                                    view.export_map(mode, None, cx);
                                                }
                                            })),
                                    )
                                    .child(button("map-menu-toggle", "▼", false).on_click(
                                        cx.listener(|view, _, _, cx| {
                                            view.map_menu_open = !view.map_menu_open;
                                            cx.notify();
                                        }),
                                    )),
                            )
                            .when(mode == MapExport::Scene, |p| {
                                p.child(
                                    div().flex().flex_wrap().gap_2().items_center().children(
                                        [
                                            ("Include ADT M2", self.map_include_m2),
                                            ("Include ADT WMO", self.map_include_wmo),
                                            ("Include GameObjects", self.map_include_game_objects),
                                            ("Include terrain holes", self.map_include_holes),
                                            ("Include liquid JSON", self.map_include_liquid),
                                            (
                                                "Export child M2 collision OBJ",
                                                self.model_export_collision,
                                            ),
                                        ]
                                        .into_iter()
                                        .enumerate()
                                        .map(
                                            |(i, (label, active))| {
                                                div()
                                                    .id(("map-scene-object", i))
                                                    .role(Role::Button)
                                                    .cursor_pointer()
                                                    .px_2()
                                                    .py_1()
                                                    .bg(rgb(if active {
                                                        0x22b549
                                                    } else {
                                                        0x3c4147
                                                    }))
                                                    .child(format!(
                                                        "{} {}",
                                                        if active { "[x]" } else { "[ ]" },
                                                        self.t(label)
                                                    ))
                                                    .on_click(cx.listener(move |view, _, _, cx| {
                                                        if !view.loading {
                                                            match i {
                                                                0 => {
                                                                    view.map_include_m2 =
                                                                        !view.map_include_m2
                                                                }
                                                                1 => {
                                                                    view.map_include_wmo =
                                                                        !view.map_include_wmo
                                                                }
                                                                2 => view
                                                                    .map_include_game_objects =
                                                                    !view.map_include_game_objects,
                                                                3 => {
                                                                    view.map_include_holes =
                                                                        !view.map_include_holes
                                                                }
                                                                4 => {
                                                                    view.map_include_liquid =
                                                                        !view.map_include_liquid
                                                                }
                                                                _ => {
                                                                    view.model_export_collision =
                                                                        !view.model_export_collision
                                                                }
                                                            }
                                                            cx.notify();
                                                        }
                                                    }))
                                            },
                                        ),
                                    ),
                                )
                            })
                            .when(mode == MapExport::Scene, |p| {
                                p.child(self.model_export_option_controls(
                                    Some(crate::model_export::ModelFormat::Obj),
                                    false,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_1()
                                        .items_center()
                                        .child(self.t("Terrain texture quality"))
                                        .children(
                                            crate::map_export::TextureQuality::ALL
                                                .into_iter()
                                                .enumerate()
                                                .map(|(i, quality)| {
                                                    div()
                                                        .id(("terrain-quality", i))
                                                        .role(Role::Button)
                                                        .cursor_pointer()
                                                        .px_2()
                                                        .py_1()
                                                        .bg(rgb(
                                                            if self.prefs.terrain.texture == quality
                                                            {
                                                                0x22b549
                                                            } else {
                                                                0x3c4147
                                                            },
                                                        ))
                                                        .child(self.t(quality.label()))
                                                        .on_click(cx.listener(
                                                            move |view, _, _, cx| {
                                                                if !view.loading {
                                                                    let mut options =
                                                                        view.prefs.terrain;
                                                                    options.texture = quality;
                                                                    view.prefs
                                                                        .remember_terrain(options);
                                                                    cx.notify();
                                                                }
                                                            },
                                                        ))
                                                }),
                                        ),
                                )
                            })
                            .when(matches!(mode, MapExport::Height(_)), |p| {
                                p.child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_1()
                                        .items_center()
                                        .child(self.t("Heightmap resolution"))
                                        .children(
                                            crate::map_export::HEIGHT_RESOLUTIONS.into_iter().map(
                                                |res| {
                                                    div()
                                                        .id(("height-resolution", res as usize))
                                                        .role(Role::Button)
                                                        .cursor_pointer()
                                                        .px_2()
                                                        .py_1()
                                                        .bg(rgb(
                                                            if self.prefs.terrain.height_resolution
                                                                == res
                                                            {
                                                                0x22b549
                                                            } else {
                                                                0x3c4147
                                                            },
                                                        ))
                                                        .child(format!("{res}×{res}"))
                                                        .on_click(cx.listener(
                                                            move |view, _, _, cx| {
                                                                if !view.loading {
                                                                    let mut options =
                                                                        view.prefs.terrain;
                                                                    options.height_resolution = res;
                                                                    view.prefs
                                                                        .remember_terrain(options);
                                                                    cx.notify();
                                                                }
                                                            },
                                                        ))
                                                },
                                            ),
                                        ),
                                )
                            })
                            .when(self.map_menu_open, |p| {
                                p.child(
                                    div().flex().flex_wrap().justify_end().gap_2().children(
                                        [
                                            MapExport::Scene,
                                            MapExport::Raw,
                                            MapExport::Height(HeightFormat::Gray8),
                                            MapExport::Height(HeightFormat::Gray16),
                                            MapExport::Height(HeightFormat::FloatRgba),
                                        ]
                                        .into_iter()
                                        .enumerate()
                                        .map(
                                            |(i, format)| {
                                                div()
                                                    .id(("map-format-option", i))
                                                    .role(Role::Button)
                                                    .px_2()
                                                    .py_1()
                                                    .rounded_md()
                                                    .bg(rgb(if format == mode {
                                                        0x22b549
                                                    } else {
                                                        0x3c4147
                                                    }))
                                                    .cursor_pointer()
                                                    .child(self.t(format_label(format)))
                                                    .on_click(cx.listener(move |view, _, _, cx| {
                                                        view.map_export_format = format;
                                                        view.map_menu_open = false;
                                                        cx.notify();
                                                    }))
                                            },
                                        ),
                                    ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .min_w_0()
                            .bg(rgb(0x2c3136))
                            .p_2()
                            .when(wide, |p| p.w(px(175.)).flex_shrink_0())
                            .child(div().text_sm().child(self.t("Map Display")))
                            .child(self.map_controls(asset, cx, true))
                            .when(asset.map.is_some() && !self.map_selected.is_empty(), |p| {
                                p.child(
                                    button(
                                        "export-map-minimap",
                                        "Export Selected Minimap Tiles",
                                        true,
                                    )
                                    .on_click(cx.listener(
                                        |view, _, _, cx| view.export_minimap_tiles(None, cx),
                                    )),
                                )
                                .child(
                                    button("export-map-stitched", "Export Selected Map PNG", true)
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            view.export_stitched_minimap(None, cx)
                                        })),
                                )
                            })
                            .when_some(
                                asset.terrain.as_ref().and(asset.model.as_ref()),
                                |p, model| p.child(self.model_controls(model, cx, false)),
                            ),
                    ),
            )
            .when_some(asset.preview_error.as_ref(), |p, error| {
                p.child(
                    div()
                        .text_sm()
                        .text_color(rgb(0xefab85))
                        .child(error.clone()),
                )
            })
            .when_some(self.export_status.as_ref(), |p, status| {
                p.child(
                    div()
                        .text_sm()
                        .text_color(rgb(0x7dc9a2))
                        .child(status.render(self.prefs.language)),
                )
            })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_uses_wdt_transposed_coordinates() {
        let tile = Tile {
            x: 2,
            y: 3,
            flags: 1,
            root_adt: 42,
            obj0_adt: 0,
            obj1_adt: 0,
            tex0_adt: 0,
            lod_adt: 0,
            map_texture: 0,
            map_texture_normal: 0,
            minimap_texture: 0,
        };
        assert_eq!(tile_position(tile, 10.), (30., 20.));
    }
}
