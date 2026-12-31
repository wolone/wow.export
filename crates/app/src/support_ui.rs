//! Offline, searchable help and upstream changelog; no network or source reset.
use crate::{SourceView, i18n::Language, text_ui::text_page};
use gpui::{
    Context, Div, FontWeight, IntoElement, KeyDownEvent, Role, Window, div, prelude::*, px, rgb,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SupportPage {
    Help,
    Changes,
    Settings,
}

const ARTICLES: [&str; 11] = [
    include_str!("../../../src/help_docs/KB001_RUNTIME_LOG.md"),
    include_str!("../../../src/help_docs/KB002_SUPPORT.md"),
    include_str!("../../../src/help_docs/KB003_KAKAPO.md"),
    include_str!("../../../src/help_docs/KB004_ALPHA_PREMUL.md"),
    include_str!("../../../src/help_docs/KB005_TRANSPARENCY.md"),
    include_str!("../../../src/help_docs/KB006_HEIGHTMAPS.md"),
    include_str!("../../../src/help_docs/KB007_EXPORT_MAPS.md"),
    include_str!("../../../src/help_docs/KB008_EMPTY_MAP.md"),
    include_str!("../../../src/help_docs/KB009_TEXTURE_SEAMS.md"),
    include_str!("../../../src/help_docs/KB010_ALPHA_MAP_SHADER.md"),
    include_str!("../../../src/help_docs/KB011_SHOWCASE.md"),
];
const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
const QUICK_EN: &str = "# Rust quick start\n\n1. Open a local WoW installation or select the Battle.net CDN and build.\n2. Listfile, TACT and matching DBD definitions load automatically; use local overrides when needed.\n3. Choose a resource category, filter by name or ID, select an asset and export the desired format.\n4. Maps: click tiles to select, then choose scene, heightmap, raw or minimap export. Split Alpha Maps are recommended for Blender.\n5. Install the bundled Blender add-on through Blender Preferences > Add-ons > Install from Disk.\n\nThe Rust build uses bounded CPU terrain and model previews. Original WebGL pixel parity and real-client performance remain unverified.";
const QUICK_ZH: &str = "# Rust 快速开始\n\n1. 打开魔兽世界本地安装目录，或选择 Battle.net CDN 与游戏版本。\n2. Listfile、TACT、匹配的 DBD 自动加载，必要时使用本地覆盖选项。\n3. 选择资源分类，按名称或 ID 筛选，预览并选择导出格式。\n4. 地图：点击地块选中，选择场景、高度图、原始文件或小地图导出。Blender 推荐分块 Alpha Maps。\n5. Blender 中打开偏好设置 > 插件 > 从磁盘安装，选择随包提供的 ZIP。\n\nRust 版本使用有界 CPU 地形和模型预览，尚未验证与原版 WebGL 像素严格一致及真实客户端性能。";

fn title(article: &str) -> &str {
    article
        .lines()
        .nth(1)
        .unwrap_or("")
        .trim_start_matches('#')
        .trim()
}
pub(super) fn matching_articles(query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    ARTICLES
        .iter()
        .enumerate()
        .filter_map(|(i, article)| {
            let header = article
                .lines()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            query
                .split_whitespace()
                .all(|word| header.contains(word))
                .then_some(i + 1)
        })
        .collect()
}
fn prose(text: &str) -> Div {
    div().flex().flex_col().gap_2().min_w_0().children(
        text.lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                let heading = line.starts_with('#');
                let text = if heading {
                    line.trim_start_matches('#').trim()
                } else {
                    line
                };
                div()
                    .min_w_0()
                    .when(heading, |p| {
                        p.font_weight(FontWeight::BOLD).text_size(px(18.)).pt_2()
                    })
                    .child(text.to_owned())
            }),
    )
}
impl SourceView {
    pub(super) fn open_support(&mut self, page: SupportPage, cx: &mut Context<Self>) {
        self.support_page = Some(page);
        self.support_scroll_page = 0;
        self.help_query.clear();
        self.help_selected = 0;
        cx.notify();
    }
    pub(super) fn close_support(&mut self, cx: &mut Context<Self>) {
        self.support_page = None;
        cx.notify();
    }
    pub(super) fn support_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().gap_1().children(
            [
                (SupportPage::Help, "Help"),
                (SupportPage::Settings, "Settings"),
                (SupportPage::Changes, "View Recent Changes"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (page, label))| {
                div()
                    .id(("support-button", i))
                    .role(Role::Button)
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(if self.support_page == Some(page) {
                        0x22b549
                    } else {
                        0x3c4147
                    }))
                    .text_sm()
                    .child(self.t(label))
                    .on_click(cx.listener(move |view, _, _, cx| view.open_support(page, cx)))
            }),
        )
    }
    pub(super) fn support_panel(
        &self,
        page: SupportPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let back = div()
            .id("support-back")
            .role(Role::Button)
            .cursor_pointer()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(rgb(0x3c4147))
            .child(self.t("Go Back"))
            .on_click(cx.listener(|view, _, _, cx| view.close_support(cx)));
        let narrow = f32::from(window.viewport_size().width) < 750.;
        let quick = if self.prefs.language == Language::Chinese {
            QUICK_ZH
        } else {
            QUICK_EN
        };
        let body = match page {
            SupportPage::Help => {
                if self.help_selected == 0 {
                    quick
                } else {
                    ARTICLES
                        .get(self.help_selected - 1)
                        .copied()
                        .unwrap_or(quick)
                        .split_once('\n')
                        .map_or(quick, |(_, body)| body)
                }
            }
            SupportPage::Changes => CHANGELOG,
            SupportPage::Settings => "",
        };
        let (part, pages) = text_page(body, self.support_scroll_page);
        let title_text = match page {
            SupportPage::Help => "Help",
            SupportPage::Changes => "Changelog",
            SupportPage::Settings => "Settings",
        };
        let show_quick = self.help_query.trim().is_empty()
            || "rust quick start 快速开始"
                .to_lowercase()
                .contains(&self.help_query.to_lowercase());
        let help_ids = matching_articles(&self.help_query);
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .role(Role::Button)
                .cursor_pointer()
                .px_2()
                .py_1()
                .bg(rgb(0x3c4147))
                .child(self.t(label))
        };
        div().flex_1().min_h_0().min_w_0().flex().flex_col().gap_2()
            .child(div().flex().justify_between().items_center().child(div().text_size(px(24.)).font_weight(FontWeight::BOLD).child(self.t(title_text))).child(back))
            .child(div().flex_1().min_h_0().min_w_0().flex().gap_3().when(narrow,|p|p.flex_col())
                .when(page==SupportPage::Help,|p|p.child(div().flex().flex_col().gap_2().min_h_0().min_w_0().when(!narrow,|p|p.w(px(300.)).flex_shrink_0()).when(narrow,|p|p.h(px(200.)))
                    .child(div().id("help-search").role(Role::TextInput).aria_label(self.t("Search help articles")).track_focus(&self.search_focus).px_3().py_2().rounded_md().bg(rgb(0x3c4147))
                        .on_click(cx.listener(|view,_,window,cx|window.focus(&view.search_focus,cx)))
                        .on_key_down(cx.listener(|view,event:&KeyDownEvent,_,cx|{
                            match event.keystroke.key.as_str(){
                                "backspace"=>{view.help_query.pop();},
                                "v" if event.keystroke.modifiers.control=>{if let Some(text)=cx.read_from_clipboard().and_then(|item|item.text()){view.append_help_query(&text);}},
                                _ if !event.keystroke.modifiers.control=>{if let Some(text)=&event.keystroke.key_char{view.append_help_query(text);}},
                                _=>{}
                            }
                            cx.notify();
                        }))
                        .child(if self.help_query.is_empty(){self.t("Search help articles").to_owned()}else{self.help_query.clone()}))
                    .child(div().id("help-articles").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap_1().children(show_quick.then_some(0).into_iter().chain(help_ids).map(|index|
                        div().id(("help-article",index)).role(Role::Button).cursor_pointer().p_2()
                            .bg(rgb(if index==self.help_selected{0x22b549}else{0x3c4147}))
                            .child(if index==0{self.t("Rust quick start")}else{title(ARTICLES[index-1])})
                            .on_click(cx.listener(move|view,_,_,cx|{view.help_selected=index;view.support_scroll_page=0;cx.notify();}))
                    )))
                ))
                .child(div().flex_1().min_h_0().min_w_0().flex().flex_col().gap_2()
                    .when(page==SupportPage::Changes || self.help_selected!=0,|p|p.child(div().text_sm().text_color(rgb(0xb7b9be)).child(self.t("Original JavaScript reference; some steps differ in the Rust version."))))
                    .child(div().id(("support-content",self.help_selected*64+self.support_scroll_page+if page==SupportPage::Changes{1024}else{0})).flex_1().min_h_0().min_w_0().overflow_y_scroll().bg(rgb(0x2c3136)).p_3().child(prose(part)))
                    .when(pages>1,|p|p.child(div().flex().items_center().gap_2()
                        .child(button("support-prev","Previous").on_click(cx.listener(|view,_,_,cx|{view.support_scroll_page=view.support_scroll_page.saturating_sub(1);cx.notify();})))
                        .child(self.fmt("Page {0} / {1}",&[&(self.support_scroll_page+1),&pages]))
                        .child(button("support-next","Next").on_click(cx.listener(move|view,_,_,cx|{view.support_scroll_page=(view.support_scroll_page+1).min(pages-1);cx.notify();})))
                    ))
                ))
    }
    fn append_help_query(&mut self, text: &str) {
        let remaining = 128usize.saturating_sub(self.help_query.chars().count());
        self.help_query
            .extend(text.chars().filter(|c| !c.is_control()).take(remaining));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_help_search_matches_kb_and_tags() {
        assert_eq!(matching_articles("").len(), 11);
        assert_eq!(matching_articles("KB007"), [7]);
        assert!(matching_articles("export maps").contains(&7));
        assert!(matching_articles("not-an-article").is_empty());
        assert!(title(ARTICLES[6]).contains("Exporting Maps"));
        assert!(CHANGELOG.starts_with("## 0.2.21"));
    }
}
