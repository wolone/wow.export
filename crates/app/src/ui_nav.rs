//! Resource navigation following the original NW.js icon order.
use crate::SourceView;
use gpui::{AppContext, Context, IntoElement, Render, Role, Window, div, prelude::*, px, rgb, svg};
use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::catalog::CatalogKind;
use wow_export_storage::listfile::Listfile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Category {
    Maps,
    Data,
    Text,
    Fonts,
    Videos,
    Models,
    Audio,
    Textures,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Category(Category),
    Catalog(CatalogKind),
    Raw,
    Install,
    Zones,
}
const CASC: [Section; 14] = [
    Section::Category(Category::Maps),
    Section::Zones,
    Section::Category(Category::Data),
    Section::Category(Category::Text),
    Section::Category(Category::Fonts),
    Section::Category(Category::Videos),
    Section::Category(Category::Models),
    Section::Catalog(CatalogKind::Creatures),
    Section::Catalog(CatalogKind::Decor),
    Section::Category(Category::Audio),
    Section::Catalog(CatalogKind::Items),
    Section::Catalog(CatalogKind::ItemSets),
    Section::Catalog(CatalogKind::Characters),
    Section::Category(Category::Textures),
];
const MPQ: [Section; 7] = [
    Section::Category(Category::Audio),
    Section::Category(Category::Textures),
    Section::Category(Category::Fonts),
    Section::Raw,
    Section::Category(Category::Data),
    Section::Category(Category::Maps),
    Section::Category(Category::Models),
];
impl Section {
    fn label(self) -> &'static str {
        match self {
            Self::Category(Category::Maps) => "Maps",
            Self::Category(Category::Data) => "Data",
            Self::Category(Category::Text) => "Text",
            Self::Category(Category::Fonts) => "Fonts",
            Self::Category(Category::Videos) => "Videos",
            Self::Category(Category::Models) => "Models",
            Self::Category(Category::Audio) => "Audio",
            Self::Category(Category::Textures) => "Textures",
            Self::Catalog(kind) => kind.title(),
            Self::Raw => "Browse Raw Client Files",
            Self::Install => "Browse Install Manifest",
            Self::Zones => "Zones (not migrated)",
        }
    }
    fn icon(self) -> &'static [u8] {
        match self {
            Self::Category(Category::Maps) => include_bytes!("../../../src/fa-icons/map.svg"),
            Self::Category(Category::Data) => include_bytes!("../../../src/fa-icons/database.svg"),
            Self::Category(Category::Text) => {
                include_bytes!("../../../src/fa-icons/file-lines.svg")
            }
            Self::Category(Category::Fonts) => include_bytes!("../../../src/fa-icons/font.svg"),
            Self::Category(Category::Videos) => include_bytes!("../../../src/fa-icons/film.svg"),
            Self::Category(Category::Models) => include_bytes!("../../../src/fa-icons/cube.svg"),
            Self::Category(Category::Audio) => include_bytes!("../../../src/fa-icons/music.svg"),
            Self::Category(Category::Textures) => include_bytes!("../../../src/fa-icons/image.svg"),
            Self::Catalog(CatalogKind::Characters) => {
                include_bytes!("../../../src/fa-icons/person-solid.svg")
            }
            Self::Catalog(CatalogKind::Creatures) => {
                include_bytes!("../../../src/fa-icons/nessy.svg")
            }
            Self::Catalog(CatalogKind::Decor) => include_bytes!("../../../src/fa-icons/house.svg"),
            Self::Catalog(CatalogKind::Items) => include_bytes!("../../../src/fa-icons/sword.svg"),
            Self::Catalog(CatalogKind::ItemSets) => {
                include_bytes!("../../../src/fa-icons/armour.svg")
            }
            Self::Raw => include_bytes!("../../../src/fa-icons/fish.svg"),
            Self::Install => include_bytes!("../../../src/fa-icons/clipboard-list.svg"),
            Self::Zones => include_bytes!("../../../src/fa-icons/mountain-castle.svg"),
        }
    }
}
impl Category {
    fn matches(self, name: &str) -> bool {
        let extensions: &[&str] = match self {
            Self::Maps => &[".wdt"],
            Self::Data => &[".db2", ".dbc"],
            Self::Text => &[
                ".txt", ".lua", ".xml", ".sbt", ".wtf", ".htm", ".toc", ".xsd",
            ],
            Self::Fonts => &[".ttf", ".otf"],
            Self::Videos => &[".avi", ".mp4", ".webm"],
            Self::Models => &[".m2", ".wmo", ".mdx", ".m3"],
            Self::Audio => &[".ogg", ".mp3", ".wav", ".unk_sound"],
            Self::Textures => &[".blp"],
        };
        if !extensions.iter().any(|ext| name.ends_with(ext)) {
            return false;
        }
        if self == Self::Models {
            let bytes = name.as_bytes();
            // Use the original model filter's numbered WMO group and LOD exclusions.
            let numbered = bytes
                .windows(5)
                .any(|w| w[0] == b'_' && w[1..4].iter().all(u8::is_ascii_digit) && w[4] == b'_');
            let lod = name.strip_suffix(".wmo").is_some_and(|stem| {
                let b = stem.as_bytes();
                b.len() >= 4
                    && ((&b[b.len() - 4..b.len() - 1] == b"lod" && b[b.len() - 1].is_ascii_digit())
                        || (b[b.len() - 4] == b'_'
                            && b[b.len() - 3..].iter().all(u8::is_ascii_digit)))
            });
            return !numbered && !lod;
        }
        true
    }
}
fn category_ids(
    ids: &[u32],
    list: &Listfile,
    category: Category,
    cancel: &AtomicBool,
) -> io::Result<Vec<u32>> {
    let mut selected = Vec::new();
    for &id in ids {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "category filter cancelled",
            ));
        }
        if list.name(id).is_some_and(|name| category.matches(name)) {
            selected.push(id);
        }
    }
    Ok(selected)
}
fn data_directory(
    ids: &[u32],
    list: Option<&Listfile>,
    manifest: &BTreeMap<u32, String>,
    cancel: &AtomicBool,
) -> io::Result<(Vec<u32>, BTreeMap<u32, String>)> {
    let mut names = BTreeMap::new();
    for &id in ids {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "data directory cancelled",
            ));
        }
        if let Some(name) = manifest.get(&id) {
            names.insert(id, format!("DBFilesClient/{name}.db2"));
        } else if let Some(name) = list
            .and_then(|list| list.name(id))
            .filter(|name| Category::Data.matches(name))
        {
            names.insert(id, name.to_owned());
        }
    }
    let mut ids = names.keys().copied().collect::<Vec<_>>();
    ids.sort_by_cached_key(|id| names[id].to_ascii_lowercase());
    Ok((ids, names))
}

struct NavTooltip(&'static str);
impl Render for NavTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(0x2c3136))
            .text_color(rgb(0xd5d6d7))
            .px_3()
            .py_2()
            .child(self.0)
    }
}
impl SourceView {
    fn active_section(&self) -> Section {
        if let Some(catalog) = &self.catalog {
            Section::Catalog(catalog.kind)
        } else if self.install_catalog.is_some() {
            Section::Install
        } else {
            self.category.map_or(Section::Raw, Section::Category)
        }
    }
    pub(super) fn resource_section_label(&self) -> &'static str {
        self.active_section().label()
    }
    pub(super) fn reset_category(&mut self) {
        self.category = None;
        self.category_ids = None;
        self.data_names = None;
        self.map_entries = None;
        self.map_expansion = None;
    }
    pub(super) fn select_raw_section(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.reset_category();
        self.catalog = None;
        self.catalog_page = 0;
        self.clear_install();
        self.selected.clear();
        self.clear_filter();
        self.clear_inspection();
        self.error = None;
        cx.notify();
    }
    pub(super) fn select_category(&mut self, category: Category, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let data = category == Category::Data
            && !matches!(self.active_build, Some(crate::sources::ActiveBuild::Mpq(_)));
        let list = self.listfile.clone();
        if !data && list.is_none() {
            self.error = Some("Load Listfile before selecting a resource category".into());
            cx.notify();
            return;
        }
        let map_build = self.active_build.clone().filter(|b| {
            category == Category::Maps && !matches!(b, crate::sources::ActiveBuild::Mpq(_))
        });
        let version = if self.builds.len() == 1 {
            Some(self.builds[0].version.clone())
        } else {
            None
        };
        let locale = self.locale;
        let schema_dir = self.schema_directory();
        let schema_cache = self.prefs.schema_cache();
        let ids = self.resource_ids.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(cancel.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    if data {
                        let manifest = crate::schema_source::manifest(
                            schema_dir.as_deref(),
                            schema_cache.as_deref(),
                            &cancel,
                        )
                        .unwrap_or_default();
                        data_directory(&ids, list.as_deref(), &manifest, &cancel)
                            .map(|(ids, names)| (ids, Some(Arc::new(names)), None))
                    } else if let (Some(build), Some(list)) = (map_build.as_ref(), list.as_ref()) {
                        let context = crate::catalog_ui::TableContext {
                            build,
                            list,
                            dir: schema_dir.as_deref(),
                            cache: schema_cache.as_deref(),
                            version: version.as_deref(),
                            locale,
                            cancel: &cancel,
                        };
                        crate::map_catalog::load(&context, &ids).map(|entries| {
                            (
                                crate::map_catalog::expansion_ids(&entries, None),
                                None,
                                Some(Arc::new(entries)),
                            )
                        })
                    } else {
                        category_ids(
                            &ids,
                            list.as_deref().expect("checked listfile"),
                            category,
                            &cancel,
                        )
                        .map(|ids| (ids, None, None))
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok((ids, names, maps)) => {
                        view.select_raw_section(cx);
                        view.data_names = names;
                        view.map_entries = maps;
                        view.category = Some(category);
                        view.category_ids = Some(Arc::new(ids));
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    fn select_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.nav_extra_open = false;
        match section {
            Section::Category(category) => self.select_category(category, cx),
            Section::Catalog(kind) => self.load_catalog(kind, false, cx),
            Section::Raw => self.select_raw_section(cx),
            Section::Install => self.load_install(cx),
            Section::Zones => {
                self.error = Some("Zones (not migrated)".into());
                cx.notify();
            }
        }
    }
    pub(super) fn original_navigation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let legacy = matches!(self.active_build, Some(crate::sources::ActiveBuild::Mpq(_)));
        let sections = if legacy {
            MPQ.as_slice()
        } else {
            CASC.as_slice()
        };
        div()
            .id("original-navigation")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .flex()
            .items_center()
            .children(
                sections
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(index, section)| {
                        let label = self.t(section.label());
                        let color = if self.active_section() == section {
                            0x22b549
                        } else if section == Section::Zones {
                            0x6c757d
                        } else {
                            0xd5d6d7
                        };
                        div()
                            .id(("resource-nav", index))
                            .role(Role::Button)
                            .aria_label(label)
                            .w(px(45.))
                            .h(px(52.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .child(
                                svg()
                                    .data(section.icon())
                                    .w(px(22.))
                                    .h(px(22.))
                                    .text_color(rgb(color)),
                            )
                            .tooltip(move |_, cx| cx.new(|_| NavTooltip(label)).into())
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.select_section(section, cx)),
                            )
                    }),
            )
            .when(!legacy, |row| {
                row.child(
                    div()
                        .id("nav-extra")
                        .role(Role::Button)
                        .aria_label(self.t("More"))
                        .w(px(36.))
                        .h(px(52.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(
                            svg()
                                .data(include_bytes!("../../../src/fa-icons/line-columns.svg"))
                                .w(px(20.))
                                .h(px(20.))
                                .text_color(rgb(0xd5d6d7)),
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.nav_extra_open = !view.nav_extra_open;
                            cx.notify();
                        })),
                )
            })
    }
    pub(super) fn original_extra_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .gap_3()
            .px_4()
            .py_2()
            .bg(rgb(0x2c3136))
            .children(
                [Section::Raw, Section::Install]
                    .into_iter()
                    .enumerate()
                    .map(|(index, section)| {
                        div()
                            .id(("nav-extra-entry", index))
                            .role(Role::Button)
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .child(
                                svg()
                                    .data(section.icon())
                                    .w(px(20.))
                                    .h(px(20.))
                                    .text_color(rgb(0xd5d6d7)),
                            )
                            .child(self.t(section.label()))
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.select_section(section, cx)),
                            )
                    }),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn data_names_use_manifest_and_current_ids_with_listfile_fallback() {
        let list = Listfile::from_names([(12, "dbfilesclient/Legacy.dbc"), (13, "x.m2")]);
        let manifest = BTreeMap::from([
            (9, "Zebra".to_string()),
            (10, "Alpha".to_string()),
            (14, "Unavailable".to_string()),
        ]);
        let token = AtomicBool::new(false);
        let (ids, names) =
            data_directory(&[9, 10, 12, 13], Some(&list), &manifest, &token).unwrap();
        assert_eq!(ids, [10, 12, 9]);
        assert_eq!(names[&10], "DBFilesClient/Alpha.db2");
        assert!(!names.contains_key(&14));
        assert_eq!(
            data_directory(&[9, 10], None, &manifest, &token).unwrap().0,
            [10, 9]
        );
    }
    #[test]
    fn category_filters_only_current_ids_and_keeps_raw_unnamed_available() {
        let names=Listfile::parse("42;Creature/Test.M2\n43;Texture/test.blp\n44;World/group_001.wmo\n45;World/testlod1.wmo\n46;World/Test.wmo\n47;Zones/test.wdt\n", 16).unwrap();
        let ids = [42, 43, 44, 45, 46, 99];
        let cancel = AtomicBool::new(false);
        assert_eq!(
            category_ids(&ids, &names, Category::Models, &cancel).unwrap(),
            [42, 46]
        );
        assert_eq!(
            category_ids(&ids, &names, Category::Textures, &cancel).unwrap(),
            [43]
        );
        assert!(
            category_ids(&ids, &names, Category::Maps, &cancel)
                .unwrap()
                .is_empty()
        );
        cancel.store(true, Ordering::Relaxed);
        assert!(category_ids(&ids, &names, Category::Models, &cancel).is_err());
    }
}
