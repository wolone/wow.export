//! Native, bounded preformatted text viewer with exact raw export.
use crate::{
    SourceView,
    assets::{Asset, ExportFormat},
};
use gpui::{ClipboardItem, Context, IntoElement, Role, Window, div, prelude::*, px, rgb};

const PAGE_BYTES: usize = 16 * 1024;
const MAX_TEXT_BYTES: usize = 1024 * 1024;
pub(super) fn text_content(bytes: &[u8]) -> Option<&str> {
    if bytes.len() > MAX_TEXT_BYTES {
        return None;
    }
    std::str::from_utf8(bytes).ok().filter(|text| {
        !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    })
}
pub(super) fn text_page(text: &str, page: usize) -> (&str, usize) {
    let pages = text.len().max(1).div_ceil(PAGE_BYTES);
    let page = page.min(pages - 1);
    let start = text.floor_char_boundary(page * PAGE_BYTES);
    let end = text.floor_char_boundary(((page + 1) * PAGE_BYTES).min(text.len()));
    (&text[start..end], pages)
}
impl SourceView {
    pub(super) fn change_text_page(&mut self, next: bool, cx: &mut Context<Self>) {
        if let Some(asset) = self.inspected.as_mut()
            && let Some(text) = text_content(&asset.bytes)
        {
            let (_, pages) = text_page(text, asset.text_page);
            asset.text_page = if next {
                (asset.text_page + 1).min(pages - 1)
            } else {
                asset.text_page.saturating_sub(1)
            };
            cx.notify();
        }
    }
    pub(super) fn text_panel(
        &self,
        asset: &Asset,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let text = text_content(&asset.bytes);
        let (part, pages) = text.map_or(("", 1), |t| text_page(t, asset.text_page));
        let height = (f32::from(window.viewport_size().height) - 280.).max(160.);
        let button = |id: &'static str, label: &'static str, enabled: bool| {
            div()
                .id(id)
                .role(Role::Button)
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgb(if enabled { 0x22b549 } else { 0x3c4147 }))
                .cursor_pointer()
                .child(self.t(label))
        };
        div().flex().flex_col().gap_2().min_w_0()
            .child(div().text_sm().truncate().child(asset.display_name.clone().unwrap_or_else(||format!("#{}",asset.id))))
            .child(div().id(("text-preview",asset.text_page)).h(px(height)).w_full().bg(rgb(0x2c3136)).overflow_y_scroll().overflow_x_scroll().p(px(15.))
                .when(text.is_some(),|p|p.child(div().font_family("Consolas").text_sm().whitespace_nowrap().child(part.to_owned())))
                .when(text.is_none(),|p|p.child(self.t("Text preview requires valid UTF-8 up to 1 MiB; raw export remains available."))))
            .when(pages>1,|p|p.child(div().flex().items_center().gap_2()
                .child(button("text-prev","Previous",asset.text_page>0).on_click(cx.listener(|view,_,_,cx|view.change_text_page(false,cx))))
                .child(self.fmt("Page {0} / {1}",&[&(asset.text_page+1),&pages]))
                .child(button("text-next","Next",asset.text_page+1<pages).on_click(cx.listener(|view,_,_,cx|view.change_text_page(true,cx))))))
            .child(div().flex().flex_wrap().justify_end().gap_2()
                .when(text.is_some(),|row| row.child(button("text-copy","Copy to Clipboard",true).on_click(cx.listener(|view,_,_,cx|{
                    if let Some(asset)=view.inspected.as_ref() && let Some(text)=text_content(&asset.bytes) {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                    }
                }))))
                .child(button("text-export","Export Selected",true).on_click(cx.listener(|view,_,_,cx|{
                    if view.selected.is_empty(){view.export_asset(ExportFormat::Raw,None,cx);}
                    else {view.export_batch(ExportFormat::Raw,None,cx);}
                }))))
            .when_some(self.export_status.as_ref(),|p,status|p.child(status.render(self.prefs.language)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_preserve_complete_utf8_and_no_markup_interpretation() {
        let text = format!("{}中文\r\n<xml>\tend", "a".repeat(PAGE_BYTES - 1));
        let (a, pages) = text_page(&text, 0);
        let (b, _) = text_page(&text, 1);
        assert_eq!(pages, 2);
        assert_eq!(format!("{a}{b}"), text);
        assert_eq!(text_content(text.as_bytes()), Some(text.as_str()));
        assert_eq!(text_content(&[0xff]), None);
        assert_eq!(text_content(b"a\x00b"), None);
        assert_eq!(text_content(&vec![b'a'; MAX_TEXT_BYTES + 1]), None);
    }
}
