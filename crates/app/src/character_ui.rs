use crate::{
    SourceView,
    catalog_ui::{TableContext, read_table},
};
use gpui::{AppContext, Context, IntoElement, Role, div, prelude::*, rgb};
use std::{
    io,
    sync::{Arc, atomic::AtomicBool},
};
use wow_export_core::{
    customization::{
        NpcBinding, hidden_groups, load_options, npc_equipment_models, npc_equipment_targets,
    },
    model::{M2, Mesh, Rig, attachment_points},
};

/// Load the original attachment lookup, preferring M2 and then its SKEL chain.
fn attached_equipment(
    context: &TableContext<'_>,
    display: u32,
    bytes: &[u8],
    base: Arc<Mesh>,
) -> io::Result<(Option<crate::ModelPreview>, usize)> {
    if !bytes.starts_with(b"MD21") {
        return Ok((None, 0));
    }
    let mut points = attachment_points(bytes)?;
    let model = M2::parse(bytes)?;
    let read = |id| context.build.read_file(id, context.locale, context.cancel);
    let mut skeleton = model.skeleton_id;
    let mut seen = std::collections::BTreeSet::new();
    while let Some(id) = skeleton {
        if !seen.insert(id) || seen.len() > 8 {
            return Err(io::Error::other(
                "cyclic or excessive skeleton attachment chain",
            ));
        }
        let data = read(id)?;
        for (id, point) in attachment_points(&data)? {
            points.entry(id).or_insert(point);
        }
        skeleton = Rig::from_skel(&data)?.parent_skeleton;
    }
    if points.is_empty() && base.rig.bones.is_empty() {
        return Ok((None, 0));
    }
    let attachments =
        npc_equipment_models(display, |table, fields| read_table(context, table, fields))?;
    let mut combined = (*base).clone();
    let mut added = 0;
    let mut skipped = 0;
    for attachment in attachments {
        let result = (|| {
            let bytes = read(attachment.model)?;
            let mut child = M2::parse(&bytes)?;
            if let Some(id) = attachment.texture {
                child.set_equipment_texture(id);
            }
            match attachment.binding {
                NpcBinding::Attachment(id) => {
                    let point = points
                        .get(&id)
                        .copied()
                        .ok_or_else(|| io::Error::other("attachment point unavailable"))?;
                    let mesh = child.mesh(&read(child.skin_ids[0])?)?;
                    combined.attach(mesh, point, &attachment.model.to_string())
                }
                NpcBinding::Collection(geosets) => {
                    if let Some(id) = child.skeleton_id {
                        child.rig = crate::model_preview::load_skeleton(id, &mut |id| read(id))?;
                    }
                    let mut mesh = child.mesh(&read(child.skin_ids[0])?)?;
                    if !geosets.is_empty() {
                        mesh.primitives.retain(|p| {
                            p.name
                                .strip_prefix("geoset_")
                                .and_then(|name| name.split('_').next())
                                .and_then(|id| id.parse::<u32>().ok())
                                .is_some_and(|id| geosets.contains(&id))
                        });
                    }
                    if mesh.primitives.is_empty() {
                        return Err(io::Error::other("collection has no matching geosets"));
                    }
                    combined.merge_collection(mesh, &attachment.model.to_string())
                }
            }
        })();
        if result.is_ok() {
            added += 1;
        } else {
            skipped += 1;
        }
    }
    Ok((
        (added > 0).then(|| crate::ModelPreview::with_textures(Arc::new(combined), read)),
        skipped,
    ))
}
impl SourceView {
    pub(super) fn toggle_npc_equipment(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if self.npc_equipment_applied {
            self.npc_equipment_applied = false;
            if let Some(asset) = self.inspected.as_mut()
                && let Some(model) = asset.model.as_mut()
            {
                if let Some(mut base) = asset.npc_base.take() {
                    Arc::make_mut(&mut base.mesh).rig = model.mesh.rig.clone();
                    model.mesh = base.mesh;
                    model.textures = base.textures;
                    self.retired_images.extend(
                        std::mem::replace(
                            &mut asset.ribbon,
                            crate::model_ui::texture_ribbon(model),
                        )
                        .into_iter()
                        .map(|(_, image)| image),
                    );
                    if let Some((_, texture)) = asset.ribbon_texture.take() {
                        self.retired_images.push(texture.image);
                    }
                }
                model.hidden = Arc::new(Default::default());
                let (yaw, zoom, pose) = (model.yaw, model.zoom, model.pose);
                self.render_model(yaw, zoom, pose, cx);
            }
            return;
        }
        let Some(display) = self.inspected.as_ref().and_then(|a| a.npc_display) else {
            return;
        };
        let (Some(build), Some(list)) = (self.active_build.clone(), self.listfile.clone()) else {
            self.error = Some("Load a creature catalog with local DBD definitions first".into());
            cx.notify();
            return;
        };
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let Some(model) = asset.model.as_ref() else {
            return;
        };
        let bytes = asset.bytes.clone();
        let base_mesh = model.mesh.clone();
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
        self.stop_animation();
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
                    let targets = npc_equipment_targets(display, |table, fields| {
                        read_table(&context, table, fields)
                    });
                    let attachments = attached_equipment(&context, display, &bytes, base_mesh);
                    (targets, attachments)
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                let (targets, attachments) = result;
                let (attached, skipped) = match attachments {
                    Ok(result) => result,
                    Err(error) => {
                        view.error = Some(format!("NPC attachment metadata unavailable: {error}"));
                        (None, 0)
                    }
                };
                match targets {
                    Ok(targets) if targets.is_empty() && attached.is_none() => {
                        if view.error.is_none() {
                            view.error = Some("No supported NPC equipment geometry found".into());
                        }
                    }
                    Ok(targets) => {
                        if let Some(asset) = view.inspected.as_mut()
                            && let Some(mut model) = asset.model.take()
                        {
                            let (yaw, zoom, pose, options) =
                                (model.yaw, model.zoom, model.pose, model.options);
                            if let Some(mut combined) = attached {
                                combined.hidden = Arc::new(hidden_groups(
                                    combined.mesh.primitives.iter().map(|p| &p.name),
                                    targets,
                                ));
                                combined.options = options;
                                view.retired_images.push(model.image.clone());
                                asset.npc_base = Some(model);
                                model = combined;
                                view.retired_images.extend(
                                    std::mem::replace(
                                        &mut asset.ribbon,
                                        crate::model_ui::texture_ribbon(&model),
                                    )
                                    .into_iter()
                                    .map(|(_, image)| image),
                                );
                                if let Some((_, texture)) = asset.ribbon_texture.take() {
                                    view.retired_images.push(texture.image);
                                }
                            } else {
                                model.hidden = Arc::new(hidden_groups(
                                    model.mesh.primitives.iter().map(|p| &p.name),
                                    targets,
                                ));
                            }
                            asset.model = Some(model);
                            view.npc_equipment_applied = true;
                            if skipped > 0 {
                                view.error =
                                    Some(format!("{skipped} NPC attachment models unavailable"));
                            }
                            view.render_model(yaw, zoom, pose, cx);
                        }
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn npc_equipment_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap_1().p_1()
            .child(div().id("npc-equipment").role(Role::Button).cursor_pointer()
                .child(self.t(if self.npc_equipment_applied {"Reset NPC equipment"} else {"Apply NPC equipment"}))
                .on_click(cx.listener(|view,_,_,cx| view.toggle_npc_equipment(cx))))
            .child(div().text_sm().child(self.t("Geosets, supported rigid attachments and skinned collection models. Skin composition and helmet visibility rules are not applied.")))
    }

    pub(super) fn load_character_options(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(model) = self.inspected.as_ref().and_then(|a| a.character_model) else {
            return;
        };
        let (Some(build), Some(list)) = (self.active_build.clone(), self.listfile.clone()) else {
            self.error = Some("Load a character catalog with local DBD definitions first".into());
            cx.notify();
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
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.stop_animation();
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
                    load_options(model, |table, fields| read_table(&context, table, fields))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(options) => {
                        view.character_options = options;
                        view.character_choices.clear();
                        view.character_page = 0;
                        if view.character_options.is_empty() {
                            view.error =
                                Some("No customization options available for this model".into());
                        }
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn cycle_character_choice(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(option) = self.character_options.get(index) else {
            return;
        };
        let previous = self.character_choices.get(&index).copied();
        let next = option
            .choices
            .iter()
            .enumerate()
            .skip(previous.map_or(0, |i| i + 1))
            .find(|(_, choice)| !choice.geosets.is_empty())
            .map(|(i, _)| i);
        if let Some(next) = next {
            self.character_choices.insert(index, next);
        } else {
            self.character_choices.remove(&index);
        }
        let Some(model) = self.inspected.as_mut().and_then(|a| a.model.as_mut()) else {
            return;
        };
        let targets = self
            .character_choices
            .iter()
            .flat_map(|(&i, &j)| self.character_options[i].choices[j].geosets.iter().copied());
        model.hidden = Arc::new(hidden_groups(
            model.mesh.primitives.iter().map(|p| &p.name),
            targets,
        ));
        let (yaw, zoom, pose) = (model.yaw, model.zoom, model.pose);
        self.render_model(yaw, zoom, pose, cx);
    }
    pub(super) fn character_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.character_options.len();
        let pages = count.div_ceil(5).max(1);
        let page = self.character_page.min(pages - 1);
        div().flex().flex_col().gap_1().p_1().bg(rgb(0x3c4147))
            .child(div().id("character-options").role(Role::Button).cursor_pointer().child(self.t("Load character geoset options"))
                .on_click(cx.listener(|v,_,_,cx|v.load_character_options(cx))))
            .when(count>0,|panel|panel
                .child(div().text_sm().child(self.t("Geometry only; choices reset manual group visibility. Materials, dependent choices and equipment are not applied.")))
                .child(div().flex().gap_2().child(self.fmt("Options {0}/{1}", &[&(page+1),&pages]))
                    .child(div().id("character-prev").role(Role::Button).cursor_pointer().child(self.t("Previous")).on_click(cx.listener(move|v,_,_,cx|{v.character_page=page.saturating_sub(1);cx.notify();})))
                    .child(div().id("character-next").role(Role::Button).cursor_pointer().child(self.t("Next")).on_click(cx.listener(move|v,_,_,cx|{v.character_page=(page+1).min(pages-1);cx.notify();}))))
                .children(self.character_options.iter().enumerate().skip(page*5).take(5).map(|(i,option)|{
                    let label=self.character_choices.get(&i).map_or(self.t("Unchanged"),|&j|option.choices[j].name.as_str());
                    let supported=option.choices.iter().filter(|c|!c.geosets.is_empty()).count();
                    div().id(("character-option",i)).role(Role::Button).cursor_pointer().text_sm()
                        .child(self.fmt("{0}: {1} ({2}/{3} geometry choices)", &[&option.name,&label,&supported,&option.choices.len()]))
                        .on_click(cx.listener(move|v,_,_,cx|v.cycle_character_choice(i,cx)))
                })))
    }
}
