//! Native source selector and app chrome following the original NW.js layout.
use crate::SourceView;
use gpui::{
    Context, Div, FontWeight, IntoElement, ObjectFit, RenderImage, Role, Stateful, div, img,
    prelude::*, px, rgb, svg,
};
use image::Frame;
use std::{path::PathBuf, sync::Arc};

pub(super) fn brand_logo() -> Option<Arc<RenderImage>> {
    let mut pixels = image::load_from_memory(include_bytes!("../../../src/images/logo.png"))
        .ok()?
        .thumbnail(32, 32)
        .to_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

impl SourceView {
    fn source_card(
        &self,
        id: &'static str,
        icon: &'static [u8],
        title: &'static str,
        subtitle: &'static str,
        recent: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .role(Role::Button)
            .cursor_pointer()
            .w_full()
            .max_w(px(700.))
            .min_h(px(120.))
            .border_2()
            .border_dashed()
            .border_color(rgb(0x6c757d))
            .rounded_xl()
            .p_5()
            .flex()
            .items_center()
            .gap_5()
            .hover(|style| style.border_color(rgb(0xffffff)))
            .child(
                svg()
                    .data(icon)
                    .w(px(80.))
                    .h(px(80.))
                    .flex_shrink_0()
                    .text_color(rgb(0xffffff)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffffff))
                            .child(self.t(title)),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .text_color(rgb(0xb7b9be))
                            .child(self.t(subtitle)),
                    )
                    .when_some(recent, |panel, path| {
                        let p = path.clone();
                        panel.child(
                            div()
                                .id("recent-installation")
                                .role(Role::Button)
                                .cursor_pointer()
                                .text_sm()
                                .text_color(rgb(0x57afe2))
                                .truncate()
                                .child(format!(
                                    "{} {}",
                                    self.t("Recent installation:"),
                                    path.display()
                                ))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    cx.stop_propagation();
                                    view.load_installation(Some(p.clone()), cx);
                                })),
                        )
                    }),
            )
    }

    pub(super) fn original_source_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().id("source-scroll").flex_1().min_h_0().min_w_0().overflow_y_scroll().flex().flex_col().items_center().p_4().gap_4()
            .when(self.builds.is_empty(), |panel| {
                panel.child(self.source_card("open-installation",include_bytes!("../../../src/images/wow_logo.svg"),
                    "Open Local Installation (Recommended)","Explore a locally installed World of Warcraft installation on your machine",self.prefs.recent.clone(),cx)
                    .on_click(cx.listener(|view,_,_,cx|view.open_installation(cx))))
                .child(self.source_card("source-remote",include_bytes!("../../../src/images/import_battlenet.svg"),
                    "Use Battle.net CDN","Explore available builds without installation directly from the Battle.net servers",None,cx)
                    .on_click(cx.listener(|view,_,_,cx|{view.remote_visible = !view.remote_visible;cx.notify();})))
                .when(self.remote_visible, |panel| panel.child(div().w_full().max_w(px(700.)).child(self.remote_panel(cx))))
                .child(self.source_card("source-legacy",include_bytes!("../../../src/images/mpq.svg"),
                    "Open Legacy Installation","Explore a legacy MPQ-based installation on your machine",None,cx)
                    .on_click(cx.listener(|view,_,_,cx|view.load_installation_kind(None,true,cx))))
                .child(div().flex().flex_wrap().gap_2().items_center().text_sm()
                    .child(div().id("import-tact").role(Role::Button).cursor_pointer().px_3().py_2().rounded_md().bg(rgb(0x3c4147))
                        .child(self.t("Import TACT keys")).on_click(cx.listener(|view,_,_,cx|view.load_tact_keys(None,cx))))
                    .when(self.prefs.tact_keys_path.is_some(),|row|row.child(div().id("reset-tact").role(Role::Button).cursor_pointer().px_3().py_2().rounded_md().bg(rgb(0x3c4147)).child(self.t("Use automatic TACT keys")).on_click(cx.listener(|view,_,_,cx|{if !view.loading{view.prefs.reset_tact_keys();view.tact_keys=None;cx.notify();}}))))
                    .child(self.tact_keys.as_ref().map_or_else(||self.t("No TACT keys loaded").to_owned(), |keys| self.fmt("{0} TACT keys",&[&keys.count()]))))
                .child(div().text_sm().text_color(rgb(0xb7b9be)).child(self.t("TACT keys are loaded automatically with CASC.")))
            })
            .when(!self.builds.is_empty(), |panel| {
                panel.child(div().w_full().max_w(px(550.)).flex().flex_col().gap_4().pt_6().items_center()
                    .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).text_color(rgb(0xffffff)).child(self.t("Select Build")))
                    .when_some(self.installation.as_ref(), |panel,path| panel.child(div().text_sm().text_color(rgb(0xb7b9be)).truncate().child(path.display().to_string())))
                    .child(div().id("build-list").w_full().flex().flex_col().gap_2().children(self.builds.iter().enumerate().map(|(index,build)| {
                        div().id(("build",index)).role(Role::Button).cursor_pointer().w_full().border_2().border_dashed().border_color(rgb(0x6c757d)).rounded_lg().p_3()
                            .hover(|style| style.border_color(rgb(0x22b549)).text_color(rgb(0x22b549)))
                            .child(div().flex().items_center().gap_3()
                                .child(svg().data(include_bytes!("../../../src/fa-icons/cube.svg")).w(px(32.)).h(px(32.)).text_color(rgb(0xd5d6d7)))
                                .child(div().flex_1().min_w_0().flex().flex_col()
                                    .child(build.product.clone()).child(self.t(&build.version).to_owned())))
                            .on_click(cx.listener(move |view,_,_,cx|view.load_build(index,cx)))
                    })))
                    .child(div().id("return-installations").role(Role::Button).cursor_pointer().text_color(rgb(0x57afe2)).child(self.t("Return to Installations"))
                        .on_click(cx.listener(|view,_,_,cx|view.return_to_installations(cx)))))
            })
    }

    pub(super) fn original_brand(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("brand-home")
            .role(Role::Button)
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_2()
            .when_some(self.brand_logo.as_ref(), |panel, logo| {
                panel.child(
                    img(logo.clone())
                        .w(px(32.))
                        .h(px(32.))
                        .object_fit(ObjectFit::Contain),
                )
            })
            .child(
                div()
                    .text_size(px(25.))
                    .font_weight(FontWeight::BOLD)
                    .child("wow.export"),
            )
            .on_click(cx.listener(|view, _, _, cx| view.return_to_installations(cx)))
    }

    pub(super) fn original_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().border_t_1().border_color(rgb(0x6c757d)).bg(rgb(0x2c3136)).flex().flex_col().items_center().justify_center().min_h(px(56.)).px_4().py_2().gap_1().text_sm()
            .child(div().flex().flex_wrap().items_center().justify_center().gap_3().children([
                ("Website","https://www.kruithne.net/wow.export/"),("Discord","https://discord.gg/kC3EzAYBtf"),("Patreon","https://patreon.com/Kruithne"),("GitHub","https://github.com/Kruithne/wow.export")
            ].into_iter().enumerate().map(|(i,(name,url))|
                div().id(("footer-link",i)).role(Role::Button).cursor_pointer().font_weight(FontWeight::BOLD).child(self.t(name))
                    .hover(|s|s.text_color(rgb(0xffffff))).on_click(cx.listener(move |_,_,_,cx|cx.open_url(url)))
            )))
            .child(div().text_xs().text_color(rgb(0xb7b9be)).child(self.t("World of Warcraft and related trademarks are registered trademarks of Blizzard Entertainment whom this application is not affiliated with.")))
    }
}
