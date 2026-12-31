use crate::{
    SourceView,
    assets::{Asset, GeneratedTextures},
    catalog_ui::{TableContext, read_table},
};
use gpui::{AppContext, Context, IntoElement, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{Arc, atomic::AtomicBool},
};
use wow_export_core::{
    character_skin::SkinLayer,
    customization::{
        CharacterItemSelection, NpcBinding, NpcEquipmentPlan, SkinnedModels,
        active_direct_materials, active_skin_layers, active_skinned_models,
        character_equipment_plan, character_items, hidden_groups_on_base, load_options,
        npc_appearance, npc_equipment_models_from, npc_equipment_plan, npc_equipment_rules_from,
        npc_equipment_skin_layers,
    },
    model::{M2, Mesh, Rig, attachment_points},
};

enum EquipmentRequest {
    Npc(Option<BTreeSet<u32>>),
    Player(BTreeMap<u32, CharacterItemSelection>),
}
fn build_appearance_preview(
    bytes: &[u8],
    rig: Rig,
    textures: &BTreeMap<u32, u32>,
    layers: &[SkinLayer],
    skinned: &SkinnedModels,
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
        .filter(|layer| !skinned.is_empty() || source.has_texture_type(layer.texture_type))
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
    let mut mesh = source.mesh(&read(source.skin_ids[0])?)?;
    // Collection meshes use the character composite and map their weighted
    // bones to the body rig; keep only geoset zero and the selected groups.
    if let Some(&body_skin) = skin_ids.get(&1) {
        skin_ids.entry(8).or_insert(body_skin);
    }
    for (&file, geosets) in skinned {
        let mut child = M2::parse(&read(file)?)?;
        if let Some(id) = child.skeleton_id {
            child.rig = crate::model_preview::load_skeleton(id, &mut read)?;
        }
        child.set_direct_textures(textures);
        child.set_skin_textures(&skin_ids);
        let mut collection = child.mesh(&read(child.skin_ids[0])?)?;
        collection
            .primitives
            .retain(|p| geoset_id(&p.name).is_some_and(|id| id == 0 || geosets.contains(&id)));
        if collection.primitives.is_empty() {
            return Err(io::Error::other(
                "customization collection has no matching geosets",
            ));
        }
        mesh.merge_collection(collection, &file.to_string())?;
    }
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

fn geoset_id(name: &str) -> Option<u32> {
    name.strip_prefix("geoset_")?
        .split('_')
        .next()?
        .parse()
        .ok()
}

fn character_hidden(
    model: &Mesh,
    targets: &[u32],
    active: bool,
    skinned: &SkinnedModels,
) -> BTreeSet<usize> {
    let default = if active {
        default_character_hidden(model)
    } else {
        BTreeSet::new()
    };
    let mut hidden = hidden_groups_on_base(
        model.primitives.iter().map(|p| &p.name),
        targets.iter().copied(),
        &default,
    );
    let groups: BTreeSet<_> = skinned.values().flatten().map(|id| id / 100).collect();
    hidden.extend(
        model
            .primitives
            .iter()
            .enumerate()
            .filter_map(|(index, p)| {
                let id = geoset_id(&p.name)?;
                (id % 100 != 0 && groups.contains(&(id / 100))).then_some(index)
            }),
    );
    hidden
}

fn default_character_hidden(model: &Mesh) -> BTreeSet<usize> {
    model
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
        .collect()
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
    let default_hidden = default_character_hidden(&model.mesh);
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
                &SkinnedModels::new(),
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
    asset.equipment_base_hidden = hidden;
    asset.equipment_base_generated = generated.clone();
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
        self.restore_equipment_base(true, cx);
    }

    fn restore_equipment_base(&mut self, render: bool, cx: &mut Context<Self>) {
        self.error = None;
        if let Some(asset) = self.inspected.as_mut()
            && let Some(model) = asset.model.as_mut()
        {
            if let Some(mut base) = asset.equipment_base.take() {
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
            asset.generated_textures = asset.equipment_base_generated.clone();
            model.hidden = asset.equipment_base_hidden.clone();
            let (yaw, zoom, pose) = (model.yaw, model.zoom, model.pose);
            if render {
                self.render_model(yaw, zoom, pose, cx);
            }
        }
    }

    fn apply_npc_slots(&mut self, desired: Option<BTreeSet<u32>>, cx: &mut Context<Self>) {
        self.apply_equipment(EquipmentRequest::Npc(desired), cx);
    }

    fn apply_player_equipment(
        &mut self,
        selected: BTreeMap<u32, CharacterItemSelection>,
        cx: &mut Context<Self>,
    ) {
        if selected.is_empty() {
            self.player_equipped.clear();
            self.restore_equipment_base(true, cx);
        } else {
            self.apply_equipment(EquipmentRequest::Player(selected), cx);
        }
    }

    fn apply_equipment(&mut self, request: EquipmentRequest, cx: &mut Context<Self>) {
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let display = asset.npc_display;
        let race_entry = asset.character_race_entry;
        let (Some(build), Some(list)) = (self.active_build.clone(), self.listfile.clone()) else {
            self.error = Some("Load a creature catalog with local DBD definitions first".into());
            cx.notify();
            return;
        };
        let Some(model) = asset.model.as_ref() else {
            return;
        };
        let bytes = asset
            .character_source
            .as_ref()
            .map_or_else(|| asset.bytes.clone(), |(_, bytes)| bytes.clone());
        let mut base_mesh = asset
            .equipment_base
            .as_ref()
            .map_or_else(|| model.mesh.clone(), |base| base.mesh.clone());
        if base_mesh.rig != model.mesh.rig {
            Arc::make_mut(&mut base_mesh).rig = model.mesh.rig.clone();
        }
        let creature = asset.npc_creature_id;
        let asset_id = asset.id;
        let fixed_generated = asset.equipment_base_generated.clone();
        let base_direct = asset.character_direct.clone();
        let base_skinned = asset.character_skinned.clone();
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
                    let (plan, available, enabled, player_selected) = match request {
                        EquipmentRequest::Npc(desired) => {
                            let display = display
                                .ok_or_else(|| io::Error::other("NPC display unavailable"))?;
                            let plan =
                                npc_equipment_plan(display, creature, &mut |table, fields| {
                                    read_table(&context, table, fields)
                                })?;
                            let available = plan.slots.clone();
                            let mut enabled =
                                desired.unwrap_or_else(|| available.keys().copied().collect());
                            enabled.retain(|id| available.contains_key(id));
                            (plan.enabled(&enabled), available, enabled, None)
                        }
                        EquipmentRequest::Player(mut selected) => {
                            let race_entry = race_entry.ok_or_else(|| {
                                io::Error::other("character race entry unavailable")
                            })?;
                            let plan = character_equipment_plan(
                                race_entry,
                                &selected,
                                |table, fields| read_table(&context, table, fields),
                            )?;
                            selected.retain(|slot, _| plan.slots.contains_key(slot));
                            let available = plan.slots.clone();
                            let enabled = available.keys().copied().collect();
                            (plan, available, enabled, Some(selected))
                        }
                    };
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
                            &base_skinned,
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
                        player_selected,
                    ))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok((
                        available,
                        enabled,
                        rules,
                        attachments,
                        appearance,
                        generated,
                        player_selected,
                    )) => {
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
                                && a.npc_display == display
                                && a.character_race_entry == race_entry
                                && a.npc_creature_id == creature
                        }) && let Some(mut model) = asset.model.take()
                        {
                            let (yaw, zoom, pose, options) =
                                (model.yaw, model.zoom, model.pose, model.options);
                            let update_ribbon =
                                attached.is_some() || asset.equipment_base.is_some();
                            if let Some(combined) = attached {
                                view.retired_images.push(model.image.clone());
                                if asset.equipment_base.is_none() {
                                    asset.equipment_base = Some(model);
                                }
                                model = combined;
                            } else if let Some(mut base) = asset.equipment_base.take() {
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
                                &asset.equipment_base_hidden,
                            ));
                            model.options = options;
                            asset.model = Some(model);
                            asset.generated_textures = generated;
                            if let Some(selected) = player_selected {
                                view.player_equipped = selected;
                                view.player_picker_slot = None;
                            } else {
                                view.npc_equipment_applied = !enabled.is_empty();
                                view.npc_slot_displays = available;
                                view.npc_slot_enabled = enabled;
                            }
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
                        let previous = std::mem::take(&mut view.character_choices);
                        view.character_choices = view
                            .character_options
                            .iter()
                            .enumerate()
                            .filter(|(_, option)| !option.choices.is_empty())
                            .map(|(i, _)| (i, 0))
                            .collect();
                        view.character_page = 0;
                        if view.character_options.is_empty() {
                            view.error =
                                Some("No customization options available for this model".into());
                        } else {
                            view.apply_character_selection(previous, cx);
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
        self.apply_character_selection(previous_choices, cx);
    }

    fn apply_character_selection(
        &mut self,
        previous_choices: BTreeMap<usize, usize>,
        cx: &mut Context<Self>,
    ) {
        let reapply = !self.player_equipped.is_empty();
        if reapply {
            self.restore_equipment_base(false, cx);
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
        let skinned = active_skinned_models(active.iter().copied());
        let conditional_file = active.iter().find_map(|choice| choice.conditional_file);
        let textures = active_direct_materials(active);
        let has_choices = !self.character_choices.is_empty();
        let Some(asset) = self.inspected.as_mut() else {
            return;
        };
        let Some(model) = asset.model.as_mut() else {
            return;
        };
        let target = conditional_file.unwrap_or(asset.id);
        let source_changed = asset
            .character_source
            .as_ref()
            .map_or(asset.id, |(id, _)| *id)
            != target;
        let (yaw, zoom, options) = (model.yaw, model.zoom, model.options);
        let pose = if source_changed { None } else { model.pose };
        if !source_changed
            && asset.character_direct == textures
            && asset.character_skin_layers == layers
            && asset.character_skinned == skinned
        {
            let hidden = Arc::new(character_hidden(
                &model.mesh,
                &targets,
                has_choices,
                &skinned,
            ));
            model.hidden = hidden.clone();
            asset.equipment_base_hidden = hidden;
            if reapply {
                self.apply_player_equipment(self.player_equipped.clone(), cx);
            } else {
                self.render_model(yaw, zoom, pose, cx);
            }
            return;
        }
        let Some(build) = self.active_build.clone() else {
            self.character_choices = previous_choices;
            return;
        };
        let id = asset.id;
        let original = asset.bytes.clone();
        let current = asset.character_source.clone();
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
                    let mut read = |id| build.read_file(id, locale, &token);
                    let bytes = if target == id {
                        original
                    } else if let Some((_, bytes)) = current.filter(|(file, _)| *file == target) {
                        bytes
                    } else {
                        Arc::new(read(target)?)
                    };
                    let rig = if source_changed {
                        let source = M2::parse(&bytes)?;
                        if let Some(id) = source.skeleton_id {
                            crate::model_preview::load_skeleton(id, &mut read)?
                        } else {
                            source.rig
                        }
                    } else {
                        rig
                    };
                    let (mut preview, generated) = build_appearance_preview(
                        &bytes,
                        rig,
                        &textures,
                        &layers,
                        &skinned,
                        &resource_ids,
                        read,
                    )?;
                    preview.hidden = Arc::new(character_hidden(
                        &preview.mesh,
                        &targets,
                        has_choices,
                        &skinned,
                    ));
                    preview.options = options;
                    preview.yaw = yaw;
                    preview.zoom = zoom;
                    preview.pose = pose;
                    let source = (target != id).then_some((target, bytes));
                    Ok::<_, io::Error>((preview, textures, layers, skinned, generated, source))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok((preview, textures, layers, skinned, generated, source)) => {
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
                            asset.equipment_base_hidden = preview.hidden.clone();
                            asset.equipment_base_generated = generated.clone();
                            if let Some(old) = asset.model.replace(preview) {
                                view.retired_images.push(old.image);
                            }
                            asset.character_direct = textures;
                            asset.character_skin_layers = layers;
                            asset.character_skinned = skinned;
                            asset.character_source = source;
                            asset.generated_textures = generated;
                            if reapply {
                                view.apply_player_equipment(view.player_equipped.clone(), cx);
                            } else {
                                view.render_model(yaw, zoom, pose, cx);
                            }
                        }
                    }
                    Err(error) => {
                        view.character_choices = previous_choices;
                        view.error = Some(error.to_string());
                        if reapply {
                            view.apply_player_equipment(view.player_equipped.clone(), cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn open_player_item_picker(&mut self, slot: u32, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.player_picker_slot = Some(slot);
        self.player_picker_page = 0;
        self.player_picker_query.clear();
        if self.player_items.is_some() {
            cx.notify();
            return;
        }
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
                    character_items(|table, fields| read_table(&context, table, fields))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(items) => view.player_items = Some(Arc::new(items)),
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn choose_player_item(&mut self, slot: u32, item_id: u32, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(item) = self.player_items.as_ref().and_then(|items| {
            items
                .iter()
                .find(|item| item.id == item_id && item.slots.contains(&slot))
        }) else {
            return;
        };
        let Some(&modifier) = item.modifiers.first() else {
            return;
        };
        let mut selected = self.player_equipped.clone();
        selected.insert(slot, CharacterItemSelection { item_id, modifier });
        self.apply_player_equipment(selected, cx);
    }

    pub(super) fn remove_player_item(&mut self, slot: u32, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let mut selected = self.player_equipped.clone();
        selected.remove(&slot);
        self.player_picker_slot = None;
        self.apply_player_equipment(selected, cx);
    }

    pub(super) fn cycle_player_skin(&mut self, slot: u32, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(old) = self.player_equipped.get(&slot).copied() else {
            return;
        };
        let Some(item) = self
            .player_items
            .as_ref()
            .and_then(|items| items.iter().find(|item| item.id == old.item_id))
        else {
            return;
        };
        if item.modifiers.len() < 2 {
            return;
        }
        let Some(index) = item.modifiers.iter().position(|&id| id == old.modifier) else {
            return;
        };
        let mut selected = self.player_equipped.clone();
        selected.insert(
            slot,
            CharacterItemSelection {
                item_id: old.item_id,
                modifier: item.modifiers[(index + 1) % item.modifiers.len()],
            },
        );
        self.apply_player_equipment(selected, cx);
    }

    fn player_item_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "escape" => {
                self.player_picker_slot = None;
                window.focus(&self.focus, cx);
            }
            "backspace" => {
                self.player_picker_query.pop();
            }
            "v" if event.keystroke.modifiers.control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let remaining =
                        128usize.saturating_sub(self.player_picker_query.chars().count());
                    self.player_picker_query
                        .extend(text.chars().filter(|c| !c.is_control()).take(remaining));
                }
            }
            _ if event.keystroke.modifiers.control => {}
            _ => {
                if let Some(text) = &event.keystroke.key_char {
                    let remaining =
                        128usize.saturating_sub(self.player_picker_query.chars().count());
                    self.player_picker_query
                        .extend(text.chars().filter(|c| !c.is_control()).take(remaining));
                }
            }
        }
        self.player_picker_page = 0;
        cx.notify();
    }

    pub(super) fn player_equipment_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let slots = [
            (0, "Head"),
            (102, "Neck"),
            (1, "Shoulder (L)"),
            (110, "Shoulder (R)"),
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
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .bg(rgb(0x3c4147))
            .child(div().text_sm().child(self.t("Character equipment")))
            .children(slots.iter().map(|&(slot, label)| {
                let selection = self.player_equipped.get(&slot);
                let item = selection.and_then(|selected| {
                    self.player_items
                        .as_ref()
                        .and_then(|items| items.iter().find(|item| item.id == selected.item_id))
                });
                let name =
                    item.map_or_else(|| self.t("Empty").to_owned(), |item| item.name.clone());
                let color = item.map_or(0x999999, |item| match item.quality {
                    0 => 0x9d9d9d,
                    2 => 0x1eff00,
                    3 => 0x0070dd,
                    4 => 0xa335ee,
                    5 => 0xff8000,
                    6 => 0xe6cc80,
                    7 => 0x00ccff,
                    _ => 0xd5d6d7,
                });
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id(("player-slot", slot as usize))
                            .role(Role::Button)
                            .cursor_pointer()
                            .flex_1()
                            .child(format!("{}: ", self.t(label)))
                            .child(div().text_color(rgb(color)).child(name))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.open_player_item_picker(slot, cx)
                            })),
                    )
                    .when(selection.is_some(), |row| {
                        row.child(
                            div()
                                .id(("player-remove", slot as usize))
                                .role(Role::Button)
                                .cursor_pointer()
                                .text_sm()
                                .child(self.t("Remove Item"))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.remove_player_item(slot, cx)
                                })),
                        )
                        .when(
                            item.is_some_and(|item| item.modifiers.len() > 1),
                            |row| {
                                row.child(
                                    div()
                                        .id(("player-skin", slot as usize))
                                        .role(Role::Button)
                                        .cursor_pointer()
                                        .text_sm()
                                        .child(self.t("Next Skin"))
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.cycle_player_skin(slot, cx)
                                        })),
                                )
                            },
                        )
                    })
            }))
            .when(!self.player_equipped.is_empty(), |p| {
                p.child(
                    div()
                        .id("player-clear-equipment")
                        .role(Role::Button)
                        .cursor_pointer()
                        .child(self.t("Clear equipment"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            if !view.loading {
                                view.player_picker_slot = None;
                                view.apply_player_equipment(BTreeMap::new(), cx);
                            }
                        })),
                )
            });
        if let Some(slot) = self.player_picker_slot {
            let matcher = crate::search_filter::Matcher::new(
                self.player_picker_query.trim(),
                self.prefs.regex_filters,
            );
            let items: Vec<_> = self.player_items.as_ref().map_or_else(Vec::new, |items| {
                items
                    .iter()
                    .filter(|item| {
                        item.slots.contains(&slot)
                            && (matcher.empty()
                                || matcher.matches(&item.name)
                                || matcher.matches_id(item.id))
                    })
                    .collect()
            });
            let pages = items.len().div_ceil(8).max(1);
            let page = self.player_picker_page.min(pages - 1);
            let label = slots
                .iter()
                .find(|(id, _)| *id == slot)
                .map_or("Equipment", |(_, name)| *name);
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_1()
                    .border_1()
                    .border_color(rgb(0x6c757d))
                    .bg(rgb(0x292e33))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(format!("{}: {}", self.t("Choose item"), self.t(label)))
                            .child(
                                div()
                                    .id("player-picker-close")
                                    .role(Role::Button)
                                    .cursor_pointer()
                                    .child(self.t("Close"))
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.player_picker_slot = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("player-item-search")
                            .track_focus(&self.player_picker_focus)
                            .role(Role::TextInput)
                            .cursor_text()
                            .px_1()
                            .bg(rgb(0x3c4147))
                            .child(if self.player_picker_query.is_empty() {
                                self.t("Search equipment").to_owned()
                            } else {
                                self.player_picker_query.clone()
                            })
                            .on_click(cx.listener(|view, _, window, cx| {
                                window.focus(&view.player_picker_focus, cx)
                            }))
                            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                                view.player_item_key(event, window, cx)
                            })),
                    )
                    .children(items.iter().skip(page * 8).take(8).map(|item| {
                        let id = item.id;
                        div()
                            .id(("player-pick-item", id as usize))
                            .role(Role::Button)
                            .cursor_pointer()
                            .text_sm()
                            .child(format!("{} ({id})", item.name))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.choose_player_item(slot, id, cx)
                            }))
                    }))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(self.fmt("Items {0}/{1}", &[&(page + 1), &pages]))
                            .child(
                                div()
                                    .id("player-item-prev")
                                    .role(Role::Button)
                                    .cursor_pointer()
                                    .child(self.t("Previous"))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.player_picker_page = page.saturating_sub(1);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("player-item-next")
                                    .role(Role::Button)
                                    .cursor_pointer()
                                    .child(self.t("Next"))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.player_picker_page = (page + 1).min(pages - 1);
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }
        panel
    }
    pub(super) fn character_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.character_options.len();
        let pages = count.div_ceil(5).max(1);
        let page = self.character_page.min(pages - 1);
        div().flex().flex_col().gap_1().p_1().bg(rgb(0x3c4147))
            .child(div().id("character-options").role(Role::Button).cursor_pointer().child(self.t("Load character customization options"))
                .on_click(cx.listener(|v,_,_,cx|v.load_character_options(cx))))
            .when_some(self.inspected.as_ref().and_then(|asset|asset.character_source.as_ref()), |panel,(id,_)|panel.child(div().text_sm().child(self.fmt("Conditional model: {0}",&[id]))))
            .when(count>0,|panel|panel
                .child(div().text_sm().child(self.t("Selected choices update model groups, textures and supported body models while keeping equipment.")))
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
