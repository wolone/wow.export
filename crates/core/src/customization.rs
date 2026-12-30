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
