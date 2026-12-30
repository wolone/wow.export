//! Journal encounter positions and original terrain / WMO minimap projection.
use crate::{
    catalog::Table,
    model::minimap::Layout,
    terrain::{GlobalWmo, TILE_SIZE},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Clone, Debug, PartialEq)]
pub struct WorldPosition {
    pub id: u32,
    pub label: String,
    pub x: f64,
    pub y: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub id: u32,
    pub label: String,
    pub x: f64,
    pub y: f64,
}
struct Assignment {
    min: [f64; 2],
    max: [f64; 2],
    region: [f64; 6],
    wmo: bool,
}
fn integer(row: &[String], index: usize) -> u32 {
    row.get(index).and_then(|v| v.parse().ok()).unwrap_or(0)
}
fn floats<const N: usize>(row: &[String], index: usize) -> Option<[f64; N]> {
    let entries = row
        .get(index)?
        .split(',')
        .map(str::trim)
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let values: [f64; N] = entries.try_into().ok()?;
    values.iter().all(|x| x.is_finite()).then_some(values)
}
pub fn world_positions(
    map: u32,
    mut load: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<WorldPosition>> {
    let instances: BTreeSet<_> = load("JournalInstance", &["MapID"])?
        .into_iter()
        .filter(|(_, row)| integer(row, 0) == map)
        .map(|(id, _)| id)
        .collect();
    if instances.is_empty() {
        return Ok(Vec::new());
    }
    let encounters = load(
        "JournalEncounter",
        &["JournalInstanceID", "UiMapID", "Map", "Name_lang"],
    )?;
    let fields = [
        "UiMapID",
        "MapID",
        "UiMin",
        "UiMax",
        "Region",
        "WMODoodadPlacementID",
        "WMOGroupID",
    ];
    let assignments =
        load("UiMapAssignment", &fields).or_else(|_| load("UiMapAssignment", &fields[..5]))?;
    let mut by_ui = BTreeMap::<u32, Vec<Assignment>>::new();
    for row in assignments.values().filter(|row| integer(row, 1) == map) {
        let (Some(min), Some(max), Some(region)) = (
            floats::<2>(row, 2),
            floats::<2>(row, 3),
            floats::<6>(row, 4),
        ) else {
            continue;
        };
        if max[0] <= min[0] || max[1] <= min[1] {
            continue;
        }
        by_ui.entry(integer(row, 0)).or_default().push(Assignment {
            min,
            max,
            region,
            wmo: integer(row, 5) != 0 || integer(row, 6) != 0,
        });
    }
    let mut result = Vec::new();
    for (id, row) in encounters {
        if !instances.contains(&integer(&row, 0)) {
            continue;
        }
        let Some([x, y]) = floats::<2>(&row, 2) else {
            continue;
        };
        if x == 0. && y == 0. {
            continue;
        }
        let Some(assignments) = by_ui.get(&integer(&row, 1)) else {
            continue;
        };
        let area = |a: &Assignment| {
            (a.max[0] - a.min[0]) * (a.max[1] - a.min[1]) + if a.wmo { 10. } else { 0. }
        };
        let Some(a) = assignments
            .iter()
            .filter(|a| x >= a.min[0] && x <= a.max[0] && y >= a.min[1] && y <= a.max[1])
            .min_by(|a, b| area(a).total_cmp(&area(b)))
            .or_else(|| assignments.first())
        else {
            continue;
        };
        let nx = (x - a.min[0]) / (a.max[0] - a.min[0]);
        let ny = (y - a.min[1]) / (a.max[1] - a.min[1]);
        let wx = a.region[3] + ny * (a.region[0] - a.region[3]);
        let wy = a.region[4] + nx * (a.region[1] - a.region[4]);
        if wx.is_finite() && wy.is_finite() {
            result.push(WorldPosition {
                id,
                label: row.get(3).cloned().unwrap_or_default(),
                x: wx,
                y: wy,
            });
        }
    }
    Ok(result)
}
fn marker(p: &WorldPosition, x: f64, y: f64) -> Option<Marker> {
    ((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)).then(|| Marker {
        id: p.id,
        label: p.label.clone(),
        x,
        y,
    })
}
pub fn terrain(p: &WorldPosition) -> Option<Marker> {
    marker(
        p,
        (32. - p.y / f64::from(TILE_SIZE)) / 64.,
        (32. - p.x / f64::from(TILE_SIZE)) / 64.,
    )
}
pub fn wmo(p: &WorldPosition, layout: &Layout, placement: &GlobalWmo) -> Option<Marker> {
    let identity = placement.position == [0.; 3]
        && placement.rotation == [0.; 3]
        && matches!(placement.scale, 0 | 1024);
    let (x, y) = if identity {
        (p.x, p.y)
    } else {
        let theta = (f64::from(placement.rotation[1]) - 90.).to_radians();
        let (sin, cos) = theta.sin_cos();
        let k = if placement.scale == 0 {
            1.
        } else {
            f64::from(placement.scale) / 1024.
        };
        let base = f64::from(TILE_SIZE) * 32.;
        let dx = (base - f64::from(placement.position[0]) - p.y) / k;
        let dz = (base - f64::from(placement.position[2]) - p.x) / k;
        (-(cos * dx - sin * dz), -(-sin * dx - cos * dz))
    };
    let left = -layout.min[0] / 2.;
    let top = -layout.max[1] / 2.;
    let right = -layout.max[0] / 2.;
    let bottom = -layout.min[1] / 2.;
    marker(p, (x - left) / (right - left), (y - top) / (bottom - top))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: u32, values: &[&str]) -> (u32, Vec<String>) {
        (id, values.iter().map(|v| v.to_string()).collect())
    }
    #[test]
    fn journal_joins_instance_and_prefers_surface_assignment() {
        let positions = world_positions(100, |table, _| {
            Ok(match table {
                "JournalInstance" => Table::from([row(11, &["100"]), row(12, &["200"])]),
                "JournalEncounter" => Table::from([
                    row(1, &["11", "7", "0.25,0.75", "Boss"]),
                    row(2, &["12", "7", "0.25,0.75", "Other"]),
                    row(3, &["11", "7", "0,0", "Missing"]),
                ]),
                "UiMapAssignment" => Table::from([
                    row(
                        1,
                        &["7", "100", "0,0", "1,1", "-100,-200,0,100,200,0", "0", "0"],
                    ),
                    row(
                        2,
                        &["7", "100", "0,0", "1,1", "999,999,0,999,999,0", "0", "1"],
                    ),
                ]),
                _ => unreachable!(),
            })
        })
        .unwrap();
        assert_eq!(
            positions,
            vec![WorldPosition {
                id: 1,
                label: "Boss".into(),
                x: -50.,
                y: 100.
            }]
        );
        let marker = terrain(&positions[0]).unwrap();
        assert!((marker.x - (32. - 100. / f64::from(TILE_SIZE)) / 64.).abs() < 1e-9);
        assert!((marker.y - (32. + 50. / f64::from(TILE_SIZE)) / 64.).abs() < 1e-9);
    }
    #[test]
    fn global_marker_handles_identity_and_placed_wmo_coordinates() {
        let layout = Layout {
            id: 77,
            width: 512,
            height: 512,
            min: [-20., -40., 5.],
            max: [492., 472., 8.],
            tiles: vec![],
        };
        let mut placement = GlobalWmo {
            file_id: 43,
            name: None,
            unique_id: 1,
            position: [0.; 3],
            rotation: [0.; 3],
            upper_extents: [0.; 3],
            lower_extents: [0.; 3],
            doodad_set: 0,
            name_set: 0,
            flags: 0,
            scale: 1024,
        };
        let mut position = WorldPosition {
            id: 1,
            label: "Boss".into(),
            x: -118.,
            y: -108.,
        };
        let marker = wmo(&position, &layout, &placement).unwrap();
        assert_eq!((marker.x, marker.y), (0.5, 0.5));
        placement.position = [TILE_SIZE * 32., 0., TILE_SIZE * 32.];
        placement.rotation = [0., 90., 0.];
        position.x = 108.;
        position.y = -118.;
        let marker = wmo(&position, &layout, &placement).unwrap();
        assert!((marker.x - 0.5).abs() < 1e-9);
        assert!((marker.y - 0.5).abs() < 1e-9);
    }
}
