//! Native font preview using the platform's process-local memory font collection.
use crate::{
    SourceView,
    assets::{Asset, ExportFormat},
};
use gpui::{
    AppContext, Context, IntoElement, KeyDownEvent, Render, Role, Window, div, prelude::*, px, rgb,
};
use std::{borrow::Cow, io};

const MAX_FONT_BYTES: usize = 8 * 1024 * 1024;
const GLYPH_PAGE: usize = 128;
const RANGES: &[(u32, u32)] = &[
    (0x20, 0x7e),
    (0xa0, 0x24f),
    (0x370, 0x4ff),
    (0x3040, 0x30ff),
    (0x4e00, 0x9fff),
    (0xe000, 0xf8ff),
    (0xf0000, 0xffffd),
    (0x100000, 0x10fffd),
];

pub(super) struct FontPreview {
    pub family: String,
    families: Vec<String>,
    pub glyphs: Vec<char>,
    pub text: String,
    pub units_per_em: u16,
    page: usize,
}
pub(super) fn inspect(bytes: &[u8]) -> io::Result<FontPreview> {
    if bytes.len() > MAX_FONT_BYTES {
        return Err(io::Error::other("Font exceeds preview size limit"));
    }
    let face =
        ttf_parser::Face::parse(bytes, 0).map_err(|_| io::Error::other("Invalid font data"))?;
    if face
        .tables()
        .cmap
        .is_some_and(|cmap| cmap.subtables.len() > 32)
    {
        return Err(io::Error::other(
            "Font cmap exceeds preview complexity limit",
        ));
    }
    use ttf_parser::name_id::{FAMILY, TYPOGRAPHIC_FAMILY};
    let mut families = Vec::new();
    for id in [FAMILY, TYPOGRAPHIC_FAMILY] {
        for name in face
            .names()
            .into_iter()
            .filter(|n| n.name_id == id)
            .filter_map(|n| n.to_string())
        {
            if !name.is_empty()
                && name.len() <= 256
                && !name.chars().any(char::is_control)
                && !families.contains(&name)
            {
                families.push(name);
            }
        }
    }
    let family = families
        .first()
        .cloned()
        .ok_or_else(|| io::Error::other("Font has no usable family name"))?;
    let glyphs = RANGES
        .iter()
        .flat_map(|&(start, end)| start..=end)
        .filter_map(char::from_u32)
        .filter(|&ch| face.glyph_index(ch).is_some_and(|id| id.0 != 0))
        .collect();
    Ok(FontPreview {
        family,
        families,
        glyphs,
        text: String::new(),
        units_per_em: face.units_per_em(),
        page: 0,
    })
}
struct GlyphTip(String);
impl Render for GlyphTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().bg(rgb(0x2c3136)).px_2().py_1().child(self.0.clone())
    }
}
impl SourceView {
    pub(super) fn register_font(&mut self, asset: &mut Asset, cx: &mut Context<Self>) {
        let Some(preview) = asset.font.as_mut() else {
            return;
        };
        let result = (|| -> io::Result<String> {
            if let Some((family, _)) = self
                .registered_fonts
                .iter()
                .find(|(_, bytes)| bytes.as_slice() == asset.bytes.as_slice())
            {
                return if family.is_empty() {
                    Err(io::Error::other(
                        "Font family could not be resolved by the platform",
                    ))
                } else {
                    Ok(family.clone())
                };
            }
            // ponytail: platform fonts cannot be removed; bound process-local registrations.
            if self.registered_fonts.len() >= 16
                || self
                    .registered_fonts
                    .iter()
                    .map(|(_, b)| b.len())
                    .sum::<usize>()
                    + asset.bytes.len()
                    > 32 * 1024 * 1024
            {
                return Err(io::Error::other("Font preview registration limit reached"));
            }
            let system = cx.text_system();
            let existing = system.all_font_names();
            if preview
                .families
                .iter()
                .any(|f| existing.iter().any(|n| n.eq_ignore_ascii_case(f)))
            {
                return Err(io::Error::other(
                    "Font family already registered; use raw export or the system viewer",
                ));
            }
            system
                .add_fonts(vec![Cow::Owned(asset.bytes.as_ref().clone())])
                .map_err(|e| io::Error::other(e.to_string()))?;
            // Keep the registration accounted for even if the platform does not expose the expected name.
            self.registered_fonts
                .push((String::new(), asset.bytes.clone()));
            let available = system.all_font_names();
            let family = preview
                .families
                .iter()
                .find(|f| available.contains(f))
                .cloned()
                .ok_or_else(|| {
                    io::Error::other("Font family could not be resolved by the platform")
                })?;
            let id = system.resolve_font(&gpui::font(family.clone()));
            if system.units_per_em(id) != u32::from(preview.units_per_em) {
                return Err(io::Error::other(
                    "Resolved font metrics do not match the asset",
                ));
            }
            if let Some((registered, _)) = self.registered_fonts.last_mut() {
                *registered = family.clone();
            }
            Ok(family)
        })();
        match result {
            Ok(family) => preview.family = family,
            Err(error) => {
                asset.font = None;
                asset.preview_error = Some(error.to_string());
            }
        }
    }
    pub(super) fn append_font_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(font) = self.inspected.as_mut().and_then(|a| a.font.as_mut()) {
            let remaining = 1024usize.saturating_sub(font.text.chars().count());
            font.text.extend(
                text.chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .take(remaining),
            );
            cx.notify();
        }
    }
    fn font_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => window.focus(&self.focus, cx),
            "backspace" => {
                if let Some(font) = self.inspected.as_mut().and_then(|a| a.font.as_mut()) {
                    font.text.pop();
                    cx.notify();
                }
            }
            "enter" => self.append_font_text("\n", cx),
            "v" if event.keystroke.modifiers.control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.append_font_text(&text, cx);
                }
            }
            _ if event.keystroke.modifiers.control => {}
            _ => {
                if let Some(text) = event.keystroke.key_char.as_ref() {
                    self.append_font_text(text, cx);
                }
            }
        }
    }
    fn change_glyph_page(&mut self, next: bool, cx: &mut Context<Self>) {
        if let Some(font) = self.inspected.as_mut().and_then(|a| a.font.as_mut()) {
            let pages = font.glyphs.len().max(1).div_ceil(GLYPH_PAGE);
            font.page = if next {
                (font.page + 1).min(pages - 1)
            } else {
                font.page.saturating_sub(1)
            };
            cx.notify();
        }
    }
    pub(super) fn font_panel(
        &self,
        asset: &Asset,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let button = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .role(Role::Button)
                .px_3()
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
            .when_some(asset.font.as_ref(), |p, font| {
                let pages = font.glyphs.len().max(1).div_ceil(GLYPH_PAGE);
                let placeholder: String = font
                    .glyphs
                    .iter()
                    .copied()
                    .filter(|c| !c.is_whitespace())
                    .take(30)
                    .collect();
                p.child(div().text_sm().child(format!(
                    "{} | {} {}",
                    font.family,
                    font.glyphs.len(),
                    self.t("Glyphs")
                )))
                .child(
                    div()
                        .id(("font-grid", font.page))
                        .h(px(
                            (f32::from(window.viewport_size().height) - 420.).max(100.)
                        ))
                        .overflow_y_scroll()
                        .border_1()
                        .border_color(rgb(0x6c757d))
                        .bg(rgb(0x2c3136))
                        .p_2()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .content_start()
                        .children(
                            font.glyphs
                                .iter()
                                .skip(font.page * GLYPH_PAGE)
                                .take(GLYPH_PAGE)
                                .map(|&ch| {
                                    div()
                                        .id(("font-glyph", ch as usize))
                                        .role(Role::Button)
                                        .w(px(32.))
                                        .h(px(32.))
                                        .font_family(font.family.clone())
                                        .text_size(px(20.))
                                        .rounded(px(3.))
                                        .bg(rgb(0x3c4147))
                                        .hover(|s| s.bg(rgb(0x57afe2)))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .child(ch.to_string())
                                        .tooltip(move |_, cx| {
                                            cx.new(|_| GlyphTip(format!("U+{:04X}", ch as u32)))
                                                .into()
                                        })
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.append_font_text(&ch.to_string(), cx)
                                        }))
                                }),
                        ),
                )
                .when(pages > 1, |p| {
                    p.child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(button("font-prev", "Previous", font.page > 0).on_click(
                                cx.listener(|view, _, _, cx| view.change_glyph_page(false, cx)),
                            ))
                            .child(self.fmt("Page {0} / {1}", &[&(font.page + 1), &pages]))
                            .child(button("font-next", "Next", font.page + 1 < pages).on_click(
                                cx.listener(|view, _, _, cx| view.change_glyph_page(true, cx)),
                            )),
                    )
                })
                .child(
                    div()
                        .id("font-preview-input")
                        .track_focus(&self.font_focus)
                        .h(px(120.))
                        .overflow_y_scroll()
                        .p(px(15.))
                        .bg(rgb(0x2c3136))
                        .border_1()
                        .border_color(rgb(if self.font_focus.is_focused(window) {
                            0x57afe2
                        } else {
                            0x6c757d
                        }))
                        .font_family(font.family.clone())
                        .text_size(px(32.))
                        .child(if font.text.is_empty() {
                            placeholder
                        } else {
                            font.text.clone()
                        })
                        .on_click(
                            cx.listener(|view, _, window, cx| window.focus(&view.font_focus, cx)),
                        )
                        .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                            view.font_key(event, window, cx)
                        })),
                )
                .child(
                    button("font-clear", "Clear preview text", false).on_click(cx.listener(
                        |view, _, _, cx| {
                            if let Some(f) = view.inspected.as_mut().and_then(|a| a.font.as_mut()) {
                                f.text.clear();
                                cx.notify();
                            }
                        },
                    )),
                )
            })
            .when(asset.font.is_none(), |p| {
                p.child(self.t("Native font preview unavailable; raw export remains available."))
            })
            .when_some(asset.preview_error.as_ref(), |p, e| {
                p.child(div().text_sm().text_color(rgb(0xefab85)).child(e.clone()))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .when(
                        asset.font.is_none()
                            && matches!(
                                self.active_build,
                                Some(
                                    crate::sources::ActiveBuild::Local(_)
                                        | crate::sources::ActiveBuild::Mpq(_)
                                )
                            ),
                        |p| {
                            p.child(
                                button("font-system-viewer", "Open in system viewer", false)
                                    .on_click(cx.listener(|view, _, _, cx| view.open_media(cx))),
                            )
                        },
                    )
                    .child(
                        button("font-export", "Export Selected", true).on_click(cx.listener(
                            |view, _, _, cx| {
                                if view.selected.is_empty() {
                                    view.export_asset(ExportFormat::Raw, None, cx)
                                } else {
                                    view.export_batch(ExportFormat::Raw, None, cx)
                                }
                            },
                        )),
                    ),
            )
            .when_some(self.export_status.as_ref(), |p, status| {
                p.child(status.render(self.prefs.language))
            })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_invalid_and_oversized_font_data() {
        assert!(inspect(b"OTTOinvalid").is_err());
        assert!(inspect(&vec![0; MAX_FONT_BYTES + 1]).is_err());
    }
}
