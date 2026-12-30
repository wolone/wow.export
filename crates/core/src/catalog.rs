//! Schema-projected DB2 joins for model-oriented resource catalogs.
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};
pub type Table = BTreeMap<u32, Vec<String>>;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogKind {
    Characters,
    Creatures,
    Items,
    ItemSets,
    Decor,
}
impl CatalogKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Characters => "Characters",
            Self::Creatures => "Creatures / NPCs",
            Self::Items => "Items",
            Self::ItemSets => "Item sets",
            Self::Decor => "Decor",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: u32,
    pub name: String,
    pub display_id: u32,
    pub models: Vec<u32>,
    pub textures: Vec<u32>,
    /// Creature texture variation slots 11, 12, 13. Zeros retain their slot.
    pub creature_variants: bool,
    pub character_model: Option<u32>,
    pub item_members: Vec<u32>,
}
pub struct Catalog {
    pub kind: CatalogKind,
    pub entries: Vec<Entry>,
    pub missing_links: usize,
    pub warnings: Vec<String>,
}
fn field(row: &[String], index: usize) -> &str {
    row.get(index).map_or("", String::as_str)
}
fn number(row: &[String], index: usize) -> u32 {
    field(row, index).parse().unwrap_or(0)
}
fn list(row: &[String], index: usize) -> Vec<u32> {
    field(row, index)
        .split(',')
        .map(|v| v.parse().unwrap_or(0))
        .collect()
}
fn unique(values: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut values: Vec<_> = values.into_iter().filter(|&id| id != 0).collect();
    values.sort_unstable();
    values.dedup();
    values
}
fn label(row: &[String], index: usize, prefix: &str, id: u32) -> String {
    let name = field(row, index);
    if name.is_empty() {
        format!("{prefix} {id}")
    } else {
        name.to_owned()
    }
}
pub fn build_catalog(
    kind: CatalogKind,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Catalog> {
    let mut entries = Vec::new();
    let mut missing = 0;
    let mut warnings = Vec::new();
    match kind {
        CatalogKind::Characters | CatalogKind::Creatures => {
            let models = load("CreatureModelData", &["FileDataID"])?;
            let displays = load(
                "CreatureDisplayInfo",
                &["ModelID", "TextureVariationFileDataID"],
            )?;
            let mut add = |id, name: String, display_id, character_model| -> io::Result<()> {
                let Some(display) = displays.get(&display_id) else {
                    missing += 1;
                    return Ok(());
                };
                let Some(model) = models.get(&number(display, 0)) else {
                    missing += 1;
                    return Ok(());
                };
                let fdid = number(model, 0);
                if fdid == 0 {
                    missing += 1;
                    return Ok(());
                }
                if entries.len() >= 1_000_000 {
                    return Err(io::Error::other("catalog entry limit exceeded"));
                }
                entries.push(Entry {
                    id,
                    name,
                    display_id,
                    models: vec![fdid],
                    textures: list(display, 1),
                    creature_variants: true,
                    character_model,
                    item_members: Vec::new(),
                });
                Ok(())
            };
            if kind == CatalogKind::Creatures {
                for (id, row) in load("Creature", &["Name_lang", "DisplayID"])? {
                    for display in unique(list(&row, 1)) {
                        add(id, label(&row, 0, "Creature", id), display, None)?;
                    }
                }
            } else {
                let chr_models = load("ChrModel", &["DisplayID"])?;
                let races = load("ChrRaces", &["Name_lang"])?;
                for (id, row) in load("ChrRaceXChrModel", &["ChrRacesID", "Sex", "ChrModelID"])? {
                    let race_id = number(&row, 0);
                    let model_id = number(&row, 2);
                    let name = races.get(&race_id).map_or_else(
                        || format!("Race {race_id}"),
                        |r| label(r, 0, "Race", race_id),
                    );
                    let sex = match number(&row, 1) {
                        0 => "Male".into(),
                        1 => "Female".into(),
                        s => format!("Sex {s}"),
                    };
                    if let Some(m) = chr_models.get(&model_id) {
                        add(id, format!("{name} / {sex}"), number(m, 0), Some(model_id))?;
                    }
                }
            }
        }
        CatalogKind::Items | CatalogKind::ItemSets => {
            let names = match load("ItemSparse", &["Display_lang"]) {
                Ok(table) => table,
                Err(e) => {
                    warnings.push(format!("Item names unavailable: {e}"));
                    Table::new()
                }
            };
            let appearances = load("ItemAppearance", &["ItemDisplayInfoID"])?;
            let displays = load("ItemDisplayInfo", &["ModelResourcesID"])?;
            let mut model_res: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            for (fdid, row) in load("ModelFileData", &["ModelResourcesID"])? {
                model_res.entry(number(&row, 0)).or_default().push(fdid);
            }
            let mut textures: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            match (
                load("TextureFileData", &["MaterialResourcesID", "UsageType"]),
                load(
                    "ItemDisplayInfoModelMatRes",
                    &["ItemDisplayInfoID", "MaterialResourcesID"],
                ),
            ) {
                (Ok(tfd), Ok(materials)) => {
                    let mut mat_res: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
                    for (fdid, row) in tfd {
                        if number(&row, 1) == 0 {
                            mat_res.entry(number(&row, 0)).or_default().push(fdid);
                        }
                    }
                    for row in materials.values() {
                        if let Some(ids) = mat_res.get(&number(row, 1)) {
                            textures.entry(number(row, 0)).or_default().extend(ids);
                        }
                    }
                }
                _ => warnings.push("Item texture material tables unavailable".into()),
            }
            for (_, row) in load(
                "ItemModifiedAppearance",
                &["ItemID", "ItemAppearanceID", "ItemAppearanceModifierID"],
            )? {
                let id = number(&row, 0);
                let modifier = number(&row, 2);
                let Some(appearance) = appearances.get(&number(&row, 1)) else {
                    missing += 1;
                    continue;
                };
                let display_id = number(appearance, 0);
                let Some(display) = displays.get(&display_id) else {
                    missing += 1;
                    continue;
                };
                let models = unique(
                    list(display, 0)
                        .into_iter()
                        .filter_map(|r| model_res.get(&r))
                        .flatten()
                        .copied(),
                );
                if models.is_empty() {
                    missing += 1;
                    continue;
                }
                let name = names
                    .get(&id)
                    .map_or_else(|| format!("Item {id}"), |r| label(r, 0, "Item", id));
                entries.push(Entry {
                    id,
                    name: format!("{name} (appearance {modifier})"),
                    display_id,
                    models,
                    textures: unique(textures.get(&display_id).into_iter().flatten().copied()),
                    creature_variants: false,
                    character_model: None,
                    item_members: Vec::new(),
                });
            }
        }
        CatalogKind::Decor => {
            for (id, row) in load("HouseDecor", &["Name_lang", "ModelFileDataID"])? {
                let fdid = number(&row, 1);
                if fdid == 0 {
                    missing += 1;
                    continue;
                }
                entries.push(Entry {
                    id,
                    name: label(&row, 0, "Decor", id),
                    display_id: 0,
                    models: vec![fdid],
                    textures: Vec::new(),
                    creature_variants: false,
                    character_model: None,
                    item_members: Vec::new(),
                });
            }
        }
    }
    if kind == CatalogKind::ItemSets {
        let mut by_item: BTreeMap<u32, (BTreeSet<u32>, BTreeSet<u32>)> = BTreeMap::new();
        for entry in entries.drain(..) {
            let pair = by_item.entry(entry.id).or_default();
            pair.0.extend(entry.models);
            pair.1.extend(entry.textures);
        }
        for (id, row) in load("ItemSet", &["Name_lang", "ItemID"])? {
            let members = unique(list(&row, 1));
            if members.is_empty() {
                continue;
            }
            let models = unique(members.iter().flat_map(|id| {
                by_item
                    .get(id)
                    .into_iter()
                    .flat_map(|p| p.0.iter().copied())
            }));
            let textures = unique(members.iter().flat_map(|id| {
                by_item
                    .get(id)
                    .into_iter()
                    .flat_map(|p| p.1.iter().copied())
            }));
            entries.push(Entry {
                id,
                name: label(&row, 0, "Item set", id),
                display_id: 0,
                models,
                textures,
                creature_variants: false,
                character_model: None,
                item_members: members,
            });
        }
        warnings.push(
            "Item set browsing only: equipment attachment and texture composition are not applied"
                .into(),
        );
    }
    entries.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then(a.id.cmp(&b.id))
            .then(a.display_id.cmp(&b.display_id))
    });
    entries.dedup_by(|a, b| {
        a.id == b.id && a.display_id == b.display_id && a.models == b.models && a.name == b.name
    });
    Ok(Catalog {
        kind,
        entries,
        missing_links: missing,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn table<const N: usize>(id: u32, fields: [&str; N]) -> Table {
        BTreeMap::from([(id, fields.map(str::to_owned).to_vec())])
    }
    #[test]
    fn catalogs_follow_model_texture_and_set_membership_links() {
        let load = |name: &str, _: &[&str]| {
            Ok(match name {
                "CreatureModelData" => table(10, ["42"]),
                "CreatureDisplayInfo" => table(11, ["10", "0,43,44"]),
                "Creature" => table(12, ["Creature", "11,0"]),
                "ChrModel" => table(13, ["11"]),
                "ChrRaces" => table(14, ["Race"]),
                "ChrRaceXChrModel" => table(15, ["14", "1", "13"]),
                "ItemSparse" => table(16, ["Item"]),
                "ItemAppearance" => table(17, ["18"]),
                "ItemDisplayInfo" => table(18, ["19"]),
                "ModelFileData" => table(42, ["19"]),
                "TextureFileData" => table(43, ["20", "0"]),
                "ItemDisplayInfoModelMatRes" => table(21, ["18", "20"]),
                "ItemModifiedAppearance" => table(22, ["16", "17", "0"]),
                "HouseDecor" => table(23, ["Decor", "42"]),
                "ItemSet" => table(24, ["Set", "16,0,16,99"]),
                _ => panic!("unexpected table"),
            })
        };
        for kind in [
            CatalogKind::Characters,
            CatalogKind::Creatures,
            CatalogKind::Items,
            CatalogKind::ItemSets,
            CatalogKind::Decor,
        ] {
            let result = build_catalog(kind, load).unwrap();
            assert_eq!(result.entries.len(), 1);
            let entry = &result.entries[0];
            assert_eq!(entry.models, [42]);
            if entry.creature_variants {
                assert_eq!(entry.textures, [0, 43, 44]);
            }
            if matches!(kind, CatalogKind::Items | CatalogKind::ItemSets) {
                assert_eq!(entry.textures, [43]);
            }
            if kind == CatalogKind::ItemSets {
                assert_eq!(entry.item_members, [16, 99]);
            }
            assert_eq!(result.missing_links, 0);
        }
    }
}
