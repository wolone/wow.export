use crate::catalog::Table;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Clone, Debug)]
pub struct Choice {
    pub name: String,
    pub geosets: Vec<u32>,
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
/// Read base-model geoset choices. Material, conditional and collection-model
/// choices require their own appearance handling and are not inferred.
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
        ],
    )?;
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

/** Read armor geoset choices for an NPC display; attachment models, texture
 * composition, and helmet/race visibility rules are handled separately. */
pub fn npc_equipment_targets(
    display: u32,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<u32>> {
    let displays = load("CreatureDisplayInfo", &["ExtendedDisplayInfoID"])?;
    let Some(extra) = displays
        .get(&display)
        .map(|row| number(row, 0))
        .filter(|&id| id != 0)
    else {
        return Ok(Vec::new());
    };
    let armor = load(
        "NPCModelItemSlotDisplayInfo",
        &["NpcModelID", "ItemSlot", "ItemDisplayInfoID"],
    )?;
    let groups = load("ItemDisplayInfo", &["GeosetGroup"])?;
    let slots: BTreeMap<_, _> = armor
        .values()
        .filter(|row| number(row, 0) == extra && number(row, 2) != 0)
        .filter_map(|row| Some((row.get(1)?.parse::<u32>().ok()?, number(row, 2))))
        .collect();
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
