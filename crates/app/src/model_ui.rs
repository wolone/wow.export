//! Dedicated model workspace following the original preview, texture ribbon and sidebar.
use crate::{
    SourceView,
    assets::{self, Asset, ExportFormat, ExportOptions, Texture},
    model_export::ModelFormat,
    model_preview::{ModelPreview, PreviewOptions},
};
use gpui::{
    AppContext, Context, IntoElement, ObjectFit, Render, RenderImage, Role, Window, div, img,
    prelude::*, px, rgb,
};
use image::Frame;
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

pub(super) fn texture_ribbon(model: &ModelPreview) -> Vec<(u32, Arc<RenderImage>)> {
    model
        .textures
        .iter()
        .map(|(&id, image)| {
            let mut thumb = image::imageops::thumbnail(image, 64, 64);
            for pixel in thumb.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            (id, Arc::new(RenderImage::new([Frame::new(thumb)])))
        })
        .collect()
}
fn format_label(format: Option<ModelFormat>) -> &'static str {
    match format {
        Some(ModelFormat::Obj) => "OBJ/MTL",
        Some(ModelFormat::Gltf) => "glTF",
        Some(ModelFormat::Glb) => "GLB",
        Some(ModelFormat::Stl) => "STL",
        None => "RAW",
    }
}
struct RibbonTip(String);
impl Render for RibbonTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().bg(rgb(0x2c3136)).px_2().py_1().child(self.0.clone())
    }
}
impl SourceView {
    pub(super) fn preview_ribbon_texture(&mut self, id: u32, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        if !asset.ribbon.iter().any(|(file, _)| *file == id) {
            return;
        }
        let model_id = asset.id;
        let generated = asset
            .generated_textures
            .get(&id)
            .map(|texture| texture.bytes.clone());
        let Some(build) = self.active_build.clone() else {
            return;
        };
        let locale = self.locale;
        self.stop_animation();
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    match generated {
                        Some(bytes) => Texture::decode(&bytes, 0, 15),
                        None => build
                            .read_file(id, locale, &token)
                            .and_then(|bytes| Texture::decode(&bytes, 0, 15)),
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                if let Some(asset) = view.inspected.as_mut().filter(|a| a.id == model_id) {
                    match result {
                        Ok(texture) => {
                            if let Some((_, old)) = asset.ribbon_texture.replace((id, texture)) {
                                view.retired_images.push(old.image);
                            }
                        }
                        Err(error) => view.error = Some(error.to_string()),
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn close_ribbon_texture(&mut self, cx: &mut Context<Self>) {
        if let Some((_, texture)) = self
            .inspected
            .as_mut()
            .and_then(|a| a.ribbon_texture.take())
        {
            self.retired_images.push(texture.image);
            cx.notify();
        }
    }
    pub(super) fn export_ribbon_texture(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some((id, _)) = self
            .inspected
            .as_ref()
            .and_then(|a| a.ribbon_texture.as_ref())
        else {
            return;
        };
        let id = *id;
        let generated = self
            .inspected
            .as_ref()
            .and_then(|asset| asset.generated_textures.get(&id))
            .map(|texture| (texture.texture_type, texture.bytes.clone()));
        let Some(build) = self.active_build.clone() else {
            return;
        };
        let locale = self.locale;
        let overwrite = self.overwrite;
        let suggested = generated.as_ref().map_or_else(
            || format!("texture_{id}.png"),
            |(kind, _)| format!("skin_type_{kind}.png"),
        );
        let receiver = path.is_none().then(|| {
            let dir = self.prefs.export_directory();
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
                Some(receiver) => match receiver.await {
                    Ok(Ok(path)) => Ok(path),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                },
                None => Ok(path),
            };
            let result = match picked {
                Ok(Some(path)) => cx
                    .background_spawn(async move {
                        let bytes = match generated {
                            Some((_, bytes)) => (*bytes).clone(),
                            None => build.read_file(id, locale, &token)?,
                        };
                        assets::export(
                            &path,
                            &bytes,
                            ExportOptions {
                                format: ExportFormat::Png,
                                level: 0,
                                mask: 15,
                                overwrite,
                            },
                            &token,
                        )?;
                        Ok::<_, std::io::Error>(path)
                    })
                    .await
                    .map(Some)
                    .map_err(|e| e.to_string()),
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
    pub(super) fn set_model_options(&mut self, options: PreviewOptions, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if let Some(model) = self.inspected.as_mut().and_then(|a| a.model.as_mut()) {
            model.options = options;
            let (yaw, zoom, pose) = (model.yaw, model.zoom, model.pose);
            self.render_model(yaw, zoom, pose, cx);
        }
    }
    fn display_options(&self, model: &ModelPreview, cx: &mut Context<Self>) -> impl IntoElement {
        let options = model.options;
        let toggles = [
            (
                "Show Grid",
                options.grid,
                PreviewOptions {
                    grid: !options.grid,
                    ..options
                },
            ),
            (
                "Show Wireframe",
                options.wireframe,
                PreviewOptions {
                    wireframe: !options.wireframe,
                    ..options
                },
            ),
            (
                "Show Bones",
                options.bones,
                PreviewOptions {
                    bones: !options.bones,
                    ..options
                },
            ),
            (
                "Show Textures",
                options.textures,
                PreviewOptions {
                    textures: !options.textures,
                    ..options
                },
            ),
            (
                "Show Background",
                options.background,
                PreviewOptions {
                    background: !options.background,
                    ..options
                },
            ),
        ];
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_sm().child(self.t("Preview")))
            .children(
                toggles
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| *i != 2 || !model.mesh.rig.bones.is_empty())
                    .map(|(i, (label, active, next))| {
                        div()
                            .id(("model-display-option", i))
                            .role(Role::Button)
                            .text_sm()
                            .cursor_pointer()
                            .child(format!(
                                "{} {}",
                                if active { "[x]" } else { "[ ]" },
                                self.t(label)
                            ))
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.set_model_options(next, cx)),
                            )
                    }),
            )
    }
    pub(super) fn model_export_option_controls(
        &self,
        format: Option<ModelFormat>,
        all_formats: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let options = self.prefs.model_options;
        let raw_skins = format.is_none()
            && self.prefs.raw_model_options.skins
            && self
                .inspected
                .as_ref()
                .is_some_and(|asset| asset.bytes.starts_with(b"MD21"));
        let is_m2 = self.inspected.as_ref().is_some_and(|asset| {
            asset.bytes.starts_with(b"MD20") || asset.bytes.starts_with(b"MD21")
        });
        let raw_wmo = format.is_none()
            && self.inspected.as_ref().is_some_and(|asset| {
                asset.bytes.starts_with(b"REVM") || asset.bytes.starts_with(b"MD20")
            });
        div().flex().flex_wrap().gap_1().children(
            [
                (
                    "Export model textures",
                    options.textures,
                    raw_skins || raw_wmo || format.is_some_and(|f| f != ModelFormat::Stl),
                ),
                (
                    "Export texture alpha",
                    options.alpha,
                    options.textures && format.is_some_and(|f| f != ModelFormat::Stl),
                ),
                (
                    "Export animations",
                    options.animations,
                    matches!(format, Some(ModelFormat::Gltf | ModelFormat::Glb)),
                ),
                (
                    "Apply pose",
                    options.apply_pose,
                    is_m2
                        && (all_formats
                            || matches!(format, Some(ModelFormat::Obj | ModelFormat::Stl))),
                ),
            ]
            .into_iter()
            .enumerate()
            .filter(|(_, (_, _, visible))| *visible)
            .map(|(index, (label, active, _))| {
                div()
                    .id(("model-option", index))
                    .role(Role::Button)
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .bg(rgb(if active { 0x22b549 } else { 0x3c4147 }))
                    .child(format!(
                        "{} {}",
                        if active { "[x]" } else { "[ ]" },
                        self.t(label)
                    ))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if !view.loading {
                            let mut options = view.prefs.model_options;
                            match index {
                                0 => options.textures = !options.textures,
                                1 => options.alpha = !options.alpha,
                                2 => options.animations = !options.animations,
                                _ => options.apply_pose = !options.apply_pose,
                            }
                            view.prefs.remember_model_options(options);
                            cx.notify();
                        }
                    }))
            }),
        )
    }
    fn raw_model_controls(
        &self,
        wmo: bool,
        legacy_m2: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let options = self.prefs.raw_model_options;
        div().flex().flex_wrap().gap_1().children(
            [
                (
                    "Export raw skins",
                    options.skins,
                    !wmo || options.wmo_doodads,
                ),
                (
                    "Export raw skeleton",
                    options.skeleton,
                    !legacy_m2 && (!wmo || options.wmo_doodads),
                ),
                (
                    "Export raw bones",
                    options.bones,
                    !legacy_m2 && (!wmo || options.wmo_doodads),
                ),
                (
                    "Export raw animations",
                    options.animations,
                    !wmo || options.wmo_doodads,
                ),
                ("Export raw WMO groups", options.wmo_groups, wmo),
                ("Export raw WMO doodads", options.wmo_doodads, wmo),
            ]
            .into_iter()
            .enumerate()
            .filter(|(_, (_, _, visible))| *visible)
            .map(|(index, (label, active, _))| {
                div()
                    .id(("raw-model-option", index))
                    .role(Role::Button)
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .bg(rgb(if active { 0x22b549 } else { 0x3c4147 }))
                    .child(format!(
                        "{} {}",
                        if active { "[x]" } else { "[ ]" },
                        self.t(label)
                    ))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if !view.loading {
                            let mut options = view.prefs.raw_model_options;
                            match index {
                                0 => options.skins = !options.skins,
                                1 => options.skeleton = !options.skeleton,
                                2 => options.bones = !options.bones,
                                3 => options.animations = !options.animations,
                                4 => options.wmo_groups = !options.wmo_groups,
                                _ => options.wmo_doodads = !options.wmo_doodads,
                            }
                            view.prefs.remember_raw_model_options(options);
                            cx.notify();
                        }
                    }))
            }),
        )
    }
    pub(super) fn model_panel(
        &self,
        asset: &Asset,
        model: &ModelPreview,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let wide = crate::wide_workspace(window.viewport_size().width);
        let height = (f32::from(window.viewport_size().height) - 300.).max(180.);
        let selected_format = self.model_export_format;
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
                            .gap_1()
                            .child(
                                div().text_sm().truncate().child(
                                    asset
                                        .display_name
                                        .clone()
                                        .unwrap_or_else(|| format!("#{}", asset.id)),
                                ),
                            )
                            .child(
                                div()
                                    .bg(rgb(0x2c3136))
                                    .relative()
                                    .h(px(height))
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_h_0()
                                            .when_some(
                                                asset.ribbon_texture.as_ref(),
                                                |p, (id, texture)| {
                                                    p.child(
                                                        img(texture.image.clone())
                                                            .w_full()
                                                            .h_full()
                                                            .object_fit(ObjectFit::Contain),
                                                    )
                                                    .child(
                                                        div()
                                                            .absolute()
                                                            .top_0()
                                                            .left_0()
                                                            .right_0()
                                                            .flex()
                                                            .gap_2()
                                                            .child(
                                                                button(
                                                                    "close-model-texture",
                                                                    "Close Preview",
                                                                    false,
                                                                )
                                                                .on_click(cx.listener(
                                                                    |view, _, _, cx| {
                                                                        view.close_ribbon_texture(
                                                                            cx,
                                                                        )
                                                                    },
                                                                )),
                                                            )
                                                            .child(
                                                                button(
                                                                    "export-ribbon",
                                                                    "Export texture PNG",
                                                                    true,
                                                                )
                                                                .on_click(cx.listener(
                                                                    |view, _, _, cx| {
                                                                        view.export_ribbon_texture(
                                                                            None, cx,
                                                                        )
                                                                    },
                                                                )),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .absolute()
                                                            .bottom(px(76.))
                                                            .left_0()
                                                            .right_0()
                                                            .bg(rgb(0x111820))
                                                            .text_center()
                                                            .child(format!(
                                                                "{} | {} x {}",
                                                                asset.generated_textures.get(id).map_or_else(||format!("#{id}"),|texture|self.fmt("Generated skin type {0}",&[&texture.texture_type])),
                                                                texture.width, texture.height
                                                            )),
                                                    )
                                                },
                                            )
                                            .when(asset.ribbon_texture.is_none(), |p| {
                                                p.child(
                                                    img(model.image.clone())
                                                        .w_full()
                                                        .h_full()
                                                        .object_fit(ObjectFit::Contain),
                                                )
                                            }),
                                    )
                                    .when(!asset.ribbon.is_empty(), |p| {
                                        p.child(
                                            div()
                                                .id("texture-ribbon")
                                                .h(px(72.))
                                                .overflow_x_scroll()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .px_2()
                                                .children(asset.ribbon.iter().map(
                                                    |(id, image)| {
                                                        let id = *id;
                                                        let label = asset.generated_textures.get(&id).map_or_else(||self.listfile.as_ref().and_then(|l|l.name(id)).map(str::to_owned).unwrap_or_else(||format!("#{id}")),|texture|self.fmt("Generated skin type {0}",&[&texture.texture_type]));
                                                        div()
                                                            .id(("model-ribbon", id as usize))
                                                            .role(Role::Button)
                                                            .w(px(64.))
                                                            .h(px(64.))
                                                            .flex_shrink_0()
                                                            .border_1()
                                                            .border_color(rgb(0x6c757d))
                                                            .hover(|s| {
                                                                s.border_color(rgb(0xffffff))
                                                            })
                                                            .cursor_pointer()
                                                            .child(
                                                                img(image.clone())
                                                                    .size_full()
                                                                    .object_fit(ObjectFit::Contain),
                                                            )
                                                            .tooltip(move |_, cx| {
                                                                cx.new(|_| RibbonTip(label.clone()))
                                                                    .into()
                                                            })
                                                            .on_click(cx.listener(
                                                                move |view, _, _, cx| {
                                                                    view.preview_ribbon_texture(
                                                                        id, cx,
                                                                    )
                                                                },
                                                            ))
                                                    },
                                                )),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .justify_end()
                                    .child(
                                        button(
                                            "model-format-export",
                                            format_label(selected_format),
                                            true,
                                        )
                                        .on_click(
                                            cx.listener(
                                                move |view, _, _, cx| match selected_format {
                                                    Some(format) => {
                                                        view.export_model(format, None, cx)
                                                    }
                                                    None => view.export_model_raw(None,cx),
                                                },
                                            ),
                                        ),
                                    )
                                    .child(button("model-menu-toggle", "▼", false).on_click(
                                        cx.listener(|view, _, _, cx| {
                                            view.model_menu_open = !view.model_menu_open;
                                            cx.notify();
                                        }),
                                    )),
                            )
                            .when(selected_format.is_none() && asset.bytes.starts_with(b"MD21"),|p|p.child(self.raw_model_controls(false,false,cx)))
                            .when(selected_format.is_none() && asset.bytes.starts_with(b"MD20")&&asset.bytes.get(4..8)==Some(&264u32.to_le_bytes()),|p|p.child(self.raw_model_controls(false,true,cx)))
                            .when(selected_format.is_none() && asset.bytes.starts_with(b"REVM"),|p|p.child(self.raw_model_controls(true,false,cx)))
                            .when(selected_format==Some(ModelFormat::Obj)&&asset.bytes.starts_with(b"REVM"),|p|p.child(
                                button("split-wmo-groups","Split WMO Groups",self.prefs.split_wmo_groups).on_click(cx.listener(|view,_,_,cx|{
                                    if !view.loading{view.prefs.remember_split_wmo_groups(!view.prefs.split_wmo_groups);cx.notify();}
                                }))
                            ))
                            .child(self.model_export_option_controls(selected_format,false,cx))
                             .when((asset.bytes.starts_with(b"MD21")||asset.bytes.starts_with(b"MD20"))&&matches!(selected_format,Some(ModelFormat::Obj|ModelFormat::Stl)),|p|p.child(
                                button("model-export-collision",if self.model_export_collision{"☑ Export collision OBJ"}else{"☐ Export collision OBJ"},self.model_export_collision)
                                    .on_click(cx.listener(|view,_,_,cx|{if !view.loading{view.model_export_collision = !view.model_export_collision;cx.notify();}}))
                            ))
                            .when(self.model_menu_open, |p| {
                                p.child(
                                    div().flex().flex_wrap().justify_end().gap_2().children(
                                        [
                                            Some(ModelFormat::Obj),
                                            Some(ModelFormat::Gltf),
                                            Some(ModelFormat::Glb),
                                            Some(ModelFormat::Stl),
                                            None,
                                        ]
                                        .into_iter()
                                        .enumerate()
                                        .map(
                                            |(i, format)| {
                                                div()
                                                    .id(("model-format-option", i))
                                                    .role(Role::Button)
                                                    .px_2()
                                                    .py_1()
                                                    .rounded_md()
                                                    .bg(rgb(if format == selected_format {
                                                        0x22b549
                                                    } else {
                                                        0x3c4147
                                                    }))
                                                    .cursor_pointer()
                                                    .child(format_label(format))
                                                    .on_click(cx.listener(move |view, _, _, cx| {
                                                        view.model_export_format = format;view.prefs.remember_model_format(format);
                                                        view.model_menu_open = false;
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
                            .bg(rgb(0x2c3136))
                            .p_2()
                            .min_w_0()
                            .when(wide, |p| p.w(px(175.)).flex_shrink_0())
                            .child(self.display_options(model, cx))
                            .child(div().text_sm().child(self.t("Camera and model groups")))
                            .child(self.model_controls(model, cx, false))
                            .when_some(asset.wmo_doodads.as_ref(),|p,wmo|p.child(self.wmo_controls(wmo,cx)))
                            .when(asset.wmo_minimap.is_some(),|p|p.child(self.wmo_minimap_button(cx)))
                            .when(asset.character_model.is_some()&&asset.npc_display.is_none(), |p| {
                                p.child(self.character_controls(cx)).child(self.player_equipment_controls(cx))
                            })
                            .when(asset.npc_display.is_some(), |p| {
                                p.child(self.npc_equipment_controls(cx))
                            }),
                    ),
            )
            .when_some(asset.preview_error.as_ref(), |p, e| {
                p.child(div().text_sm().text_color(rgb(0xefab85)).child(e.clone()))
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
