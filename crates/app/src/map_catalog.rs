//! Original Map DB2 directory, current-build WDT resolution and expansion filters.
use crate::{
    SourceView,
    catalog_ui::{TableContext, read_table},
};
use gpui::{
    AppContext, Context, IntoElement, ObjectFit, Render, RenderImage, Role, Window, div, img,
    prelude::*, px, rgb,
};
use image::Frame;
use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::catalog::Table;
use wow_export_storage::listfile::Listfile;

#[derive(Debug)]
pub(super) struct MapEntry {
    pub map_id: Option<u32>,
    pub label: String,
    pub path: String,
    pub expansion: Option<u32>,
}
pub(super) type Directory = BTreeMap<u32, MapEntry>;

fn directory(
    ids: &[u32],
    list: &Listfile,
    rows: Table,
    cancel: &AtomicBool,
) -> io::Result<Directory> {
    let mut entries = Directory::new();
    let mut fallback = BTreeMap::new();
    for &id in ids {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Map catalog cancelled",
            ));
        }
        if let Some(name) = list.name(id).filter(|name| name.ends_with(".wdt")) {
            entries.insert(
                id,
                MapEntry {
                    map_id: None,
                    label: name.to_owned(),
                    path: name.to_owned(),
                    expansion: None,
                },
            );
            fallback.insert(name.to_lowercase(), id);
        }
    }
    // CASC root file_ids are sorted. Keep only WDTs in the active build/locale.
    for (map_id, row) in rows {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Map catalog cancelled",
            ));
        }
        let Some(dir) = row.first().filter(|dir| {
            !dir.is_empty()
                && dir.len() <= 128
                && !dir.contains(['/', '\\'])
                && dir.as_str() != "."
                && dir.as_str() != ".."
                && !dir.chars().any(char::is_control)
        }) else {
            continue;
        };
        let path = format!("world/maps/{dir}/{dir}.wdt");
        let id = row
            .get(3)
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|id| *id != 0 && ids.binary_search(id).is_ok())
            .or_else(|| fallback.get(&path.to_lowercase()).copied());
        let Some(id) = id else {
            continue;
        };
        if entries.get(&id).is_some_and(|entry| entry.map_id.is_some()) {
            continue;
        }
        let name = row.get(1).filter(|s| !s.is_empty()).unwrap_or(dir);
        let expansion = row.get(2).and_then(|s| s.parse().ok());
        entries.insert(
            id,
            MapEntry {
                map_id: Some(map_id),
                label: format!("[{map_id}] {name} ({dir})"),
                path,
                expansion,
            },
        );
    }
    Ok(entries)
}

pub(super) fn load(context: &TableContext, ids: &[u32]) -> io::Result<Directory> {
    let rows = match read_table(
        context,
        "Map",
        &["Directory", "MapName_lang", "ExpansionID", "WdtFileDataID"],
    ) {
        Err(e) if e.to_string().contains("missing column WdtFileDataID") => read_table(
            context,
            "Map",
            &["Directory", "MapName_lang", "ExpansionID"],
        )
        .unwrap_or_default(),
        Ok(rows) => rows,
        Err(_) => Table::new(),
    };
    directory(ids, context.list, rows, context.cancel)
}
pub(super) fn expansion_ids(entries: &Directory, expansion: Option<u32>) -> Vec<u32> {
    let mut ids = entries
        .iter()
        .filter(|(_, e)| expansion.is_none() || e.expansion == expansion)
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    ids.sort_by_cached_key(|id| entries[id].label.to_lowercase());
    ids
}
pub(super) fn filter(entries: &Directory, ids: &[u32], query: &str) -> Vec<u32> {
    let query = query.trim().to_lowercase();
    let number = query.parse::<u32>().ok();
    ids.iter()
        .copied()
        .filter(|id| {
            entries.get(id).is_some_and(|entry| {
                query.is_empty()
                    || number.is_some_and(|n| n == *id || entry.map_id == Some(n))
                    || entry.label.to_lowercase().contains(&query)
                    || entry.path.to_lowercase().contains(&query)
            })
        })
        .collect()
}
const EXPANSIONS: [(&str, &[u8]); 13] = [
    (
        "Classic",
        include_bytes!("../../../src/images/expansion/icon_classic.webp"),
    ),
    (
        "The Burning Crusade",
        include_bytes!("../../../src/images/expansion/icon_tbc.webp"),
    ),
    (
        "Wrath of the Lich King",
        include_bytes!("../../../src/images/expansion/icon_wotlk.webp"),
    ),
    (
        "Cataclysm",
        include_bytes!("../../../src/images/expansion/icon_cata.webp"),
    ),
    (
        "Mists of Pandaria",
        include_bytes!("../../../src/images/expansion/icon_mop.webp"),
    ),
    (
        "Warlords of Draenor",
        include_bytes!("../../../src/images/expansion/icon_wod.webp"),
    ),
    (
        "Legion",
        include_bytes!("../../../src/images/expansion/icon_legion.webp"),
    ),
    (
        "Battle for Azeroth",
        include_bytes!("../../../src/images/expansion/icon_bfa.webp"),
    ),
    (
        "Shadowlands",
        include_bytes!("../../../src/images/expansion/icon_slands.webp"),
    ),
    (
        "Dragonflight",
        include_bytes!("../../../src/images/expansion/icon_df.webp"),
    ),
    (
        "The War Within",
        include_bytes!("../../../src/images/expansion/icon_tww.webp"),
    ),
    (
        "Midnight",
        include_bytes!("../../../src/images/expansion/icon_midnight.webp"),
    ),
    (
        "The Last Titan",
        include_bytes!("../../../src/images/expansion/icon_tlt.webp"),
    ),
];
pub(super) fn icons() -> Vec<Option<Arc<RenderImage>>> {
    EXPANSIONS
        .iter()
        .map(|(_, bytes)| {
            let mut image = image::load_from_memory(bytes)
                .ok()?
                .thumbnail(32, 32)
                .to_rgba8();
            for p in image.pixels_mut() {
                p.0.swap(0, 2);
            }
            Some(Arc::new(RenderImage::new([Frame::new(image)])))
        })
        .collect()
}
struct ExpansionTip(&'static str);
impl Render for ExpansionTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().bg(rgb(0x2c3136)).px_2().py_1().child(self.0)
    }
}
impl SourceView {
    pub(super) fn select_map_expansion(&mut self, expansion: Option<u32>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(entries) = self.map_entries.as_ref() else {
            return;
        };
        self.map_expansion = expansion;
        self.category_ids = Some(Arc::new(expansion_ids(entries, expansion)));
        self.filtered_ids = None;
        self.page = 0;
        self.selected.clear();
        self.clear_inspection();
        if self.search_query.trim().is_empty() {
            cx.notify();
        } else {
            self.apply_filter(cx);
        }
    }
    pub(super) fn map_expansion_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .when(
                self.map_entries
                    .as_ref()
                    .is_some_and(|entries| entries.values().any(|e| e.map_id.is_some())),
                |p| {
                    p.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .id("map-all-expansions")
                                    .role(Role::Button)
                                    .bg(rgb(if self.map_expansion.is_none() {
                                        0x22b549
                                    } else {
                                        0x3c4147
                                    }))
                                    .px_2()
                                    .py_1()
                                    .cursor_pointer()
                                    .child(self.t("Show All"))
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.select_map_expansion(None, cx)
                                    })),
                            )
                            .children(EXPANSIONS.iter().enumerate().map(|(i, (name, _))| {
                                let name = *name;
                                div()
                                    .id(("map-expansion", i))
                                    .role(Role::Button)
                                    .cursor_pointer()
                                    .w(px(34.))
                                    .h(px(34.))
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(if self.map_expansion == Some(i as u32) {
                                        0x22b549
                                    } else {
                                        0x6c757d
                                    }))
                                    .bg(rgb(0x3c4147))
                                    .when_some(
                                        self.expansion_icons
                                            .get(i)
                                            .and_then(|image| image.as_ref()),
                                        |p, image| {
                                            p.child(
                                                img(image.clone())
                                                    .size_full()
                                                    .object_fit(ObjectFit::Contain),
                                            )
                                        },
                                    )
                                    .when(
                                        self.expansion_icons.get(i).is_none_or(Option::is_none),
                                        |p| p.child(format!("{i}")),
                                    )
                                    .tooltip(move |_, cx| cx.new(|_| ExpansionTip(name)).into())
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.select_map_expansion(Some(i as u32), cx)
                                    }))
                            })),
                    )
                },
            )
            .when(
                self.map_entries
                    .as_ref()
                    .is_some_and(|entries| entries.values().all(|e| e.map_id.is_none())),
                |p| {
                    p.child(
                        div()
                            .text_sm()
                            .child(self.t("Map metadata unavailable; showing named WDT files.")),
                    )
                },
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directory_matches_current_wdt_ids_maps_and_expansions() {
        let list = Listfile::from_names([
            (42, "world/maps/Test/Test.wdt"),
            (51, "world/maps/Other/Other.wdt"),
        ]);
        let rows = Table::from([
            (
                100,
                vec!["Test".into(), "Test Valley".into(), "0".into(), "0".into()],
            ),
            (
                101,
                vec![
                    "Direct".into(),
                    "Direct Name".into(),
                    "10".into(),
                    "50".into(),
                ],
            ),
            (
                102,
                vec![
                    "Missing".into(),
                    "Missing".into(),
                    "10".into(),
                    "999".into(),
                ],
            ),
            (
                103,
                vec!["../Bad".into(), "Bad".into(), "10".into(), "51".into()],
            ),
        ]);
        let entries = directory(&[42, 50, 51], &list, rows, &AtomicBool::new(false)).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[&42].map_id, Some(100));
        assert_eq!(entries[&50].path, "world/maps/Direct/Direct.wdt");
        assert_eq!(entries[&51].map_id, None);
        assert_eq!(expansion_ids(&entries, Some(10)), [50]);
        assert_eq!(filter(&entries, &[42, 50, 51], "100"), [42]);
        assert_eq!(filter(&entries, &[42, 50, 51], "DIRECT NAME"), [50]);
    }
}
