//! Validated DB2 texture atlas metadata and region bounds.
use crate::catalog::Table;
use std::io;

#[derive(Debug)]
pub struct Region {
    pub id: u32,
    pub name: String,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}
#[derive(Debug)]
pub struct Atlas {
    pub width: u32,
    pub height: u32,
    pub regions: Vec<Region>,
}

/// Project the two original DB2 tables for one texture.
pub fn load_atlas(
    file: u32,
    dimensions: (u32, u32),
    mut read: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Atlas> {
    let number = |row: &[String], index: usize| -> Option<u32> { row.get(index)?.parse().ok() };
    let atlases = read(
        "UiTextureAtlas",
        &["FileDataID", "AtlasWidth", "AtlasHeight"],
    )?;
    let (&id, _) = atlases
        .iter()
        .find(|(_, row)| {
            number(row, 0) == Some(file)
                && number(row, 1) == Some(dimensions.0)
                && number(row, 2) == Some(dimensions.1)
        })
        .ok_or_else(|| io::Error::other("No texture atlas with matching dimensions"))?;
    let (width, height) = dimensions;
    if width == 0 || height == 0 {
        return Err(io::Error::other("Invalid atlas dimensions"));
    }
    let members = read(
        "UiTextureAtlasMember",
        &[
            "UiTextureAtlasID",
            "CommittedName",
            "Width",
            "Height",
            "CommittedLeft",
            "CommittedTop",
        ],
    )?;
    let mut regions = Vec::new();
    let mut pixels = 0u64;
    for (member, row) in members {
        if number(&row, 0) != Some(id) {
            continue;
        }
        let (Some(w), Some(h), Some(left), Some(top)) = (
            number(&row, 2),
            number(&row, 3),
            number(&row, 4),
            number(&row, 5),
        ) else {
            continue;
        };
        if w == 0
            || h == 0
            || left.checked_add(w).is_none_or(|x| x > width)
            || top.checked_add(h).is_none_or(|y| y > height)
        {
            continue;
        }
        pixels = pixels.saturating_add(u64::from(w) * u64::from(h));
        // ponytail: keep overlay and total crop work bounded for malformed metadata.
        if regions.len() >= 4096 || pixels > 64 * 1024 * 1024 {
            return Err(io::Error::other("Texture atlas exceeds region budget"));
        }
        regions.push(Region {
            id: member,
            name: row[1].clone(),
            left,
            top,
            width: w,
            height: h,
        });
    }
    if regions.is_empty() {
        return Err(io::Error::other("No valid atlas regions found"));
    }
    Ok(Atlas {
        width,
        height,
        regions,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matching_atlas_filters_invalid_and_unrelated_regions() {
        let make = |rows: &[(u32, &[&str])]| {
            rows.iter()
                .map(|(id, row)| (*id, row.iter().map(|s| s.to_string()).collect()))
                .collect::<Table>()
        };
        let atlases = make(&[(7, &["42", "2", "1"]), (8, &["43", "2", "1"])]);
        let members = make(&[
            (1, &["7", "left", "1", "1", "0", "0"]),
            (2, &["7", "right", "1", "1", "1", "0"]),
            (3, &["8", "other", "1", "1", "0", "0"]),
            (4, &["7", "outside", "1", "1", "2", "0"]),
            (5, &["7", "overflow", "2", "1", "4294967295", "0"]),
            (6, &["7", "zero", "0", "1", "0", "0"]),
        ]);
        let mut read = |table: &str, _: &[&str]| {
            Ok(if table == "UiTextureAtlas" {
                atlases.clone()
            } else {
                members.clone()
            })
        };
        let atlas = load_atlas(42, (2, 1), &mut read).unwrap();
        assert_eq!(
            atlas
                .regions
                .iter()
                .map(|r| (r.id, r.left, r.width))
                .collect::<Vec<_>>(),
            [(1, 0, 1), (2, 1, 1)]
        );
        assert!(load_atlas(42, (4, 2), &mut read).is_err());
    }
}
