use crate::catalog::Table;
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
    pub material_gate: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectMaterial {
    pub related_choice: u32,
    pub texture_type: u32,
    pub file_id: u32,
}
impl Choice {
    pub fn supported(&self) -> bool {
        !self.geosets.is_empty() || !self.materials.is_empty() || self.material_gate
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
#[derive(Clone, Debug)]
pub struct OptionGroup {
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
/// Resolve geometry choices and supported direct texture materials, keeping
/// body-skin composite types 1 and 8 for their own appearance pipeline.
fn direct_materials(
    model: u32,
    elements: &Table,
    load: &mut impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<BTreeMap<u32, Vec<DirectMaterial>>> {
    if !elements.values().any(|row| number(row, 3) != 0) {
        return Ok(BTreeMap::new());
    }
    let models = load("ChrModel", &["CharComponentTextureLayoutID"])?;
    let Some(layout) = models
        .get(&model)
        .map(|row| number(row, 0))
        .filter(|&id| id != 0)
    else {
        return Ok(BTreeMap::new());
    };
    let materials = load(
        "ChrCustomizationMaterial",
        &["ChrModelTextureTargetID", "MaterialResourcesID"],
    )?;
    let layers = load(
        "ChrModelTextureLayer",
        &[
            "CharComponentTextureLayoutsID",
            "ChrModelTextureTargetID",
            "TextureType",
        ],
    )?;
    let textures = load("TextureFileData", &["MaterialResourcesID", "UsageType"])?;
    let layer_types: BTreeMap<_, _> = layers
        .values()
        .filter(|row| number(row, 0) == layout)
        .filter_map(|row| {
            Some((
                row.get(1)?.split(',').next()?.parse::<u32>().ok()?,
                number(row, 2),
            ))
        })
        .filter(|(_, kind)| !matches!(*kind, 0 | 1 | 8))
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
    let mut result: BTreeMap<u32, Vec<DirectMaterial>> = BTreeMap::new();
    for row in elements.values() {
        let Some(material) = materials.get(&number(row, 3)) else {
            continue;
        };
        let resource = number(material, 1);
        let Some(&texture_type) = layer_types.get(&number(material, 0)) else {
            continue;
        };
        let Some(&file_id) = texture_by_material
            .get(&resource)
            .filter(|_| !ambiguous.contains(&resource))
        else {
            continue;
        };
        result
            .entry(number(row, 0))
            .or_default()
            .push(DirectMaterial {
                related_choice: number(row, 2),
                texture_type,
                file_id,
            });
    }
    Ok(result)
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
        ],
    )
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
    let mut materials = direct_materials(model, &elements, &mut load).unwrap_or_default();
    let gate_ids: BTreeSet<_> = materials
        .values()
        .flatten()
        .map(|material| material.related_choice)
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
                material_gate: gate_ids.contains(&id),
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
                name: name(&row, 1, "Option", id),
                choices: choices.into_iter().map(|(_, _, c)| c).collect(),
            },
        ));
    }
    result.sort_by_key(|(order, id, _)| (*order, *id));
    Ok(result.into_iter().map(|(_, _, o)| o).collect())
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

/// Resolve actual equipment source models using NPC slot and race/gender metadata.
/// Preserve explicit shoulder position data and original attachment/collection slot mapping.
pub fn npc_equipment_models(
    display: u32,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<NpcEquipmentModel>> {
    let (extra, slots) = npc_equipment_slots(display, &mut load)?;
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
    let identity = load(
        "CreatureDisplayInfoExtra",
        &["DisplayRaceID", "DisplaySexID"],
    )
    .ok()
    .and_then(|table| table.get(&extra).cloned())
    .and_then(|row| {
        Some((
            row.first()?.parse::<u32>().ok()?,
            row.get(1)?.parse::<u32>().ok()?,
        ))
    });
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
    for slot in 0..=10 {
        let points: &[u32] = match slot {
            0 => &[11],
            1 => &[6, 5],
            10 => &[12],
            _ => &[],
        };
        let Some(&display) = slots.get(&slot) else {
            continue;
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
            let model = if slot == 1 {
                // Only candidates explicitly marked left or right can be
                // attached to that shoulder; other models may be collections.
                let mut all = ids.clone();
                if let Some(&second) = resources.get(1).filter(|&&id| id != resource) {
                    all.extend(candidates(second));
                }
                select(&all, Some(index as u32))
            } else {
                select(&ids, None)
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
        let remaining = resources.iter().skip(points.len());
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
/** Read armor geoset choices for an NPC display; attachment models, texture
 * composition, and helmet/race visibility rules are handled separately. */
pub fn npc_equipment_targets(
    display: u32,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<u32>> {
    let (_, slots) = npc_equipment_slots(display, &mut load)?;
    if slots.is_empty() {
        return Ok(Vec::new());
    }
    let groups = load("ItemDisplayInfo", &["GeosetGroup"])?;
    // Original NPC slot order, with shirt and legs before chest to resolve
    // conflicts in favor of chest. Glove, shoe, cloak and other groups are distinct.
    let mut targets = BTreeMap::new();
    for slot in [2, 5, 3, 0, 1, 4, 6, 7, 8, 9, 10] {
        let Some(row) = slots.get(&slot).and_then(|id| groups.get(id)) else {
            continue;
        };
        let Some(field) = row.first() else {
            continue;
        };
        let values: Vec<_> = field.split(',').map(|v| v.parse::<u32>().ok()).collect();
        let mapping: &[(usize, u32)] = match slot {
            0 => &[(0, 27), (1, 21)],
            1 => &[(0, 26)],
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
    Ok(targets.into_values().collect())
}

/// Match source geoset numbers, not display indices, so repeated submeshes stay in sync.
pub fn hidden_groups(
    names: impl IntoIterator<Item = impl AsRef<str>>,
    targets: impl IntoIterator<Item = u32>,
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
            let id = (*id)?;
            (id % 100 != 0
                && selected
                    .get(&(id / 100))
                    .is_some_and(|&target| target != id))
            .then_some(i)
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;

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
        let models = npc_equipment_models(12, |table, fields| {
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
        let attachments = npc_equipment_models(12, |table, _| {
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
        let attachments = npc_equipment_models(12, |table, _| {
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
        let targets = npc_equipment_targets(12, |table, _| {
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
