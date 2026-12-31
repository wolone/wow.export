//! Original texture preview chrome: transparent checkerboard, channels and export menu.
use crate::{
    SourceView,
    assets::{Asset, ExportFormat, Texture},
};
use gpui::{
    Bounds, Context, IntoElement, ObjectFit, Role, Window, canvas, div, fill, img, point,
    prelude::*, px, rgb, rgba, size,
};

fn fitted(width: u32, height: u32, max_width: f32, max_height: f32) -> (f32, f32) {
    let scale = (max_width / width as f32)
        .min(max_height / height as f32)
        .min(1.);
    (
        (width as f32 * scale).max(1.),
        (height as f32 * scale).max(1.),
    )
}
fn texture_format(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Png => "PNG",
        ExportFormat::Webp => "WebP lossless",
        _ => "BLP (RAW)",
    }
}
impl SourceView {
    pub(super) fn texture_panel(
        &self,
        asset: &Asset,
        texture: &Texture,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let available = window.viewport_size();
        let full_width = f32::from(available.width);
        let max_width = if crate::wide_workspace(available.width) {
            full_width * 0.48 - 64.
        } else {
            full_width - 64.
        }
        .max(80.);
        let preview_height = (f32::from(available.height) - 280.).max(160.);
        let (width, height) = fitted(
            texture.width,
            texture.height,
            max_width,
            preview_height - 12.,
        );
        let name = asset
            .display_name
            .as_deref()
            .and_then(|name| name.rsplit('/').next())
            .unwrap_or("BLP");
        let (level, mips, mask) = (texture.level, texture.mips, texture.mask);
        let channels = [(1u8, "R"), (2, "G"), (4, "B"), (8, "A")];
        let selected_format = self.texture_export_format;
        let button = |id: &'static str, label: &'static str, enabled: bool| {
            div()
                .id(id)
                .role(Role::Button)
                .cursor_pointer()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgb(if enabled { 0x22b549 } else { 0x3c4147 }))
                .child(self.t(label))
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .min_w_0()
            .child(
                div()
                    .id("texture-native-preview")
                    .relative()
                    .h(px(preview_height))
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(0x343a40))
                    .child(
                        div()
                            .relative()
                            .w(px(width + 2.))
                            .h(px(height + 2.))
                            .border_1()
                            .border_color(rgb(0x6c757d))
                            .overflow_hidden()
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    |bounds, _, window, _| {
                                        window.paint_quad(fill(bounds, rgb(0x272727)));
                                        let cell = 15.;
                                        let w = f32::from(bounds.size.width);
                                        let h = f32::from(bounds.size.height);
                                        let cols = (w / cell).ceil() as usize;
                                        let rows = (h / cell).ceil() as usize;
                                        for y in 0..rows {
                                            for x in (y % 2..cols).step_by(2) {
                                                let left = x as f32 * cell;
                                                let top = y as f32 * cell;
                                                let tile = Bounds::new(
                                                    bounds.origin + point(px(left), px(top)),
                                                    size(
                                                        px((w - left).min(cell)),
                                                        px((h - top).min(cell)),
                                                    ),
                                                );
                                                window.paint_quad(fill(tile, rgb(0x303030)));
                                            }
                                        }
                                    },
                                )
                                .absolute()
                                .size_full(),
                            )
                            .child(
                                img(texture.image.clone())
                                    .w_full()
                                    .h_full()
                                    .object_fit(ObjectFit::Contain),
                            )
                            .when_some(asset.atlas.as_ref(), |container, atlas| {
                                container.children(atlas.regions.iter().map(|region| {
                                    let sx = width / atlas.width as f32;
                                    let sy = height / atlas.height as f32;
                                    let name = region.name.clone();
                                    div()
                                        .id(("atlas-region", region.id as usize))
                                        .absolute()
                                        .left(px(region.left as f32 * sx))
                                        .top(px(region.top as f32 * sy))
                                        .w(px(region.width as f32 * sx))
                                        .h(px(region.height as f32 * sy))
                                        .border_1()
                                        .border_color(rgb(0xd618c3))
                                        .tooltip(move |_, cx| {
                                            cx.new(|_| {
                                                crate::texture_atlas_ui::AtlasTooltip(name.clone())
                                            })
                                            .into()
                                        })
                                }))
                            }),
                    )
                    .child(div().absolute().bottom(px(35.)).left_0().flex().children(
                        channels.into_iter().map(|(bit, label)| {
                            div()
                                .id(("texture-channel", bit as usize))
                                .role(Role::Button)
                                .w(px(20.))
                                .h(px(20.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .bg(if mask & bit != 0 {
                                    rgb(0x57afe2)
                                } else {
                                    rgba(0x000000c0)
                                })
                                .child(label)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.change_texture(level, mask ^ bit, cx)
                                }))
                        }),
                    ))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .px_2()
                            .py_1()
                            .bg(rgba(0x000000c0))
                            .text_center()
                            .truncate()
                            .child(format!(
                                "{name} {} x {} ({})",
                                texture.width,
                                texture.height,
                                self.t(texture.encoding)
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        button("texture-prev", "Mip -", level > 0).on_click(cx.listener(
                            move |view, _, _, cx| {
                                if level > 0 {
                                    view.change_texture(level - 1, mask, cx);
                                }
                            },
                        )),
                    )
                    .child(self.fmt("Mip {0} / {1}", &[&(level + 1), &mips]))
                    .child(
                        button("texture-next", "Mip +", level + 1 < mips).on_click(cx.listener(
                            move |view, _, _, cx| {
                                if level + 1 < mips {
                                    view.change_texture(level + 1, mask, cx);
                                }
                            },
                        )),
                    )
                    .when(
                        !matches!(self.active_build, Some(crate::sources::ActiveBuild::Mpq(_))),
                        |row| {
                            row.child(
                                button("atlas-toggle", "Atlas Regions", asset.atlas.is_some())
                                    .on_click(cx.listener(|view, _, _, cx| view.toggle_atlas(cx))),
                            )
                        },
                    )
                    .when(asset.atlas.is_some(), |row| {
                        row.child(
                            button("atlas-export", "Export Atlas Regions", true).on_click(
                                cx.listener(|view, _, _, cx| view.export_atlas_regions(None, cx)),
                            ),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        button("texture-export", texture_format(selected_format), true).on_click(
                            cx.listener(move |view, _, _, cx| {
                                view.export_asset(selected_format, None, cx)
                            }),
                        ),
                    )
                    .child(
                        button("texture-format-menu", "▾", false).on_click(cx.listener(
                            |view, _, _, cx| {
                                view.texture_menu_open = !view.texture_menu_open;
                                cx.notify();
                            },
                        )),
                    ),
            )
            .when(self.texture_menu_open, |panel| {
                panel.child(
                    div().flex().justify_end().gap_2().children(
                        [ExportFormat::Png, ExportFormat::Webp, ExportFormat::Raw]
                            .into_iter()
                            .enumerate()
                            .map(|(i, format)| {
                                div()
                                    .id(("texture-format-option", i))
                                    .role(Role::Button)
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(if format == selected_format {
                                        0x22b549
                                    } else {
                                        0x3c4147
                                    }))
                                    .cursor_pointer()
                                    .child(self.t(texture_format(format)))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.texture_export_format = format;
                                        view.prefs.remember_texture_format(format);
                                        view.texture_menu_open = false;
                                        cx.notify();
                                    }))
                            }),
                    ),
                )
            })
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
    fn texture_fit_respects_aspect_and_natural_size() {
        assert_eq!(fitted(2, 1, 800., 600.), (2., 1.));
        assert_eq!(fitted(2048, 1024, 400., 800.), (400., 200.));
        assert_eq!(fitted(512, 1024, 300., 256.), (128., 256.));
    }
}
