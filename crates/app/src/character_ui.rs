use crate::{
    SourceView,
    assets::{Asset, GeneratedTextures},
    catalog_ui::{TableContext, read_table},
};
use gpui::{AppContext, Context, IntoElement, Role, div, prelude::*, rgb};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{Arc, atomic::AtomicBool},
};
use wow_export_core::{
    character_skin::SkinLayer,
    customization::{
        NpcBinding, NpcEquipmentPlan, active_direct_materials, active_skin_layers, hidden_groups,
        hidden_groups_on_base, load_options, npc_appearance, npc_equipment_models_from,
        npc_equipment_plan, npc_equipment_rules_from, npc_equipment_skin_layers,
    },
    model::{M2, Mesh, Rig, attachment_points},
};

fn build_appearance_preview(
    bytes: &[u8],
    rig: Rig,
    textures: &BTreeMap<u32, u32>,
    layers: &[SkinLayer],
    resource_ids: &[u32],
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<(crate::ModelPreview, Arc<GeneratedTextures>)> {
    let mut source = M2::parse(bytes)?;
    source.set_direct_textures(textures);
    let mut generated = std::collections::BTreeMap::new();
    let mut skin_ids = std::collections::BTreeMap::new();
    let mut skin_previews = std::collections::BTreeMap::new();
    let visible_layers: Vec<_> = layers
        .iter()
        .copied()
        .filter(|layer| source.has_texture_type(layer.texture_type))
        .collect();
    for (texture_type, image) in
        wow_export_core::character_skin::compose(&visible_layers, &mut read)?
    {
        // Generated textures live only in this preview.
        let key = (0..1024)
            .map(|offset| u32::MAX - texture_type - offset)
            .find(|id| {
                !resource_ids.contains(id)
                    && !source.texture_ids.contains(id)
                    && !generated.contains_key(id)
            })
            .ok_or_else(|| io::Error::other("no free local generated texture key"))?;
        let preview = if image.width().max(image.height()) > 256 {
            image::imageops::thumbnail(&image, 256, 256)
        } else {
            image.clone()
        };
        skin_previews.insert(key, preview);
        skin_ids.insert(texture_type, key);
        generated.insert(
            key,
            crate::assets::GeneratedTexture {
                texture_type,
                bytes: Arc::new(wow_export_core::character_skin::generated_blp(&image)?),
            },
        );
    }
    source.set_skin_textures(&skin_ids);
    source.rig = rig;
    let mesh = source.mesh(&read(source.skin_ids[0])?)?;
    let mut preview = crate::ModelPreview::with_textures(Arc::new(mesh), |id| {
        if let Some(texture) = generated.get(&id) {
            Ok((*texture.bytes).clone())
        } else {
            read(id)
        }
    });
    Arc::make_mut(&mut preview.textures).extend(skin_previews);
    Ok((preview, Arc::new(generated)))
}

/// Apply the creature's saved character appearance at inspection time.
pub(super) fn apply_npc_appearance(
    asset: &mut Asset,
    context: &TableContext<'_>,
    display: u32,
    model_id: u32,
    resource_ids: &[u32],
) -> io::Result<()> {
    let appearance = npc_appearance(display, model_id, |table, fields| {
        read_table(context, table, fields)
    })?;
    let Some(model) = asset.model.as_ref() else {
        return Ok(());
    };
    let default_hidden: BTreeSet<_> = model
        .mesh
        .primitives
        .iter()
        .enumerate()
        .filter_map(|(index, primitive)| {
            let id = primitive
                .name
                .strip_prefix("geoset_")?
                .split('_')
                .next()?
                .parse::<u32>()
                .ok()?;
            let default = id == 0 || id % 100 == 1 || id / 100 == 32;
            (!default || matches!(id / 100, 17 | 35)).then_some(index)
        })
        .collect();
    let hidden = Arc::new(hidden_groups_on_base(
        model.mesh.primitives.iter().map(|p| &p.name),
        appearance.geosets,
        &default_hidden,
    ));
    let (mesh, textures, generated) =
        if appearance.direct_textures.is_empty() && appearance.skin_layers.is_empty() {
            (
                model.mesh.clone(),
                model.textures.clone(),
                asset.generated_textures.clone(),
            )
        } else {
            let (preview, generated) = build_appearance_preview(
                &asset.bytes,
                model.mesh.rig.clone(),
                &appearance.direct_textures,
                &appearance.skin_layers,
                resource_ids,
                |id| context.build.read_file(id, context.locale, context.cancel),
            )?;
            (preview.mesh, preview.textures, generated)
        };
    let preview = crate::ModelPreview::at_pose(
        mesh,
        textures,
        hidden.clone(),
        model.yaw,
        model.zoom,
        model.pose,
        model.options,
    );
    asset.ribbon = crate::model_ui::texture_ribbon(&preview);
    asset.model = Some(preview);
    asset.npc_fixed_hidden = hidden;
    asset.npc_fixed_generated = generated.clone();
    asset.generated_textures = generated;
    asset.character_direct = appearance.direct_textures;
    asset.character_skin_layers = appearance.skin_layers;
    Ok(())
}
/// Load the original attachment lookup, preferring M2 and then its SKEL chain.
fn attached_equipment(
    context: &TableContext<'_>,
    plan: &NpcEquipmentPlan,
    bytes: &[u8],
    base: Arc<Mesh>,
    generated: &GeneratedTextures,
) -> io::Result<(Option<crate::ModelPreview>, usize)> {
    if !bytes.starts_with(b"MD21") {
        return Ok((None, 0));
    }
    let mut points = attachment_points(bytes)?;
    let model = M2::parse(bytes)?;
    let read = |id| {
        if let Some(texture) = generated.get(&id) {
            Ok((*texture.bytes).clone())
        } else {
            context.build.read_file(id, context.locale, context.cancel)
        }
    };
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
        npc_equipment_models_from(plan, |table, fields| read_table(context, table, fields))?;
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
    let preview = if added > 0 {
        let mut preview = crate::ModelPreview::with_textures(Arc::new(combined), read);
        for (&id, texture) in generated {
            if !preview.textures.contains_key(&id) {
                let image = wow_export_core::blp::Blp::parse(&texture.bytes)?.decode(0, 15)?;
                let image = if image.width().max(image.height()) > 256 {
                    image::imageops::thumbnail(&image, 256, 256)
                } else {
                    image
                };
                Arc::make_mut(&mut preview.textures).insert(id, image);
            }
        }
        Some(preview)
    } else {
        None
    };
    Ok((preview, skipped))
}
impl SourceView {
    pub(super) fn toggle_npc_equipment(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if self.npc_equipment_applied {
            self.restore_npc_equipment(cx);
        } else {
            self.apply_npc_slots(None, cx);
        }
    }

    pub(super) fn toggle_npc_slot(&mut self, slot: u32, cx: &mut Context<Self>) {
        if self.loading || !self.npc_slot_displays.contains_key(&slot) {
            return;
        }
        let mut enabled = self.npc_slot_enabled.clone();
        if !enabled.remove(&slot) {
            enabled.insert(slot);
        }
        if enabled.is_empty() {
            self.restore_npc_equipment(cx);
        } else {
            self.apply_npc_slots(Some(enabled), cx);
        }
    }

    fn restore_npc_equipment(&mut self, cx: &mut Context<Self>) {
        self.npc_equipment_applied = false;
        self.npc_slot_enabled.clear();
        self.error = None;
        if let Some(asset) = self.inspected.as_mut()
            && let Some(model) = asset.model.as_mut()
        {
            if let Some(mut base) = asset.npc_base.take() {
                if base.mesh.rig != model.mesh.rig {
                    Arc::make_mut(&mut base.mesh).rig = model.mesh.rig.clone();
                }
                model.mesh = base.mesh;
                model.textures = base.textures;
                self.retired_images.extend(
                    std::mem::replace(&mut asset.ribbon, crate::model_ui::texture_ribbon(model))
                        .into_iter()
                        .map(|(_, image)| image),
                );
                if let Some((_, texture)) = asset.ribbon_texture.take() {
                    self.retired_images.push(texture.image);
                }
            }
            asset.generated_textures = asset.npc_fixed_generated.clone();
            model.hidden = asset.npc_fixed_hidden.clone();
            let (yaw, zoom, pose) = (model.yaw, model.zoom, model.pose);
            self.render_model(yaw, zoom, pose, cx);
        }
    }

    fn apply_npc_slots(&mut self, desired: Option<BTreeSet<u32>>, cx: &mut Context<Self>) {
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let Some(display) = asset.npc_display else {
            return;
        };
        let (Some(build), Some(list)) = (self.active_build.clone(), self.listfile.clone()) else {
            self.error = Some("Load a creature catalog with local DBD definitions first".into());
            cx.notify();
            return;
        };
        let Some(model) = asset.model.as_ref() else {
            return;
        };
        let bytes = asset.bytes.clone();
        let mut base_mesh = asset
            .npc_base
            .as_ref()
            .map_or_else(|| model.mesh.clone(), |base| base.mesh.clone());
        if base_mesh.rig != model.mesh.rig {
            Arc::make_mut(&mut base_mesh).rig = model.mesh.rig.clone();
        }
        let creature = asset.npc_creature_id;
        let asset_id = asset.id;
        let fixed_generated = asset.npc_fixed_generated.clone();
        let base_direct = asset.character_direct.clone();
        let mut base_layers = asset.character_skin_layers.clone();
        let character_model = asset.character_model;
        let resource_ids = self.resource_ids.clone();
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
                    let plan = npc_equipment_plan(display, creature, &mut |table, fields| {
                        read_table(&context, table, fields)
                    })?;
                    let available = plan.slots.clone();
                    let mut enabled =
                        desired.unwrap_or_else(|| available.keys().copied().collect());
                    enabled.retain(|id| available.contains_key(id));
                    let plan = plan.enabled(&enabled);
                    let rules = npc_equipment_rules_from(&plan, |table, fields| {
                        read_table(&context, table, fields)
                    })?;
                    let mut generated = fixed_generated;
                    let mut appearance = None;
                    let equipment_layers = character_model
                        .map(|model| {
                            npc_equipment_skin_layers(&plan, model, |table, fields| {
                                read_table(&context, table, fields)
                            })
                        })
                        .transpose()
                        .unwrap_or_default()
                        .unwrap_or_default();
                    if !equipment_layers.is_empty() {
                        // Use the verified original base texture if there were
                        // no selected or baked skin layers for this type.
                        let raw = M2::parse(&bytes)?;
                        for layer in &equipment_layers {
                            if !base_layers
                                .iter()
                                .any(|base| base.texture_type == layer.texture_type)
                                && let Some(file_id) = raw.texture_for_type(layer.texture_type)
                            {
                                base_layers.push(SkinLayer {
                                    related_choice: 0,
                                    target: 0,
                                    texture_type: layer.texture_type,
                                    file_id,
                                    canvas: layer.canvas,
                                    rect: [0, 0, layer.canvas[0], layer.canvas[1]],
                                    blend: 0,
                                });
                            }
                        }
                        base_layers.extend(equipment_layers);
                        let (preview, textures) = build_appearance_preview(
                            &bytes,
                            base_mesh.rig.clone(),
                            &base_direct,
                            &base_layers,
                            &resource_ids,
                            |id| build.read_file(id, locale, &token),
                        )?;
                        base_mesh = preview.mesh.clone();
                        generated = textures;
                        appearance = Some(preview);
                    }
                    let attachments =
                        attached_equipment(&context, &plan, &bytes, base_mesh, &generated);
                    Ok::<_, io::Error>((
                        available,
                        enabled,
                        rules,
                        attachments,
                        appearance,
                        generated,
                    ))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok((available, enabled, rules, attachments, appearance, generated)) => {
                        let (attached, skipped) = match attachments {
                            Ok(result) => result,
                            Err(error) => {
                                view.error =
                                    Some(format!("NPC attachment metadata unavailable: {error}"));
                                (None, 0)
                            }
                        };
                        let attached = attached.or(appearance);
                        if !enabled.is_empty()
                            && rules.targets.is_empty()
                            && rules.hide_groups.is_empty()
                            && attached.is_none()
                            && view.error.is_none()
                        {
                            view.error = Some("No supported NPC equipment geometry found".into());
                        }
                        if let Some(asset) = view.inspected.as_mut().filter(|a| {
                            a.id == asset_id
                                && a.npc_display == Some(display)
                                && a.npc_creature_id == creature
                        }) && let Some(mut model) = asset.model.take()
                        {
                            let (yaw, zoom, pose, options) =
                                (model.yaw, model.zoom, model.pose, model.options);
                            let update_ribbon = attached.is_some() || asset.npc_base.is_some();
                            if let Some(combined) = attached {
                                view.retired_images.push(model.image.clone());
                                if asset.npc_base.is_none() {
                                    asset.npc_base = Some(model);
                                }
                                model = combined;
                            } else if let Some(mut base) = asset.npc_base.take() {
                                if base.mesh.rig != model.mesh.rig {
                                    Arc::make_mut(&mut base.mesh).rig = model.mesh.rig.clone();
                                }
                                model.mesh = base.mesh;
                                model.textures = base.textures;
                            }
                            if update_ribbon {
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
                            }
                            model.hidden = Arc::new(rules.hidden(
                                model.mesh.primitives.iter().map(|p| &p.name),
                                &asset.npc_fixed_hidden,
                            ));
                            model.options = options;
                            asset.model = Some(model);
                            asset.generated_textures = generated;
                            view.npc_equipment_applied = !enabled.is_empty();
                            view.npc_slot_displays = available;
                            view.npc_slot_enabled = enabled;
                            if skipped > 0 {
                                view.error =
                                    Some(format!("{skipped} NPC attachment models unavailable"));
                            }
                            view.render_model(yaw, zoom, pose, cx);
                        }
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn npc_equipment_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let slots = [
            (0, "Head"),
            (1, "Shoulders"),
            (10, "Cape"),
            (3, "Chest"),
            (2, "Shirt"),
            (9, "Tabard"),
            (7, "Wrist"),
            (8, "Hands"),
            (4, "Waist"),
            (5, "Legs"),
            (6, "Feet"),
            (100, "Main-hand"),
            (101, "Off-hand"),
        ];
        div().flex().flex_col().gap_1().p_1()
            .child(div().id("npc-equipment").role(Role::Button).cursor_pointer()
                .child(self.t(if self.npc_equipment_applied {"Reset NPC equipment"}else{"Apply NPC equipment"}))
                .on_click(cx.listener(|view,_,_,cx|view.toggle_npc_equipment(cx))))
            .children(slots.into_iter().filter_map(|(slot,name)|{
                let display=self.npc_slot_displays.get(&slot)?;
                let checked=self.npc_slot_enabled.contains(&slot);
                Some(div().id(("npc-slot",slot as usize)).role(Role::Button).cursor_pointer().text_sm()
                    .child(format!("{} {} ({display})",if checked {"☑"}else{"☐"},self.t(name)))
                    .on_click(cx.listener(move|view,_,_,cx|view.toggle_npc_slot(slot,cx))))
            }))
            .child(div().text_sm().child(self.t("Geosets, supported rigid attachments, collection models, helmet visibility and equipment skin layers.")))
    }
    pub(super) fn load_character_options(&mut self, cx: &mut Context<Self>) {
        if self.loading || !self.character_options.is_empty() {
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
        let previous_choices = self.character_choices.clone();
        let previous = self.character_choices.get(&index).copied();
        let next = option
            .choices
            .iter()
            .enumerate()
            .skip(previous.map_or(0, |i| i + 1))
            .find(|(_, choice)| choice.supported())
            .map(|(i, _)| i);
        if let Some(next) = next {
            self.character_choices.insert(index, next);
        } else {
            self.character_choices.remove(&index);
        }
        let active: Vec<_> = self
            .character_choices
            .iter()
            .map(|(&i, &j)| &self.character_options[i].choices[j])
            .collect();
        let targets: Vec<_> = active
            .iter()
            .flat_map(|choice| choice.geosets.iter().copied())
            .collect();
        let layers = active_skin_layers(active.iter().copied());
        let textures = active_direct_materials(active);
        let Some(asset) = self.inspected.as_mut() else {
            return;
        };
        let Some(model) = asset.model.as_mut() else {
            return;
        };
        let hidden = Arc::new(hidden_groups(
            model.mesh.primitives.iter().map(|p| &p.name),
            targets,
        ));
        let (yaw, zoom, pose, options) = (model.yaw, model.zoom, model.pose, model.options);
        if asset.character_direct == textures && asset.character_skin_layers == layers {
            model.hidden = hidden;
            self.render_model(yaw, zoom, pose, cx);
            return;
        }
        let Some(build) = self.active_build.clone() else {
            self.character_choices = previous_choices;
            return;
        };
        let id = asset.id;
        let bytes = asset.bytes.clone();
        let rig = model.mesh.rig.clone();
        let resource_ids = self.resource_ids.clone();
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
                    let read = |id| build.read_file(id, locale, &token);
                    let (mut preview, generated) = build_appearance_preview(
                        &bytes,
                        rig,
                        &textures,
                        &layers,
                        &resource_ids,
                        read,
                    )?;
                    preview.hidden = hidden;
                    preview.options = options;
                    Ok::<_, io::Error>((preview, textures, layers, generated))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok((preview, textures, layers, generated)) => {
                        if let Some(asset) = view.inspected.as_mut().filter(|asset| asset.id == id)
                        {
                            view.retired_images.extend(
                                std::mem::replace(
                                    &mut asset.ribbon,
                                    crate::model_ui::texture_ribbon(&preview),
                                )
                                .into_iter()
                                .map(|(_, image)| image),
                            );
                            if let Some((_, texture)) = asset.ribbon_texture.take() {
                                view.retired_images.push(texture.image);
                            }
                            if let Some(old) = asset.model.replace(preview) {
                                view.retired_images.push(old.image);
                            }
                            asset.character_direct = textures;
                            asset.character_skin_layers = layers;
                            asset.generated_textures = generated;
                            view.render_model(yaw, zoom, pose, cx);
                        }
                    }
                    Err(error) => {
                        view.character_choices = previous_choices;
                        view.error = Some(error.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn character_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.character_options.len();
        let pages = count.div_ceil(5).max(1);
        let page = self.character_page.min(pages - 1);
        div().flex().flex_col().gap_1().p_1().bg(rgb(0x3c4147))
            .child(div().id("character-options").role(Role::Button).cursor_pointer().child(self.t("Load character customization options"))
                .on_click(cx.listener(|v,_,_,cx|v.load_character_options(cx))))
            .when(count>0,|panel|panel
                .child(div().text_sm().child(self.t("Geosets, direct textures and supported skin layers follow selected choices. Character equipment is not applied.")))
                .child(div().flex().gap_2().child(self.fmt("Options {0}/{1}", &[&(page+1),&pages]))
                    .child(div().id("character-prev").role(Role::Button).cursor_pointer().child(self.t("Previous")).on_click(cx.listener(move|v,_,_,cx|{v.character_page=page.saturating_sub(1);cx.notify();})))
                    .child(div().id("character-next").role(Role::Button).cursor_pointer().child(self.t("Next")).on_click(cx.listener(move|v,_,_,cx|{v.character_page=(page+1).min(pages-1);cx.notify();}))))
                .children(self.character_options.iter().enumerate().skip(page*5).take(5).map(|(i,option)|{
                    let label=self.character_choices.get(&i).map_or(self.t("Unchanged"),|&j|option.choices[j].name.as_str());
                    let supported=option.choices.iter().filter(|c|c.supported()).count();
                    div().id(("character-option",i)).role(Role::Button).cursor_pointer().text_sm()
                        .child(self.fmt("{0}: {1} ({2}/{3} supported choices)", &[&option.name,&label,&supported,&option.choices.len()]))
                        .on_click(cx.listener(move|v,_,_,cx|v.cycle_character_choice(i,cx)))
                })))
    }
}
