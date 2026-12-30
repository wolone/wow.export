use crate::{catalog::Table, character_skin::SkinLayer};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Clone, Debug)]
pub struct Choice {
    pub id: u32,
    pub name: String,
    pub geosets: Vec<u32>,
    pub materials: Vec<DirectMaterial>,
    pub skin_layers: Vec<SkinLayer>,
    pub material_gate: bool,
    pub skinned_models: SkinnedModels,
    pub conditional_file: Option<u32>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectMaterial {
    pub related_choice: u32,
    pub texture_type: u32,
    pub file_id: u32,
}
impl Choice {
    pub fn supported(&self) -> bool {
        !self.geosets.is_empty()
            || !self.materials.is_empty()
            || !self.skin_layers.is_empty()
            || self.material_gate
            || !self.skinned_models.is_empty()
            || self.conditional_file.is_some()
    }
}

/// Resolve direct-bind non-skin textures only when both a choice and its
/// required related choice are active.
pub fn active_direct_materials<'a>(
    choices: impl IntoIterator<Item = &'a Choice>,
) -> BTreeMap<u32, u32> {
    let choices: Vec<_> = choices.into_iter().collect();
    let active: BTreeSet<_> = choices.iter().map(|choice| choice.id).collect();
    choices
        .into_iter()
        .flat_map(|choice| &choice.materials)
        .filter(|material| {
            material.related_choice == 0 || active.contains(&material.related_choice)
        })
        .map(|material| (material.texture_type, material.file_id))
        .collect()
}
pub fn active_skin_layers<'a>(choices: impl IntoIterator<Item = &'a Choice>) -> Vec<SkinLayer> {
    let choices: Vec<_> = choices.into_iter().collect();
    let active: BTreeSet<_> = choices.iter().map(|choice| choice.id).collect();
    choices
        .into_iter()
        .flat_map(|choice| &choice.skin_layers)
        .filter(|layer| layer.related_choice == 0 || active.contains(&layer.related_choice))
        .copied()
        .collect()
}
/// External collection file -> selected geosets. Multiple active choices can
/// contribute distinct groups from the same model.
pub type SkinnedModels = BTreeMap<u32, BTreeSet<u32>>;

pub fn active_skinned_models<'a>(choices: impl IntoIterator<Item = &'a Choice>) -> SkinnedModels {
    let mut result = SkinnedModels::new();
    for choice in choices {
        for (&file, geosets) in &choice.skinned_models {
            result.entry(file).or_default().extend(geosets);
        }
    }
    result
}

#[derive(Clone, Debug)]
pub struct OptionGroup {
    pub id: u32,
    pub name: String,
    pub choices: Vec<Choice>,
}
fn number(row: &[String], index: usize) -> u32 {
    row.get(index).and_then(|v| v.parse().ok()).unwrap_or(0)
}
fn name(row: &[String], index: usize, prefix: &str, id: u32) -> String {
    row.get(index)
        .filter(|v| !v.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("{prefix} {id}"))
}
type ChoiceMaterials = (
    BTreeMap<u32, Vec<DirectMaterial>>,
    BTreeMap<u32, Vec<SkinLayer>>,
);

/// Resolve both direct textures and body-skin layers through the original
/// layout, texture target and material resource tables.
fn appearance_materials(
    model: u32,
    elements: &Table,
    load: &mut impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<ChoiceMaterials> {
    if !elements.values().any(|row| number(row, 3) != 0) {
        return Ok(Default::default());
    }
    let models = load("ChrModel", &["CharComponentTextureLayoutID"])?;
    let Some(layout) = models
        .get(&model)
        .map(|row| number(row, 0))
        .filter(|&id| id != 0)
    else {
        return Ok(Default::default());
    };
    let materials = load(
        "ChrCustomizationMaterial",
        &["ChrModelTextureTargetID", "MaterialResourcesID"],
    )?;
    let layer_fields = [
        "CharComponentTextureLayoutsID",
        "ChrModelTextureTargetID",
        "TextureType",
        "BlendMode",
        "TextureSectionTypeBitMask",
    ];
    let layers = load("ChrModelTextureLayer", &layer_fields)
        .or_else(|_| load("ChrModelTextureLayer", &layer_fields[..3]))?;
    let textures = load("TextureFileData", &["MaterialResourcesID", "UsageType"])?;
    let layer_by_target: BTreeMap<_, _> = layers
        .values()
        .filter(|row| number(row, 0) == layout)
        .filter_map(|row| Some((row.get(1)?.split(',').next()?.parse::<u32>().ok()?, row)))
        .collect();
    let mut texture_by_material = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    for (id, row) in textures {
        if id != 0 && number(&row, 0) != 0 && number(&row, 1) == 0 {
            let resource = number(&row, 0);
            if let Some(old) = texture_by_material.insert(resource, id)
                && old != id
            {
                ambiguous.insert(resource);
            }
        }
    }
    let has_skin = layer_by_target
        .values()
        .any(|row| row.len() >= 5 && matches!(number(row, 2), 1 | 8));
    let canvases = if has_skin {
        load(
            "ChrModelMaterial",
            &[
                "CharComponentTextureLayoutsID",
                "TextureType",
                "Width",
                "Height",
            ],
        )
        .unwrap_or_default()
    } else {
        Table::new()
    };
    let sections = if has_skin {
        load(
            "CharComponentTextureSections",
            &[
                "CharComponentTextureLayoutID",
                "SectionType",
                "X",
                "Y",
                "Width",
                "Height",
            ],
        )
        .unwrap_or_default()
    } else {
        Table::new()
    };
    let mut direct = BTreeMap::<u32, Vec<DirectMaterial>>::new();
    let mut skin = BTreeMap::<u32, Vec<SkinLayer>>::new();
    for row in elements.values() {
        let Some(material) = materials.get(&number(row, 3)) else {
            continue;
        };
        let target = number(material, 0);
        let Some(layer) = layer_by_target.get(&target) else {
            continue;
        };
        let texture_type = number(layer, 2);
        let resource = number(material, 1);
        let Some(&file_id) = texture_by_material
            .get(&resource)
            .filter(|_| !ambiguous.contains(&resource))
        else {
            continue;
        };
        let choice = number(row, 0);
        let related_choice = number(row, 2);
        if !matches!(texture_type, 0 | 1 | 8) {
            direct.entry(choice).or_default().push(DirectMaterial {
                related_choice,
                texture_type,
                file_id,
            });
        } else if matches!(texture_type, 1 | 8) && layer.len() >= 5 {
            let Some(material) = canvases
                .values()
                .find(|row| number(row, 0) == layout && number(row, 1) == texture_type)
            else {
                continue;
            };
            let canvas = [number(material, 2), number(material, 3)];
            let Some(mask) = layer.get(4).and_then(|value| {
                value
                    .parse::<u32>()
                    .ok()
                    .or_else(|| value.parse::<i32>().ok().map(|n| n as u32))
            }) else {
                continue;
            };
            let rect = if mask == u32::MAX {
                [0, 0, canvas[0], canvas[1]]
            } else {
                let Some(section) = sections.values().find(|row| {
                    let section = number(row, 1);
                    number(row, 0) == layout && section < 32 && mask & (1 << section) != 0
                }) else {
                    continue;
                };
                [
                    number(section, 2),
                    number(section, 3),
                    number(section, 4),
                    number(section, 5),
                ]
            };
            skin.entry(choice).or_default().push(SkinLayer {
                related_choice,
                target,
                texture_type,
                file_id,
                canvas,
                rect,
                blend: number(layer, 3),
            });
        }
    }
    Ok((direct, skin))
}
pub fn load_options(
    model: u32,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<OptionGroup>> {
    let options = load(
        "ChrCustomizationOption",
        &["ChrModelID", "Name_lang", "OrderIndex"],
    )?;
    let choices = load(
        "ChrCustomizationChoice",
        &["ChrCustomizationOptionID", "Name_lang", "OrderIndex"],
    )?;
    let geosets = load("ChrCustomizationGeoset", &["GeosetType", "GeosetID"])?;
    let elements = load(
        "ChrCustomizationElement",
        &[
            "ChrCustomizationChoiceID",
            "ChrCustomizationGeosetID",
            "RelatedChrCustomizationChoiceID",
            "ChrCustomizationMaterialID",
            "ChrCustomizationSkinnedModelID",
            "ChrCustomizationCondModelID",
        ],
    )
    .or_else(|_| {
        load(
            "ChrCustomizationElement",
            &[
                "ChrCustomizationChoiceID",
                "ChrCustomizationGeosetID",
                "RelatedChrCustomizationChoiceID",
                "ChrCustomizationMaterialID",
                "ChrCustomizationSkinnedModelID",
            ],
        )
    })
    .or_else(|_| {
        load(
            "ChrCustomizationElement",
            &[
                "ChrCustomizationChoiceID",
                "ChrCustomizationGeosetID",
                "RelatedChrCustomizationChoiceID",
                "ChrCustomizationMaterialID",
            ],
        )
    })
    .or_else(|_| {
        load(
            "ChrCustomizationElement",
            &[
                "ChrCustomizationChoiceID",
                "ChrCustomizationGeosetID",
                "RelatedChrCustomizationChoiceID",
            ],
        )
    })?;
    let (mut materials, mut skin_layers) =
        appearance_materials(model, &elements, &mut load).unwrap_or_default();
    let mut skinned = BTreeMap::<u32, SkinnedModels>::new();
    if elements.values().any(|row| number(row, 4) != 0)
        && let Ok(models) = load(
            "ChrCustomizationSkinnedModel",
            &["CollectionsFileDataID", "GeosetType", "GeosetID"],
        )
    {
        for row in elements.values() {
            if let Some(child) = models.get(&number(row, 4)) {
                let (file, group, value) = (number(child, 0), number(child, 1), number(child, 2));
                if file != 0 && group < 655 && (1..100).contains(&value) {
                    skinned
                        .entry(number(row, 0))
                        .or_default()
                        .entry(file)
                        .or_default()
                        .insert(group * 100 + value);
                }
            }
        }
    }
    let mut conditional_files = BTreeMap::new();
    if elements.values().any(|row| number(row, 5) != 0)
        && let Ok(conditions) = load("ChrCustomizationCondModel", &["CreatureModelDataID"])
        && let Ok(models) = load("CreatureModelData", &["FileDataID"])
    {
        for row in elements.values() {
            if let Some(file) = conditions
                .get(&number(row, 5))
                .and_then(|condition| models.get(&number(condition, 0)))
                .map(|model| number(model, 0))
                .filter(|&file| file != 0)
            {
                conditional_files.insert(number(row, 0), file);
            }
        }
    }
    let gate_ids: BTreeSet<_> = materials
        .values()
        .flatten()
        .map(|material| material.related_choice)
        .chain(
            skin_layers
                .values()
                .flatten()
                .map(|layer| layer.related_choice),
        )
        .filter(|&id| id != 0)
        .collect();
    let mut targets: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for row in elements.values() {
        if number(row, 2) != 0 {
            continue;
        } // Dependent choices need full appearance rules.
        if let Some(g) = geosets.get(&number(row, 1)) {
            let (group, value) = (number(g, 0), number(g, 1));
            if group < 655 && (1..100).contains(&value) {
                targets
                    .entry(number(row, 0))
                    .or_default()
                    .insert(group * 100 + value);
            }
        }
    }
    let mut by_option: BTreeMap<u32, Vec<(u32, u32, Choice)>> = BTreeMap::new();
    for (id, row) in choices {
        by_option.entry(number(&row, 0)).or_default().push((
            number(&row, 2),
            id,
            Choice {
                id,
                materials: materials.remove(&id).unwrap_or_default(),
                skin_layers: skin_layers.remove(&id).unwrap_or_default(),
                material_gate: gate_ids.contains(&id),
                skinned_models: skinned.remove(&id).unwrap_or_default(),
                conditional_file: conditional_files.remove(&id),
                name: name(&row, 1, "Choice", id),
                geosets: targets
                    .remove(&id)
                    .unwrap_or_default()
                    .into_iter()
                    .collect(),
            },
        ));
    }
    let mut result = Vec::new();
    for (id, row) in options {
        if number(&row, 0) != model {
            continue;
        }
        let mut choices = by_option.remove(&id).unwrap_or_default();
        choices.sort_by_key(|(order, id, _)| (*order, *id));
        result.push((
            number(&row, 2),
            id,
            OptionGroup {
                id,
                name: name(&row, 1, "Option", id),
                choices: choices.into_iter().map(|(_, _, c)| c).collect(),
            },
        ));
    }
    result.sort_by_key(|(order, id, _)| (*order, *id));
    Ok(result.into_iter().map(|(_, _, o)| o).collect())
}

#[derive(Clone, Debug, Default)]
pub struct NpcAppearance {
    pub geosets: Vec<u32>,
    pub direct_textures: BTreeMap<u32, u32>,
    pub skin_layers: Vec<SkinLayer>,
}

/// Resolve the saved NPC customization choices and prefer the actual HD baked
/// material when available. Baked skin replaces layers of the same texture type.
pub fn npc_appearance(
    display: u32,
    model: u32,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<NpcAppearance> {
    let displays = load("CreatureDisplayInfo", &["ExtendedDisplayInfoID"])?;
    let Some(extra) = displays
        .get(&display)
        .map(|row| number(row, 0))
        .filter(|&id| id != 0)
    else {
        return Ok(Default::default());
    };
    let mut result = NpcAppearance::default();
    let choices = load(
        "CreatureDisplayInfoOption",
        &[
            "CreatureDisplayInfoExtraID",
            "ChrCustomizationOptionID",
            "ChrCustomizationChoiceID",
        ],
    )
    .unwrap_or_default();
    let saved: BTreeMap<_, _> = choices
        .values()
        .filter(|row| number(row, 0) == extra)
        .map(|row| (number(row, 1), number(row, 2)))
        .collect();
    if !saved.is_empty()
        && let Ok(options) = load_options(model, &mut load)
    {
        let active: Vec<_> = options
            .iter()
            .filter_map(|option| {
                saved
                    .get(&option.id)
                    .and_then(|&id| option.choices.iter().find(|choice| choice.id == id))
            })
            .collect();
        result.geosets = active
            .iter()
            .flat_map(|choice| choice.geosets.iter().copied())
            .collect();
        result.direct_textures = active_direct_materials(active.iter().copied());
        result.skin_layers = active_skin_layers(active);
    }
    if let Ok(extras) = load(
        "CreatureDisplayInfoExtra",
        &["BakeMaterialResourcesID", "HDBakeMaterialResourcesID"],
    ) && let Some(extra) = extras.get(&extra)
        && let Ok(textures) = load("TextureFileData", &["MaterialResourcesID", "UsageType"])
        && let Some(file_id) = [number(extra, 1), number(extra, 0)]
            .into_iter()
            .filter(|&resource| resource != 0)
            .find_map(|resource| {
                let mut ids = textures
                    .iter()
                    .filter(|(_, row)| number(row, 0) == resource && number(row, 1) == 0)
                    .map(|(&id, _)| id);
                ids.next().filter(|&id| id != 0 && ids.next().is_none())
            })
        && let Ok(models) = load("ChrModel", &["CharComponentTextureLayoutID"])
        && let Some(layout) = models
            .get(&model)
            .map(|row| number(row, 0))
            .filter(|&id| id != 0)
        && let Ok(materials) = load(
            "ChrModelMaterial",
            &[
                "CharComponentTextureLayoutsID",
                "TextureType",
                "Width",
                "Height",
            ],
        )
        && let Some(canvas) = materials
            .values()
            .filter(|row| number(row, 0) == layout && matches!(number(row, 1), 1 | 8))
            .min_by_key(|row| number(row, 1))
    {
        let texture_type = number(canvas, 1);
        let [width, height] = [number(canvas, 2), number(canvas, 3)];
        if width != 0 && height != 0 {
            result
                .skin_layers
                .retain(|layer| layer.texture_type != texture_type);
            result.skin_layers.push(SkinLayer {
                related_choice: 0,
                target: 0,
                texture_type,
                file_id,
                canvas: [width, height],
                rect: [0, 0, width, height],
                blend: 0,
            });
        }
    }
    Ok(result)
}
fn npc_equipment_slots(
    display: u32,
    load: &mut impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<(u32, BTreeMap<u32, u32>)> {
    let displays = load("CreatureDisplayInfo", &["ExtendedDisplayInfoID"])?;
    let Some(extra) = displays
        .get(&display)
        .map(|row| number(row, 0))
        .filter(|&id| id != 0)
    else {
        return Ok((0, BTreeMap::new()));
    };
    let armor = load(
        "NPCModelItemSlotDisplayInfo",
        &["NpcModelID", "ItemSlot", "ItemDisplayInfoID"],
    )?;
    Ok((
        extra,
        armor
            .values()
            .filter(|row| number(row, 0) == extra && number(row, 2) != 0)
            .filter_map(|row| Some((row.get(1)?.parse::<u32>().ok()?, number(row, 2))))
            .collect(),
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NpcBinding {
    Attachment(u32),
    Collection(Vec<u32>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NpcEquipmentModel {
    pub binding: NpcBinding,
    pub model: u32,
    pub texture: Option<u32>,
}

/// The concrete creature (not just its shared display) supplies its game item
/// IDs in main/off-hand order. Resolve the default or lowest appearance
/// modifier as the original item's display cache does.
fn held_item_displays(
    creature: u32,
    load: &mut impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<(u32, u32, bool)>> {
    let creatures = load("Creature", &["AlwaysItem"])?;
    let Some(items) = creatures.get(&creature).and_then(|row| row.first()) else {
        return Ok(Vec::new());
    };
    let items: Vec<_> = items
        .split(',')
        .take(2)
        .enumerate()
        .filter_map(|(slot, id)| Some((slot as u32, id.parse::<u32>().ok()?)))
        .filter(|(_, id)| *id != 0)
        .collect();
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let modified = load(
        "ItemModifiedAppearance",
        &["ItemID", "ItemAppearanceID", "ItemAppearanceModifierID"],
    )?;
    let appearances = load("ItemAppearance", &["ItemDisplayInfoID"])?;
    let classes = load("Item", &["ClassID", "SubclassID"]).unwrap_or_default();
    let mut result = Vec::new();
    for (slot, item) in items {
        let Some(display) = item_display(item, None, &modified, &appearances) else {
            continue;
        };
        let bow = classes
            .get(&item)
            .is_some_and(|row| number(row, 0) == 2 && number(row, 1) == 2);
        result.push((slot, display, bow));
    }
    Ok(result)
}
#[derive(Clone, Debug, Default)]
pub struct NpcEquipmentPlan {
    extra: u32,
    identity: Option<[u32; 3]>,
    player: bool,
    pub slots: BTreeMap<u32, u32>,
    held_points: BTreeMap<u32, Vec<u32>>,
}
impl NpcEquipmentPlan {
    pub fn enabled(mut self, slots: &BTreeSet<u32>) -> Self {
        self.slots.retain(|slot, _| slots.contains(slot));
        self.held_points.retain(|slot, _| slots.contains(slot));
        self
    }
}

pub fn npc_equipment_plan(
    display: u32,
    creature: Option<u32>,
    load: &mut impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<NpcEquipmentPlan> {
    let (extra, mut slots) = npc_equipment_slots(display, load)?;
    let mut held_points = BTreeMap::new();
    if let Some(creature) = creature {
        for (slot, display, bow) in held_item_displays(creature, load).unwrap_or_default() {
            let key = 100 + slot;
            slots.insert(key, display);
            held_points.insert(
                key,
                if slot == 0 {
                    vec![if bow { 2 } else { 1 }]
                } else {
                    vec![2, 0]
                },
            );
        }
    }
    Ok(NpcEquipmentPlan {
        extra,
        slots,
        held_points,
        ..Default::default()
    })
}

#[derive(Clone, Debug)]
pub struct CharacterItem {
    pub id: u32,
    pub name: String,
    pub quality: u32,
    pub slots: &'static [u32],
    pub modifiers: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharacterItemSelection {
    pub item_id: u32,
    pub modifier: u32,
}

/// Original inventory types expressed in the shared character equipment slots.
pub fn character_item_slots(inventory: u32) -> &'static [u32] {
    match inventory {
        1 => &[0],
        2 => &[102],
        3 => &[1, 110],
        4 => &[2],
        5 | 20 => &[3],
        6 => &[4],
        7 => &[5],
        8 => &[6],
        9 => &[7],
        10 => &[8],
        13 | 15 | 17 | 21 | 26 => &[100],
        14 | 22 | 23 => &[101],
        16 => &[10],
        19 => &[9],
        _ => &[],
    }
}

fn item_display(
    item: u32,
    modifier: Option<u32>,
    modified: &Table,
    appearances: &Table,
) -> Option<u32> {
    modified
        .values()
        .filter(|row| number(row, 0) == item && modifier.is_none_or(|id| number(row, 2) == id))
        .filter_map(|row| {
            let modifier = number(row, 2);
            appearances
                .get(&number(row, 1))
                .map(|row| (modifier, number(row, 0)))
        })
        .filter(|(_, display)| *display != 0)
        .min()
        .map(|(_, display)| display)
}

pub fn character_items(
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<CharacterItem>> {
    let items = load(
        "ItemSparse",
        &["Display_lang", "InventoryType", "OverallQualityID"],
    )
    .or_else(|_| load("ItemSparse", &["Display_lang", "InventoryType"]))?;
    let modified = load(
        "ItemModifiedAppearance",
        &["ItemID", "ItemAppearanceID", "ItemAppearanceModifierID"],
    )?;
    let appearances = load("ItemAppearance", &["ItemDisplayInfoID"])?;
    let mut modifiers = BTreeMap::<u32, BTreeSet<u32>>::new();
    for row in modified.values() {
        if appearances
            .get(&number(row, 1))
            .is_some_and(|row| number(row, 0) != 0)
        {
            modifiers
                .entry(number(row, 0))
                .or_default()
                .insert(number(row, 2));
        }
    }
    let mut result = Vec::new();
    for (id, row) in items {
        let slots = character_item_slots(number(&row, 1));
        let Some(modifiers) = modifiers.remove(&id) else {
            continue;
        };
        if !slots.is_empty() {
            result.push(CharacterItem {
                id,
                name: name(&row, 0, "Item", id),
                quality: number(&row, 2),
                slots,
                modifiers: modifiers.into_iter().collect(),
            });
        }
    }
    result.sort_by_cached_key(|item| (item.name.to_lowercase(), item.id));
    Ok(result)
}

fn plan_identity(
    plan: &NpcEquipmentPlan,
    load: &mut impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> Option<[u32; 3]> {
    if let Some(identity) = plan.identity {
        return Some(identity);
    }
    if plan.extra == 0 {
        return None;
    }
    let extras = load(
        "CreatureDisplayInfoExtra",
        &["DisplayRaceID", "DisplaySexID", "DisplayClassID"],
    )
    .or_else(|_| {
        load(
            "CreatureDisplayInfoExtra",
            &["DisplayRaceID", "DisplaySexID"],
        )
    })
    .ok()?;
    let row = extras.get(&plan.extra)?;
    Some([
        row.first()?.parse().ok()?,
        row.get(1)?.parse().ok()?,
        number(row, 2),
    ])
}

pub fn character_equipment_plan(
    race_entry: u32,
    selected: &BTreeMap<u32, CharacterItemSelection>,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<NpcEquipmentPlan> {
    let races = load("ChrRaceXChrModel", &["ChrRacesID", "Sex", "ChrModelID"])?;
    let row = races
        .get(&race_entry)
        .ok_or_else(|| io::Error::other("character race/sex entry unavailable"))?;
    let identity = [number(row, 0), number(row, 1), 0];
    let mut plan = NpcEquipmentPlan {
        identity: Some(identity),
        player: true,
        ..Default::default()
    };
    if selected.is_empty() {
        return Ok(plan);
    }
    let items = load("ItemSparse", &["InventoryType"])?;
    let modified = load(
        "ItemModifiedAppearance",
        &["ItemID", "ItemAppearanceID", "ItemAppearanceModifierID"],
    )?;
    let appearances = load("ItemAppearance", &["ItemDisplayInfoID"])?;
    let classes = load("Item", &["ClassID", "SubclassID"]).unwrap_or_default();
    for (&slot, selection) in selected {
        if !items
            .get(&selection.item_id)
            .is_some_and(|row| character_item_slots(number(row, 0)).contains(&slot))
        {
            continue;
        }
        let Some(display) = item_display(
            selection.item_id,
            Some(selection.modifier),
            &modified,
            &appearances,
        ) else {
            continue;
        };
        plan.slots.insert(slot, display);
        match slot {
            100 => {
                let bow = classes
                    .get(&selection.item_id)
                    .is_some_and(|row| number(row, 0) == 2 && number(row, 1) == 2);
                plan.held_points.insert(100, vec![if bow { 2 } else { 1 }]);
            }
            101 => {
                plan.held_points.insert(101, vec![2, 0]);
            }
            110 => {
                plan.held_points.insert(110, vec![5]);
            }
            102 => {
                plan.held_points.insert(102, Vec::new());
            }
            _ => {}
        }
    }
    Ok(plan)
}
fn texture_for_identity(
    ids: &[u32],
    components: &Table,
    race: u32,
    sex: u32,
    class: u32,
) -> Option<u32> {
    if ids.len() == 1 {
        return ids.first().copied();
    }
    let tagged = ids
        .iter()
        .filter_map(|&id| {
            let row = components.get(&id)?;
            let gender = row.get(1)?.parse::<u32>().ok()?;
            let candidate_class = row.get(2)?.parse::<u32>().ok()?;
            if !matches!(gender, 3) && gender != sex
                || candidate_class != 0 && candidate_class != class
            {
                return None;
            }
            Some((
                u8::from(gender != sex),
                u8::from(class == 0 || candidate_class != class),
                u8::from(number(row, 0) != race),
                id,
            ))
        })
        .min();
    tagged
        .map(|(_, _, _, id)| id)
        .or_else(|| ids.iter().copied().find(|id| !components.contains_key(id)))
}

/// Resolve selected armor body-part textures and use the original character
/// section and slot layer ordering. Copy/blit is alpha-composited for equipment
/// so transparent sleeves and other sections do not erase the underlying skin.
pub fn npc_equipment_skin_layers(
    plan: &NpcEquipmentPlan,
    model: u32,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<SkinLayer>> {
    if plan.slots.is_empty() {
        return Ok(Vec::new());
    }
    let components = load(
        "ItemDisplayInfoMaterialRes",
        &[
            "ItemDisplayInfoID",
            "ComponentSection",
            "MaterialResourcesID",
        ],
    )?;
    if !components.values().any(|row| {
        plan.slots
            .values()
            .any(|&display| display == number(row, 0))
    }) {
        return Ok(Vec::new());
    }
    let Some([race, sex, class]) = plan_identity(plan, &mut load) else {
        return Ok(Vec::new());
    };
    let models = load("ChrModel", &["CharComponentTextureLayoutID"])?;
    let Some(layout) = models
        .get(&model)
        .map(|row| number(row, 0))
        .filter(|&id| id != 0)
    else {
        return Ok(Vec::new());
    };
    let layers = load(
        "ChrModelTextureLayer",
        &[
            "CharComponentTextureLayoutsID",
            "TextureType",
            "BlendMode",
            "TextureSectionTypeBitMask",
        ],
    )?;
    let canvases = load(
        "ChrModelMaterial",
        &[
            "CharComponentTextureLayoutsID",
            "TextureType",
            "Width",
            "Height",
        ],
    )?;
    let sections = load(
        "CharComponentTextureSections",
        &[
            "CharComponentTextureLayoutID",
            "SectionType",
            "X",
            "Y",
            "Width",
            "Height",
        ],
    )?;
    let textures = load("TextureFileData", &["MaterialResourcesID", "UsageType"])?;
    let tags = load(
        "ComponentTextureFileData",
        &["RaceID", "GenderIndex", "ClassID"],
    )
    .unwrap_or_default();
    let mask = |row: &[String]| {
        row.get(3).and_then(|value| {
            value
                .parse::<u32>()
                .ok()
                .or_else(|| value.parse::<i32>().ok().map(|n| n as u32))
        })
    };
    let base_layer = layers
        .values()
        .find(|row| number(row, 0) == layout && number(row, 1) == 1 && mask(row) == Some(u32::MAX));
    let mut result = Vec::new();
    for (&slot, &display) in &plan.slots {
        let priority = match slot {
            0 => 11,
            1 | 110 => 13,
            2 | 5 => 10,
            3 => 13,
            4 => 18,
            6 => 11,
            7 => 19,
            8 => 20,
            9 => 17,
            10 => 23,
            100 => 21,
            101 => 22,
            _ => continue,
        };
        for row in components.values().filter(|row| number(row, 0) == display) {
            let section_type = number(row, 1);
            if section_type >= 9 {
                continue;
            }
            let ids: Vec<_> = textures
                .iter()
                .filter(|(_, texture)| {
                    number(texture, 0) == number(row, 2) && number(texture, 1) == 0
                })
                .map(|(&id, _)| id)
                .filter(|&id| id != 0)
                .collect();
            let Some(file_id) = texture_for_identity(&ids, &tags, race, sex, class) else {
                continue;
            };
            let Some(section) = sections
                .values()
                .find(|section| number(section, 0) == layout && number(section, 1) == section_type)
            else {
                continue;
            };
            let Some(layer) = layers
                .values()
                .find(|row| {
                    number(row, 0) == layout
                        && mask(row).is_some_and(|m| m != u32::MAX && m & (1 << section_type) != 0)
                })
                .or(base_layer)
            else {
                continue;
            };
            let texture_type = number(layer, 1);
            if !matches!(texture_type, 1 | 8) {
                continue;
            }
            let Some(canvas) = canvases
                .values()
                .find(|row| number(row, 0) == layout && number(row, 1) == texture_type)
            else {
                continue;
            };
            let blend = number(layer, 2);
            result.push(SkinLayer {
                related_choice: 0,
                target: priority * 100 + section_type,
                texture_type,
                file_id,
                canvas: [number(canvas, 2), number(canvas, 3)],
                rect: [
                    number(section, 2),
                    number(section, 3),
                    number(section, 4),
                    number(section, 5),
                ],
                blend: if matches!(blend, 0 | 1) { 15 } else { blend },
            });
        }
    }
    Ok(result)
}
/// Resolve actual equipment source models using NPC slot and race/gender metadata.
pub fn npc_equipment_models(
    display: u32,
    creature: Option<u32>,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<NpcEquipmentModel>> {
    let plan = npc_equipment_plan(display, creature, &mut load)?;
    npc_equipment_models_from(&plan, load)
}

pub fn npc_equipment_models_from(
    plan: &NpcEquipmentPlan,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<NpcEquipmentModel>> {
    let slots = &plan.slots;
    let held_points = &plan.held_points;
    if slots.is_empty() {
        return Ok(Vec::new());
    }
    let displays = load("ItemDisplayInfo", &["ModelResourcesID"])?;
    let models = load("ModelFileData", &["ModelResourcesID"])?;
    let textures =
        load("TextureFileData", &["MaterialResourcesID", "UsageType"]).unwrap_or_default();
    let mats = load(
        "ItemDisplayInfoModelMatRes",
        &["ItemDisplayInfoID", "MaterialResourcesID"],
    )
    .unwrap_or_default();
    let identity = plan_identity(plan, &mut load).map(|[race, sex, _]| (race, sex));
    let components = load(
        "ComponentModelFileData",
        &["RaceID", "GenderIndex", "PositionIndex"],
    )
    .unwrap_or_default();
    let candidates = |resource| {
        models
            .iter()
            .filter(|(id, row)| **id != 0 && number(row, 0) == resource)
            .map(|(&id, _)| id)
            .collect::<Vec<_>>()
    };
    let select = |ids: &[u32], position: Option<u32>| -> Option<u32> {
        let eligible: Vec<_> = ids
            .iter()
            .copied()
            .filter(|id| {
                position.is_none_or(|pos| {
                    components
                        .get(id)
                        .and_then(|row| row.get(2))
                        .and_then(|value| value.parse::<u32>().ok())
                        == Some(pos)
                })
            })
            .collect();
        if eligible.len() == 1 {
            return eligible.first().copied();
        }
        let (race, sex) = identity?;
        eligible
            .into_iter()
            .filter_map(|id| {
                let row = components.get(&id)?;
                let model_race = row.first()?.parse::<u32>().ok()?;
                let model_sex = row.get(1)?.parse::<u32>().ok()?;
                let rank = if model_race == race && model_sex == sex {
                    0
                } else if model_race == race && model_sex == 2 {
                    1
                } else if model_race == 0 {
                    2
                } else {
                    return None;
                };
                Some((rank, id))
            })
            .min()
            .map(|(_, id)| id)
    };
    let mut result = Vec::new();
    let mut collection_groups = None;
    for (&slot, &display) in slots {
        let points: &[u32] = match slot {
            0 => &[11],
            1 if plan.player => &[6],
            1 => &[6, 5],
            10 => &[12],
            2..=9 => &[],
            _ => match held_points.get(&slot) {
                Some(points) => points,
                None => continue,
            },
        };
        let Some(resources) = displays.get(&display).and_then(|row| row.first()) else {
            continue;
        };
        let resources: Vec<_> = resources
            .split(',')
            .filter_map(|v| v.parse::<u32>().ok())
            .filter(|&id| id != 0)
            .collect();
        let Some(&resource) = resources.first() else {
            continue;
        };
        let ids = candidates(resource);
        let material_ids: BTreeSet<_> = mats
            .values()
            .filter(|row| number(row, 0) == display)
            .map(|row| number(row, 1))
            .filter(|&id| id != 0)
            .collect();
        let mut texture_candidates = textures
            .iter()
            .filter(|(_, row)| number(row, 1) == 0 && material_ids.contains(&number(row, 0)))
            .map(|(&id, _)| id);
        let texture = texture_candidates
            .next()
            .filter(|&id| id != 0 && texture_candidates.next().is_none());
        for (index, &point) in points.iter().enumerate() {
            let model = if matches!(slot, 1 | 110) {
                // Only candidates explicitly marked left or right can be
                // attached to that shoulder; other models may be collections.
                let mut all = ids.clone();
                if let Some(&second) = resources.get(1).filter(|&&id| id != resource) {
                    all.extend(candidates(second));
                }
                select(&all, Some(if slot == 110 { 1 } else { index as u32 }))
                    .or_else(|| (plan.player && slot == 1 && all.len() == 1).then(|| all[0]))
            } else {
                resources
                    .get(index)
                    .and_then(|&resource| select(&candidates(resource), None))
            };
            if let Some(model) = model {
                result.push(NpcEquipmentModel {
                    binding: NpcBinding::Attachment(point),
                    model,
                    texture,
                });
            }
        }
        // For original attachment slots, additional model resources are
        // collection models; armor slots start directly with collections.
        let attached_count = if matches!(slot, 1 | 110) {
            2
        } else {
            points.len()
        };
        let remaining = resources.iter().skip(attached_count);
        let group_mapping: &[u32] = match slot {
            0 => &[27, 21],
            3 => &[8, 10, 13, 22, 28],
            4 => &[18],
            5 => &[11, 9, 13],
            6 => &[5, 20],
            8 => &[4, 23],
            10 => &[15],
            _ => &[],
        };
        let mut used = BTreeSet::new();
        for &resource in remaining {
            if !used.insert(resource)
                || resources
                    .iter()
                    .take(points.len())
                    .any(|&attached| attached == resource)
            {
                continue;
            }
            let Some(model) = select(&candidates(resource), None) else {
                continue;
            };
            let geosets = if group_mapping.is_empty() {
                Vec::new()
            } else {
                let groups = collection_groups.get_or_insert_with(|| {
                    load("ItemDisplayInfo", &["AttachmentGeosetGroup"]).unwrap_or_default()
                });
                let Some(values) = groups.get(&display).and_then(|row| row.first()) else {
                    continue;
                };
                let selected: Vec<_> = values
                    .split(',')
                    .zip(group_mapping)
                    .filter_map(|(value, group)| {
                        value
                            .parse::<u32>()
                            .ok()
                            .filter(|&value| value < 99)
                            .map(|value| group * 100 + value + 1)
                    })
                    .collect();
                if selected.is_empty() {
                    continue;
                }
                selected
            };
            result.push(NpcEquipmentModel {
                binding: NpcBinding::Collection(geosets),
                model,
                texture,
            });
        }
    }
    Ok(result)
}
#[derive(Default, Debug)]
pub struct NpcGeometryRules {
    pub targets: Vec<u32>,
    pub hide_groups: BTreeSet<u32>,
}

impl NpcGeometryRules {
    pub fn hidden(
        &self,
        names: impl IntoIterator<Item = impl AsRef<str>>,
        base: &BTreeSet<usize>,
    ) -> BTreeSet<usize> {
        let names: Vec<_> = names.into_iter().collect();
        let mut hidden = hidden_groups_on_base(
            names.iter().map(|name| name.as_ref()),
            self.targets.iter().copied(),
            base,
        );
        hidden.extend(names.iter().enumerate().filter_map(|(index, name)| {
            let id = name
                .as_ref()
                .strip_prefix("geoset_")?
                .split('_')
                .next()?
                .parse::<u32>()
                .ok()?;
            (id % 100 != 0 && self.hide_groups.contains(&(id / 100))).then_some(index)
        }));
        hidden
    }
}
/** Read armor geoset choices for an NPC display; attachment models, texture
 * composition, and helmet/race visibility rules are handled separately. */
pub fn npc_equipment_rules(
    display: u32,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<NpcGeometryRules> {
    let plan = npc_equipment_plan(display, None, &mut load)?;
    npc_equipment_rules_from(&plan, load)
}

pub fn npc_equipment_rules_from(
    plan: &NpcEquipmentPlan,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<NpcGeometryRules> {
    let slots = &plan.slots;
    if slots.is_empty() {
        return Ok(Default::default());
    }
    let groups = load("ItemDisplayInfo", &["GeosetGroup", "HelmetGeosetVis"])
        .or_else(|_| load("ItemDisplayInfo", &["GeosetGroup"]))?;
    // Original NPC slot order, with shirt and legs before chest to resolve
    // conflicts in favor of chest. Glove, shoe, cloak and other groups are distinct.
    let mut targets = BTreeMap::new();
    for slot in [2, 5, 3, 0, 110, 1, 4, 6, 7, 8, 9, 10] {
        let Some(row) = slots.get(&slot).and_then(|id| groups.get(id)) else {
            continue;
        };
        let Some(field) = row.first() else {
            continue;
        };
        let values: Vec<_> = field.split(',').map(|v| v.parse::<u32>().ok()).collect();
        let mapping: &[(usize, u32)] = match slot {
            0 => &[(0, 27), (1, 21)],
            1 | 110 => &[(0, 26)],
            2 => &[(0, 8), (1, 10)],
            3 => &[(0, 8), (1, 10), (2, 13), (3, 22), (4, 28)],
            4 => &[(0, 18)],
            5 => &[(0, 11), (1, 9), (2, 13)],
            6 => &[(0, 5), (1, 20)],
            8 => &[(0, 4), (1, 23)],
            9 => &[(0, 12)],
            10 => &[(0, 15)],
            _ => &[],
        };
        for &(index, group) in mapping {
            let Some(value) = values.get(index).copied().unwrap_or(Some(0)) else {
                continue;
            };
            let value = if group == 20 {
                if value == 0 { 2 } else { value }
            } else {
                let Some(value) = value.checked_add(1) else {
                    continue;
                };
                value
            };
            if (1..100).contains(&value) {
                targets.insert(group, group * 100 + value);
            }
        }
    }
    let mut hide_groups = BTreeSet::new();
    if let Some(row) = slots.get(&0).and_then(|id| groups.get(id))
        && let Some(visibility) = row.get(1)
        && let Some([race, sex, _]) = plan_identity(plan, &mut load)
        && sex <= 1
        && let Some(vis) = visibility
            .split(',')
            .nth(sex as usize)
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|&vis| vis != 0)
        && let Ok(rules) = load(
            "HelmetGeosetData",
            &["HelmetGeosetVisDataID", "RaceID", "HideGeosetGroup"],
        )
    {
        hide_groups.extend(
            rules
                .values()
                .filter(|row| number(row, 0) == vis && number(row, 1) == race)
                .filter_map(|row| row.get(2)?.parse::<u32>().ok())
                .filter(|&group| group < 655),
        );
    }
    Ok(NpcGeometryRules {
        targets: targets.into_values().collect(),
        hide_groups,
    })
}

/// Match source geoset numbers, not display indices, so repeated submeshes stay in sync.
pub fn hidden_groups(
    names: impl IntoIterator<Item = impl AsRef<str>>,
    targets: impl IntoIterator<Item = u32>,
) -> BTreeSet<usize> {
    hidden_groups_on_base(names, targets, &BTreeSet::new())
}

pub fn hidden_groups_on_base(
    names: impl IntoIterator<Item = impl AsRef<str>>,
    targets: impl IntoIterator<Item = u32>,
    base: &BTreeSet<usize>,
) -> BTreeSet<usize> {
    let ids: Vec<_> = names
        .into_iter()
        .map(|n| {
            n.as_ref()
                .strip_prefix("geoset_")
                .and_then(|p| p.split('_').next())
                .and_then(|g| g.parse::<u32>().ok())
        })
        .collect();
    let visible_ids: BTreeSet<_> = ids.iter().flatten().copied().collect();
    let mut selected = BTreeMap::new();
    for target in targets {
        if target % 100 != 0 && visible_ids.contains(&target) {
            selected.insert(target / 100, target);
        }
    }
    ids.iter()
        .enumerate()
        .filter_map(|(i, id)| {
            let hidden = id
                .filter(|id| id % 100 != 0)
                .and_then(|id| selected.get(&(id / 100)).map(|&target| target != id))
                .unwrap_or_else(|| base.contains(&i));
            hidden.then_some(i)
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_items_and_equipment_plan_use_inventory_modifier_and_character_identity() {
        let load = |table: &str, fields: &[&str]| {
            Ok(match table {
                "ChrRaceXChrModel" => Table::from([row(77, &["3", "1", "13"])]),
                "ItemSparse" if fields == ["InventoryType"] => {
                    Table::from([row(101, &["1"]), row(102, &["3"]), row(103, &["13"])])
                }
                "ItemSparse" => Table::from([
                    row(101, &["Helm", "1", "2"]),
                    row(102, &["Shoulder", "3", "3"]),
                    row(103, &["Held", "13", "1"]),
                ]),
                "ItemModifiedAppearance" => Table::from([
                    row(1, &["101", "201", "0"]),
                    row(2, &["101", "202", "1"]),
                    row(3, &["102", "203", "0"]),
                    row(4, &["103", "204", "0"]),
                ]),
                "ItemAppearance" => Table::from([
                    row(201, &["301"]),
                    row(202, &["302"]),
                    row(203, &["303"]),
                    row(204, &["304"]),
                ]),
                "Item" => Table::from([row(103, &["2", "2"])]),
                _ => unreachable!(),
            })
        };
        let items = character_items(load).unwrap();
        assert_eq!(
            items.iter().find(|item| item.id == 101).unwrap().modifiers,
            [0, 1]
        );
        assert_eq!(
            items.iter().find(|item| item.id == 102).unwrap().slots,
            [1, 110]
        );
        let plan = character_equipment_plan(
            77,
            &BTreeMap::from([
                (
                    0,
                    CharacterItemSelection {
                        item_id: 101,
                        modifier: 1,
                    },
                ),
                (
                    110,
                    CharacterItemSelection {
                        item_id: 102,
                        modifier: 0,
                    },
                ),
                (
                    100,
                    CharacterItemSelection {
                        item_id: 103,
                        modifier: 0,
                    },
                ),
                (
                    10,
                    CharacterItemSelection {
                        item_id: 101,
                        modifier: 0,
                    },
                ),
            ]),
            load,
        )
        .unwrap();
        assert_eq!(plan.identity, Some([3, 1, 0]));
        assert_eq!(
            plan.slots,
            BTreeMap::from([(0, 302), (100, 304), (110, 303)])
        );
        assert_eq!(
            plan.held_points,
            BTreeMap::from([(100, vec![2]), (110, vec![5])])
        );
    }
    #[test]
    fn npc_equipment_skin_layers_select_identity_section_and_slot_priority() {
        let plan = NpcEquipmentPlan {
            extra: 77,
            slots: BTreeMap::from([(2, 21), (3, 22)]),
            held_points: BTreeMap::new(),
            ..Default::default()
        };
        let load = |table: &str, _: &[&str]| {
            Ok(match table {
                "ItemDisplayInfoMaterialRes" => {
                    Table::from([row(1, &["21", "3", "92"]), row(2, &["22", "3", "91"])])
                }
                "CreatureDisplayInfoExtra" => Table::from([row(77, &["3", "1", "12"])]),
                "ChrModel" => Table::from([row(7, &["71"])]),
                "ChrModelTextureLayer" => Table::from([
                    row(1, &["71", "1", "0", "-1"]),
                    row(2, &["71", "1", "1", "8"]),
                ]),
                "ChrModelMaterial" => Table::from([row(1, &["71", "1", "2", "1"])]),
                "CharComponentTextureSections" => {
                    Table::from([row(1, &["71", "3", "1", "0", "1", "1"])])
                }
                "TextureFileData" => Table::from([
                    row(42, &["91", "0"]),
                    row(43, &["91", "0"]),
                    row(44, &["91", "0"]),
                    row(45, &["92", "0"]),
                    row(46, &["91", "0"]),
                ]),
                "ComponentTextureFileData" => Table::from([
                    row(42, &["3", "0", "12"]),
                    row(43, &["3", "3", "0"]),
                    row(44, &["3", "1", "12"]),
                    row(46, &["3", "1", "7"]),
                ]),
                _ => unreachable!(),
            })
        };
        let layers = npc_equipment_skin_layers(&plan, 7, load).unwrap();
        assert_eq!(
            layers
                .iter()
                .map(|layer| (layer.target, layer.file_id, layer.blend, layer.rect))
                .collect::<Vec<_>>(),
            [(1003, 45, 15, [1, 0, 1, 1]), (1303, 44, 15, [1, 0, 1, 1])]
        );
        let disabled = plan.enabled(&BTreeSet::from([2]));
        assert_eq!(
            npc_equipment_skin_layers(&disabled, 7, load).unwrap().len(),
            1
        );
    }
    #[test]
    fn npc_equipment_plan_filters_armor_and_held_slots_independently() {
        let plan = NpcEquipmentPlan {
            extra: 77,
            slots: BTreeMap::from([(0, 18), (100, 19), (101, 20)]),
            held_points: BTreeMap::from([(100, vec![1]), (101, vec![2, 0])]),
            ..Default::default()
        };
        let selected = plan.clone().enabled(&BTreeSet::from([101]));
        assert_eq!(selected.slots, BTreeMap::from([(101, 20)]));
        assert_eq!(selected.held_points, BTreeMap::from([(101, vec![2, 0])]));
        let rules = npc_equipment_rules_from(&selected, |name, _| {
            assert_eq!(name, "ItemDisplayInfo");
            Ok(Table::new())
        })
        .unwrap();
        assert!(rules.targets.is_empty() && rules.hide_groups.is_empty());
        assert_eq!(plan.slots.len(), 3);
    }
    #[test]
    fn npc_helmet_visibility_uses_exact_race_and_gender_and_hides_body_only() {
        let rules = npc_equipment_rules(12, |table, _| {
            Ok(match table {
                "CreatureDisplayInfo" => Table::from([row(12, &["77"])]),
                "CreatureDisplayInfoExtra" => Table::from([row(77, &["3", "1"])]),
                "NPCModelItemSlotDisplayInfo" => Table::from([row(1, &["77", "0", "18"])]),
                "ItemDisplayInfo" => Table::from([row(18, &["1,0", "98,99"])]),
                "HelmetGeosetData" => Table::from([
                    row(1, &["99", "3", "1"]),
                    row(2, &["99", "4", "27"]),
                    row(3, &["98", "3", "21"]),
                ]),
                _ => unreachable!(),
            })
        })
        .unwrap();
        assert_eq!(rules.hide_groups, BTreeSet::from([1]));
        let names = [
            "geoset_2701_0",
            "geoset_2702_1",
            "geoset_101_2",
            "attachment_45_geoset_101_0",
        ];
        assert_eq!(
            rules.hidden(names, &BTreeSet::from([1])),
            BTreeSet::from([0, 2])
        );
    }
    #[test]
    fn npc_held_items_keep_concrete_creature_identity_and_default_modifier() {
        let models = npc_equipment_models(12, Some(13), |table, _| {
            Ok(match table {
                "CreatureDisplayInfo" => Table::from([row(12, &["0"])]),
                "Creature" => Table::from([row(13, &["101,102"]), row(14, &["103,0"])]),
                "ItemModifiedAppearance" => Table::from([
                    row(1, &["101", "201", "2"]),
                    row(2, &["101", "202", "0"]),
                    row(3, &["102", "203", "1"]),
                    row(4, &["103", "204", "0"]),
                ]),
                "ItemAppearance" => Table::from([
                    row(201, &["301"]),
                    row(202, &["302"]),
                    row(203, &["303"]),
                    row(204, &["304"]),
                ]),
                "Item" => Table::from([row(101, &["2", "2"])]),
                "ItemDisplayInfo" => Table::from([row(302, &["91"]), row(303, &["92,93"])]),
                "ModelFileData" => {
                    Table::from([row(42, &["91"]), row(43, &["92"]), row(44, &["93"])])
                }
                "CreatureDisplayInfoExtra"
                | "ComponentModelFileData"
                | "TextureFileData"
                | "ItemDisplayInfoModelMatRes" => Table::new(),
                _ => unreachable!(),
            })
        })
        .unwrap();
        assert_eq!(
            models
                .iter()
                .map(|model| (&model.binding, model.model))
                .collect::<Vec<_>>(),
            [
                (&NpcBinding::Attachment(2), 42),
                (&NpcBinding::Attachment(2), 43),
                (&NpcBinding::Attachment(0), 44)
            ]
        );
    }
    #[test]
    fn npc_saved_appearance_uses_exact_choices_and_hd_baked_material() {
        let appearance = npc_appearance(12, 7, |table, fields| {
            Ok(match table {
                "CreatureDisplayInfo" => Table::from([row(12, &["77"])]),
                "CreatureDisplayInfoOption" => {
                    Table::from([row(1, &["77", "1", "3"]), row(2, &["99", "1", "4"])])
                }
                "ChrCustomizationOption" => Table::from([row(1, &["7", "Hair", "0"])]),
                "ChrCustomizationChoice" => {
                    Table::from([row(3, &["1", "Short", "0"]), row(4, &["1", "Long", "1"])])
                }
                "ChrCustomizationGeoset" => Table::from([row(5, &["1", "2"])]),
                "ChrCustomizationElement" => Table::from([row(1, &["3", "5", "0", "0"])]),
                "CreatureDisplayInfoExtra" => Table::from([row(77, &["91", "92"])]),
                "TextureFileData" => Table::from([row(42, &["91", "0"]), row(43, &["92", "0"])]),
                "ChrModel" => Table::from([row(7, &["71"])]),
                "ChrModelMaterial" => Table::from([
                    row(1, &["71", "1", "2", "1"]),
                    row(2, &["71", "8", "2", "1"]),
                ]),
                _ => panic!("unexpected table {table} {fields:?}"),
            })
        })
        .unwrap();
        assert_eq!(appearance.geosets, [102]);
        assert_eq!(appearance.skin_layers.len(), 1);
        let layer = appearance.skin_layers[0];
        assert_eq!(
            (layer.file_id, layer.texture_type, layer.blend, layer.rect),
            (43, 1, 0, [0, 0, 2, 1])
        );
    }
    #[test]
    fn conditional_choices_require_resolved_creature_model_file() {
        let options = load_options(7, |table, _| {
            Ok(match table {
                "ChrCustomizationOption" => Table::from([row(1, &["7", "Body", "0"])]),
                "ChrCustomizationChoice" => Table::from([
                    row(3, &["1", "Normal", "0"]),
                    row(4, &["1", "Alternate", "1"]),
                    row(5, &["1", "Missing", "2"]),
                ]),
                "ChrCustomizationGeoset" => Table::new(),
                "ChrCustomizationElement" => Table::from([
                    row(1, &["4", "0", "0", "0", "0", "9"]),
                    row(2, &["5", "0", "0", "0", "0", "10"]),
                ]),
                "ChrCustomizationCondModel" => Table::from([row(9, &["11"]), row(10, &["12"])]),
                "CreatureModelData" => Table::from([row(11, &["49"])]),
                _ => unreachable!(),
            })
        })
        .unwrap();
        let choices = &options[0].choices;
        assert_eq!(choices[0].conditional_file, None);
        assert_eq!(choices[1].conditional_file, Some(49));
        assert!(choices[1].supported());
        assert_eq!(choices[2].conditional_file, None);
    }
    #[test]
    fn external_model_choices_accumulate_geosets_by_collection_file() {
        let options = load_options(7, |table, _| {
            Ok(match table {
                "ChrCustomizationOption" => {
                    Table::from([row(1, &["7", "Arms", "0"]), row(2, &["7", "Legs", "1"])])
                }
                "ChrCustomizationChoice" => {
                    Table::from([row(3, &["1", "Metal", "0"]), row(4, &["2", "Metal", "0"])])
                }
                "ChrCustomizationGeoset" => Table::new(),
                "ChrCustomizationElement" => Table::from([
                    row(1, &["3", "0", "0", "0", "10"]),
                    row(2, &["3", "0", "0", "0", "11"]),
                    row(3, &["4", "0", "0", "0", "12"]),
                    row(4, &["4", "0", "0", "0", "10"]),
                ]),
                "ChrCustomizationSkinnedModel" => Table::from([
                    row(10, &["52", "8", "1"]),
                    row(11, &["52", "9", "2"]),
                    row(12, &["53", "10", "3"]),
                ]),
                _ => unreachable!(),
            })
        })
        .unwrap();
        let choices = options.iter().map(|o| &o.choices[0]);
        assert!(choices.clone().all(Choice::supported));
        assert_eq!(
            active_skinned_models(choices),
            BTreeMap::from([
                (52, BTreeSet::from([801, 902])),
                (53, BTreeSet::from([1003])),
            ])
        );
    }
    #[test]
    fn skin_materials_follow_layout_canvas_section_and_related_choice() {
        let options = load_options(7, |table, _| {
            Ok(match table {
                "ChrModel" => Table::from([row(7, &["71"])]),
                "ChrCustomizationOption" => {
                    Table::from([row(1, &["7", "Base", "0"]), row(2, &["7", "Patch", "1"])])
                }
                "ChrCustomizationChoice" => {
                    Table::from([row(3, &["1", "Skin", "0"]), row(4, &["2", "Mark", "0"])])
                }
                "ChrCustomizationGeoset" => Table::new(),
                "ChrCustomizationElement" => Table::from([
                    row(1, &["3", "0", "0", "11"]),
                    row(2, &["4", "0", "3", "12"]),
                ]),
                "ChrCustomizationMaterial" => {
                    Table::from([row(11, &["81", "91"]), row(12, &["82", "92"])])
                }
                "ChrModelTextureLayer" => Table::from([
                    row(1, &["71", "81,0", "1", "1", "-1"]),
                    row(2, &["71", "82,0", "1", "9", "4"]),
                ]),
                "ChrModelMaterial" => Table::from([row(1, &["71", "1", "2", "1"])]),
                "CharComponentTextureSections" => {
                    Table::from([row(1, &["71", "2", "1", "0", "1", "1"])])
                }
                "TextureFileData" => Table::from([row(42, &["91", "0"]), row(43, &["92", "0"])]),
                _ => unreachable!(),
            })
        })
        .unwrap();
        let base = &options[0].choices[0];
        let patch = &options[1].choices[0];
        assert!(base.supported() && patch.supported());
        assert!(active_skin_layers([patch]).is_empty());
        let layers = active_skin_layers([base, patch]);
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].rect, [0, 0, 2, 1]);
        assert_eq!(layers[1].rect, [1, 0, 1, 1]);
        assert_eq!(layers[1].blend, 9);
        assert_eq!(layers[1].file_id, 43);
    }
    #[test]
    fn direct_materials_require_related_choice_and_exclude_composite_skin() {
        let options = load_options(7, |table, _| {
            Ok(match table {
                "ChrModel" => Table::from([row(7, &["71"])]),
                "ChrCustomizationOption" => {
                    Table::from([row(1, &["7", "Tint", "0"]), row(2, &["7", "Eyes", "1"])])
                }
                "ChrCustomizationChoice" => {
                    Table::from([row(3, &["1", "Red", "0"]), row(4, &["2", "Blue", "0"])])
                }
                "ChrCustomizationGeoset" => Table::new(),
                "ChrCustomizationElement" => Table::from([
                    row(1, &["3", "0", "4", "11"]),
                    row(2, &["3", "0", "0", "12"]),
                ]),
                "ChrCustomizationMaterial" => {
                    Table::from([row(11, &["81", "91"]), row(12, &["82", "92"])])
                }
                "ChrModelTextureLayer" => Table::from([
                    row(1, &["71", "81,0", "9"]),
                    row(2, &["71", "82,0", "1"]),
                    row(3, &["99", "81,0", "10"]),
                ]),
                "TextureFileData" => Table::from([row(42, &["91", "0"]), row(43, &["92", "0"])]),
                _ => unreachable!(),
            })
        })
        .unwrap();
        let tint = &options[0].choices[0];
        let eyes = &options[1].choices[0];
        assert!(tint.supported() && eyes.supported());
        assert!(active_direct_materials([tint]).is_empty());
        assert_eq!(
            active_direct_materials([tint, eyes]),
            BTreeMap::from([(9, 42)])
        );
    }
    #[test]
    fn npc_collection_models_follow_slot_geosets_and_extra_model_resources() {
        let models = npc_equipment_models(12, None, |table, fields| {
            Ok(match table {
                "CreatureDisplayInfo" => Table::from([row(12, &["77"])]),
                "NPCModelItemSlotDisplayInfo" => {
                    Table::from([row(1, &["77", "3", "21"]), row(2, &["77", "0", "22"])])
                }
                "ItemDisplayInfo" if fields == ["ModelResourcesID"] => {
                    Table::from([row(21, &["91,0"]), row(22, &["92,93"])])
                }
                "ItemDisplayInfo" => Table::from([row(21, &["0,1,2,0,0"]), row(22, &["1,0"])]),
                "ModelFileData" => {
                    Table::from([row(42, &["91"]), row(43, &["92"]), row(44, &["93"])])
                }
                "CreatureDisplayInfoExtra"
                | "ComponentModelFileData"
                | "TextureFileData"
                | "ItemDisplayInfoModelMatRes" => Table::new(),
                _ => unreachable!(),
            })
        })
        .unwrap();
        assert_eq!(
            models
                .iter()
                .map(|m| (&m.binding, m.model))
                .collect::<Vec<_>>(),
            [
                (&NpcBinding::Attachment(11), 43),
                (&NpcBinding::Collection(vec![2702, 2101]), 44),
                (
                    &NpcBinding::Collection(vec![801, 1002, 1303, 2201, 2801]),
                    42
                )
            ]
        );
    }
    #[test]
    fn npc_attachments_match_race_gender_and_explicit_shoulder_sides() {
        let attachments = npc_equipment_models(12, None, |table, _| {
            Ok(match table {
                "CreatureDisplayInfo" => Table::from([row(12, &["77"])]),
                "CreatureDisplayInfoExtra" => Table::from([row(77, &["3", "1"])]),
                "NPCModelItemSlotDisplayInfo" => {
                    Table::from([row(1, &["77", "0", "21"]), row(2, &["77", "1", "22"])])
                }
                "ItemDisplayInfo" => Table::from([row(21, &["91,0"]), row(22, &["92,92"])]),
                "ModelFileData" => Table::from([
                    row(42, &["91"]),
                    row(43, &["91"]),
                    row(44, &["91"]),
                    row(45, &["92"]),
                    row(46, &["92"]),
                    row(47, &["92"]),
                    row(48, &["92"]),
                ]),
                "ComponentModelFileData" => Table::from([
                    row(42, &["3", "2", "0"]),
                    row(43, &["3", "1", "0"]),
                    row(44, &["4", "1", "0"]),
                    row(45, &["3", "0", "0"]),
                    row(46, &["3", "2", "0"]),
                    row(47, &["0", "2", "1"]),
                    row(48, &["3", "1", "2"]),
                ]),
                "TextureFileData" | "ItemDisplayInfoModelMatRes" => Table::new(),
                _ => unreachable!(),
            })
        })
        .unwrap();
        assert_eq!(
            attachments
                .iter()
                .map(|a| (
                    match a.binding {
                        NpcBinding::Attachment(point) => point,
                        _ => 0,
                    },
                    a.model
                ))
                .collect::<Vec<_>>(),
            [(11, 43), (6, 46), (5, 47)]
        );
    }
    #[test]
    fn npc_attachments_resolve_unique_models_and_preserve_ambiguity() {
        let attachments = npc_equipment_models(12, None, |table, _| {
            Ok(match table {
                "CreatureDisplayInfo" => Table::from([row(12, &["77"])]),
                "NPCModelItemSlotDisplayInfo" => Table::from([
                    row(1, &["77", "0", "21"]),
                    row(2, &["77", "10", "22"]),
                    row(3, &["88", "0", "23"]),
                ]),
                "ItemDisplayInfo" => Table::from([row(21, &["91,0"]), row(22, &["92,0"])]),
                "ModelFileData" => {
                    Table::from([row(42, &["91"]), row(43, &["92"]), row(44, &["92"])])
                }
                "TextureFileData" => Table::from([row(50, &["95", "0"]), row(51, &["95", "1"])]),
                "ItemDisplayInfoModelMatRes" => Table::from([row(1, &["21", "95"])]),
                "CreatureDisplayInfoExtra" | "ComponentModelFileData" => Table::new(),
                _ => unreachable!(),
            })
        })
        .unwrap();
        assert_eq!(
            attachments,
            [NpcEquipmentModel {
                binding: NpcBinding::Attachment(11),
                model: 42,
                texture: Some(50)
            }]
        );
    }
    #[test]
    fn npc_equipment_resolves_display_slots_priorities_and_boots() {
        let rules = npc_equipment_rules(12, |table, _| {
            Ok(match table {
                "CreatureDisplayInfo" => Table::from([row(12, &["77"])]),
                "NPCModelItemSlotDisplayInfo" => Table::from([
                    row(1, &["77", "2", "21"]), // shirt lower priority
                    row(2, &["77", "3", "22"]), // chest overrides shirt and pants
                    row(3, &["77", "5", "23"]),
                    row(4, &["77", "6", "24"]), // boots special feet
                    row(5, &["99", "0", "25"]), // different NPC
                    row(6, &["77", "99", "25"]),
                    row(7, &["77", "bad", "25"]), // unknown slot
                ]),
                "ItemDisplayInfo" => Table::from([
                    row(21, &["3,4"]),
                    row(22, &["1,2,3,0,0"]),
                    row(23, &["4,0,7"]),
                    row(24, &["0,0"]),
                    row(25, &["1"]),
                ]),
                _ => unreachable!(),
            })
        })
        .unwrap();
        let targets = rules.targets;
        assert!(targets.contains(&802));
        assert!(targets.contains(&1003));
        assert!(targets.contains(&1304));
        assert!(targets.contains(&2002));
        assert!(!targets.contains(&2702));
        assert_eq!(
            hidden_groups(["geoset_801_0", "geoset_802_1", "geoset_999_2"], targets),
            BTreeSet::from([0])
        );
    }

    fn row(id: u32, fields: &[&str]) -> (u32, Vec<String>) {
        (id, fields.iter().map(|v| (*v).to_owned()).collect())
    }
    #[test]
    fn joins_model_choices_and_selects_group_without_hiding_other_groups() {
        let options = load_options(9, |table, _| {
            Ok(match table {
                "ChrCustomizationOption" => {
                    Table::from([row(1, &["9", "Hair", "1"]), row(8, &["8", "Other", "0"])])
                }
                "ChrCustomizationChoice" => {
                    Table::from([row(2, &["1", "Long", "2"]), row(3, &["1", "Short", "1"])])
                }
                "ChrCustomizationGeoset" => Table::from([row(4, &["1", "2"]), row(5, &["1", "1"])]),
                "ChrCustomizationElement" => Table::from([
                    row(6, &["2", "4", "0"]),
                    row(7, &["3", "5", "0"]),
                    row(8, &["3", "4", "7"]),
                ]),
                _ => unreachable!(),
            })
        })
        .unwrap();
        assert_eq!(options.len(), 1);
        assert_eq!(&options[0].choices[0].geosets, &[101]);
        assert_eq!(&options[0].choices[1].geosets, &[102]);
        assert_eq!(
            hidden_groups(
                [
                    "geoset_101_0",
                    "geoset_102_1",
                    "geoset_102_2",
                    "geoset_201_3",
                    "other"
                ],
                [102]
            ),
            BTreeSet::from([0])
        );
        assert!(hidden_groups(["geoset_101_0"], [102]).is_empty());
    }
}
