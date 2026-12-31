//! Settings use the already implemented export options and local preferences.
use crate::{LOCALES, SourceView, assets::ExportFormat, i18n::Language, model_export::ModelFormat};
use gpui::{Context, FontWeight, IntoElement, PathPromptOptions, Role, div, prelude::*, px, rgb};

impl SourceView {
    fn choose_export_directory(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.t("Select export directory").into()),
        });
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = match receiver.await {
                Ok(Ok(paths)) => Ok(paths.and_then(|p| p.into_iter().next())),
                Ok(Err(e)) => Err(e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                match result {
                    Ok(Some(path)) => {
                        if let Err(e) = view.prefs.remember_export_directory(&path) {
                            view.error = Some(e.to_string());
                        }
                    }
                    Ok(None) => {}
                    Err(e) => view.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn settings_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .role(Role::Button)
                .cursor_pointer()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgb(if active { 0x22b549 } else { 0x3c4147 }))
                .child(self.t(label))
        };
        let section = |title: &'static str| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_md()
                .bg(rgb(0x2c3136))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(18.))
                        .child(self.t(title)),
                )
        };
        div().flex_1().min_h_0().flex().flex_col().gap_2()
            .child(div().flex().items_center().justify_between().child(div().text_size(px(24.)).font_weight(FontWeight::BOLD).child(self.t("Settings"))).child(button("settings-back","Go Back",false).on_click(cx.listener(|view,_,_,cx|view.close_support(cx)))))
            .child(div().id("settings-scroll").overflow_y_scroll().flex_1().min_h_0().flex().flex_col().gap_3()
                .child(section("Export Directory")
                    .child(self.t("Batch exports use the configured directory; single-file dialogs start there."))
                    .child(div().text_sm().child(self.prefs.export_directory().display().to_string()))
                    .child(div().flex().flex_wrap().gap_2()
                        .child(button("settings-dir","Select export directory",true).on_click(cx.listener(|view,_,_,cx|view.choose_export_directory(cx))))
                        .child(button("settings-dir-reset","Use default directory",false).on_click(cx.listener(|view,_,_,cx|{if !view.loading{view.prefs.reset_export_directory();cx.notify();}})))
                    )
                )
                .child(section("Language").child(div().flex().flex_wrap().gap_2().children(Language::ALL.into_iter().enumerate().map(|(i,lang)|div().id(("settings-language",i)).role(Role::Button).cursor_pointer().px_3().py_2().bg(rgb(if self.prefs.language==lang{0x22b549}else{0x3c4147})).child(lang.name()).on_click(cx.listener(move|view,_,_,cx|view.set_ui_language(lang,cx)))))))
                .child(section("Game data locale").child(div().flex().flex_wrap().gap_2().children(LOCALES.into_iter().map(|(mask,label)|div().id(("settings-locale",mask as usize)).role(Role::Button).cursor_pointer().px_3().py_2().bg(rgb(if self.locale==mask{0x22b549}else{0x3c4147})).child(label).on_click(cx.listener(move|view,_,_,cx|view.select_locale(mask,cx)))))))
                .child(section("Texture export format").child(div().flex().flex_wrap().gap_2().children([(ExportFormat::Png,"PNG"),(ExportFormat::Webp,"WebP"),(ExportFormat::Raw,"RAW")].into_iter().enumerate().map(|(i,(format,label))|div().id(("settings-texture",i)).role(Role::Button).cursor_pointer().px_3().py_2().bg(rgb(if self.texture_export_format==format{0x22b549}else{0x3c4147})).child(label).on_click(cx.listener(move|view,_,_,cx|{view.texture_export_format=format;view.prefs.remember_texture_format(format);cx.notify();}))))))
                .child(section("Model export format").child(div().flex().flex_wrap().gap_2().children([(Some(ModelFormat::Obj),"OBJ/MTL"),(Some(ModelFormat::Glb),"GLB"),(Some(ModelFormat::Gltf),"glTF"),(Some(ModelFormat::Stl),"STL"),(None,"RAW")].into_iter().enumerate().map(|(i,(format,label))|div().id(("settings-model",i)).role(Role::Button).cursor_pointer().px_3().py_2().bg(rgb(if self.model_export_format==format{0x22b549}else{0x3c4147})).child(label).on_click(cx.listener(move|view,_,_,cx|{view.model_export_format=format;view.prefs.remember_model_format(format);cx.notify();}))))))
                .child(section("Search filters").child(self.t("Use optional regex in resource lists and Data, with Column:value for Data. Invalid regex falls back to literal matching.")).child(button("settings-regex",if self.prefs.regex_filters{"☑ Regex"}else{"☐ Regex"},self.prefs.regex_filters).on_click(cx.listener(|view,_,_,cx|view.toggle_resource_regex(cx)))))
                .child(section("Export safety")
                    .child(self.t("Overwrite and destructive SQL options reset to off at startup."))
                    .child(div().flex().flex_wrap().gap_2()
                        .child(button("settings-overwrite",if self.overwrite{"☑ Overwrite files"}else{"☐ Overwrite files"},self.overwrite).on_click(cx.listener(|view,_,_,cx|{if !view.loading{view.overwrite = !view.overwrite;cx.notify();}})))
                        .child(button("settings-ddl",if self.data_sql_ddl{"☑ Include DROP/CREATE TABLE"}else{"☐ Include DROP/CREATE TABLE"},self.data_sql_ddl).on_click(cx.listener(|view,_,_,cx|{if !view.loading{view.data_sql_ddl = !view.data_sql_ddl;cx.notify();}})))
                    )
                )
            )
    }
}
