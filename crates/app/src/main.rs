mod assets;
mod catalog_ui;
mod character_ui;
mod data_grid;
mod data_ui;
mod font_ui;
mod group_ui;
mod i18n;
mod install_ui;
mod listfile_source;
mod map_catalog;
mod map_export;
mod map_minimap;
mod map_ui;
mod map_workspace;
mod media;
mod model_export;
mod model_preview;
mod model_ui;
mod pose;
mod preferences;
mod schema_source;
mod search_filter;
mod settings_ui;
mod sources;
mod support_ui;
mod tact_source;
mod text_ui;
mod texture_atlas_ui;
mod texture_ui;
mod ui_nav;
mod ui_source;
mod wmo_minimap;
mod wmo_ui;
mod zone_ui;

use assets::{Asset, ExportFormat, ExportOptions, Texture};
use model_export::ModelFormat;
use model_preview::ModelPreview;

use gpui::{
    App, Bounds, Context, FocusHandle, KeyBinding, KeyDownEvent, ObjectFit, PathPromptOptions,
    QuitMode, RenderImage, Role, TitlebarOptions, Window, WindowBounds, WindowOptions, actions,
    div, img, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use sources::{ActiveBuild, PRODUCTS, REGIONS};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::{BuildInfo, read_build_info};
use wow_export_storage::{
    build::LocalBuild,
    listfile::{Listfile, filter_ids},
    local::parse_key,
    mpq::MpqInstall,
    tact::TactKeys,
};

const PAGE_SIZE: usize = 80;
fn wide_workspace(width: gpui::Pixels) -> bool {
    width >= px(980.)
}
const LOCALES: [(u32, &str); 13] = [
    (0x2, "enUS"),
    (0x4, "koKR"),
    (0x10, "frFR"),
    (0x20, "deDE"),
    (0x40, "zhCN"),
    (0x80, "esES"),
    (0x100, "zhTW"),
    (0x200, "enGB"),
    (0x1000, "esMX"),
    (0x2000, "ruRU"),
    (0x4000, "ptBR"),
    (0x8000, "itIT"),
    (0x10000, "ptPT"),
];

actions!(wow_export, [OpenInstallation, CancelLoad]);

struct SourceView {
    focus: FocusHandle,
    prefs: preferences::Preferences,
    brand_logo: Option<Arc<RenderImage>>,
    support_page: Option<support_ui::SupportPage>,
    help_query: String,
    help_selected: usize,
    support_scroll_page: usize,
    search_focus: FocusHandle,
    data_focus: FocusHandle,
    font_focus: FocusHandle,
    registered_fonts: Vec<(String, Arc<Vec<u8>>)>,
    installation: Option<PathBuf>,
    builds: Vec<BuildInfo>,
    error: Option<String>,
    loading: bool,
    task: Option<gpui::Task<()>>,
    active_build: Option<ActiveBuild>,
    cancel_token: Option<Arc<AtomicBool>>,
    remote_visible: bool,
    resource_options_open: bool,
    compact_preview: bool,
    remote_product: &'static str,
    remote_region: &'static str,
    remote_summary: Option<String>,
    tact_keys: Option<Arc<TactKeys>>,
    locale: u32,
    resource_ids: Arc<Vec<u32>>,
    category: Option<ui_nav::Category>,
    category_ids: Option<Arc<Vec<u32>>>,
    data_names: Option<Arc<std::collections::BTreeMap<u32, String>>>,
    map_entries: Option<Arc<map_catalog::Directory>>,
    map_expansion: Option<u32>,
    zone_catalog: Option<Arc<Vec<wow_export_core::zone::Zone>>>,
    zone_area: Option<u32>,
    zone_selected: std::collections::BTreeMap<u32, u32>,
    zone_batch_webp: bool,
    zone_phase: Option<u32>,
    zone_preview: Option<zone_ui::ZonePreview>,
    zone_expansion: Option<u32>,
    zone_page: usize,
    zone_menu_open: bool,
    zone_options: wow_export_core::zone::Options,
    expansion_icons: Vec<Option<Arc<RenderImage>>>,
    nav_extra_open: bool,
    listfile: Option<Arc<Listfile>>,
    search_query: String,
    data_query: String,
    data_sql_ddl: bool,
    texture_export_format: ExportFormat,
    texture_menu_open: bool,
    model_export_format: Option<ModelFormat>,
    model_menu_open: bool,
    model_export_collision: bool,
    filtered_ids: Option<Vec<u32>>,
    page: usize,
    inspected: Option<Asset>,
    retired_images: Vec<Arc<RenderImage>>,
    media_temp: Vec<tempfile::TempPath>,
    export_status: Option<i18n::Notice>,
    selected: BTreeSet<u32>,
    batch_status: Option<i18n::Notice>,
    batch_running: bool,
    animation_playing: bool,
    animation_task: Option<gpui::Task<()>>,
    overwrite: bool,
    map_page: usize,
    map_zoom: u8,
    map_export_format: map_export::MapExport,
    map_menu_open: bool,
    map_include_m2: bool,
    map_include_wmo: bool,
    map_include_game_objects: bool,
    map_include_holes: bool,
    map_include_liquid: bool,
    group_page: usize,
    character_options: Vec<wow_export_core::customization::OptionGroup>,
    character_choices: std::collections::BTreeMap<usize, usize>,
    character_page: usize,
    player_items: Option<Arc<Vec<wow_export_core::customization::CharacterItem>>>,
    player_equipped:
        std::collections::BTreeMap<u32, wow_export_core::customization::CharacterItemSelection>,
    player_picker_slot: Option<u32>,
    player_picker_page: usize,
    player_picker_query: String,
    player_picker_focus: FocusHandle,
    npc_equipment_applied: bool,
    npc_slot_displays: std::collections::BTreeMap<u32, u32>,
    npc_slot_enabled: BTreeSet<u32>,
    catalog: Option<wow_export_core::catalog::Catalog>,
    catalog_page: usize,
    install_catalog: Option<Arc<install_ui::Catalog>>,
    install_selected: BTreeSet<u32>,
    install_page: usize,
    install_tag: Option<usize>,
    schema_dir: Option<PathBuf>,
    map_selected: BTreeSet<u32>,
}

impl SourceView {
    fn t<'a>(&self, text: &'a str) -> &'a str {
        self.prefs.language.text(text)
    }

    fn fmt(&self, message: &str, args: &[&dyn std::fmt::Display]) -> String {
        self.prefs.language.format(message, args)
    }

    fn set_ui_language(&mut self, language: i18n::Language, cx: &mut Context<Self>) {
        self.prefs.remember_language(language);
        cx.notify();
    }

    fn new(window: &mut Window, cx: &mut Context<Self>, smoke: bool) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let prefs = preferences::Preferences::load(!smoke);
        let schema_dir = prefs.schema_dir.clone();
        let (locale, texture_format, model_format) =
            (prefs.locale, prefs.texture_format, prefs.model_format);
        Self {
            focus,
            prefs,
            brand_logo: ui_source::brand_logo(),
            support_page: None,
            help_query: String::new(),
            help_selected: 0,
            support_scroll_page: 0,
            search_focus: cx.focus_handle(),
            data_focus: cx.focus_handle(),
            font_focus: cx.focus_handle(),
            registered_fonts: Vec::new(),
            installation: None,
            builds: Vec::new(),
            error: None,
            loading: false,
            task: None,
            active_build: None,
            cancel_token: None,
            remote_visible: false,
            resource_options_open: false,
            compact_preview: false,
            remote_product: "wow",
            remote_region: "us",
            remote_summary: None,
            tact_keys: None,
            locale,
            resource_ids: Arc::new(Vec::new()),
            category: None,
            category_ids: None,
            data_names: None,
            map_entries: None,
            map_expansion: None,
            zone_catalog: None,
            zone_area: None,
            zone_selected: Default::default(),
            zone_batch_webp: false,
            zone_phase: None,
            zone_preview: None,
            zone_expansion: None,
            zone_page: 0,
            zone_menu_open: false,
            zone_options: Default::default(),
            expansion_icons: map_catalog::icons(),
            nav_extra_open: false,
            listfile: None,
            search_query: String::new(),
            data_query: String::new(),
            data_sql_ddl: false,
            texture_export_format: texture_format,
            texture_menu_open: false,
            model_export_format: model_format,
            model_menu_open: false,
            model_export_collision: false,
            filtered_ids: None,
            page: 0,
            inspected: None,
            retired_images: Vec::new(),
            media_temp: Vec::new(),
            export_status: None,
            selected: BTreeSet::new(),
            batch_status: None,
            batch_running: false,
            animation_playing: false,
            animation_task: None,
            overwrite: false,
            map_page: 0,
            map_zoom: 1,
            map_export_format: map_export::MapExport::Scene,
            map_menu_open: false,
            map_include_m2: true,
            map_include_wmo: true,
            map_include_game_objects: false,
            map_include_holes: true,
            map_include_liquid: true,
            group_page: 0,
            character_options: Vec::new(),
            character_choices: Default::default(),
            character_page: 0,
            player_items: None,
            player_equipped: Default::default(),
            player_picker_slot: None,
            player_picker_page: 0,
            player_picker_query: String::new(),
            player_picker_focus: cx.focus_handle(),
            npc_equipment_applied: false,
            npc_slot_displays: Default::default(),
            npc_slot_enabled: Default::default(),
            catalog: None,
            catalog_page: 0,
            install_catalog: None,
            install_selected: BTreeSet::new(),
            install_page: 0,
            install_tag: None,
            schema_dir,
            map_selected: BTreeSet::new(),
        }
    }

    fn open_installation(&mut self, cx: &mut Context<Self>) {
        self.load_installation(None, cx);
    }

    fn load_installation(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.load_installation_kind(path, false, cx);
    }

    fn load_installation_kind(
        &mut self,
        path: Option<PathBuf>,
        force_legacy: bool,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        let receiver = path.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.t("Select World of Warcraft installation").into()),
            })
        });
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                    Ok(Ok(None)) => Ok(None),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(error) => Err(error.to_string()),
                },
                None => Ok(path),
            };
            let result = match picked {
                Ok(Some(path)) => {
                    let selected = path.clone();
                    cx.background_spawn(async move {
                        if !force_legacy && path.join(".build.info").is_file() {
                            read_build_info(&path)
                        } else {
                            wow_export_storage::mpq::discover(&path)?;
                            Ok(vec![BuildInfo {
                                product: "legacy-mpq".into(),
                                version: "Legacy MPQ (version unverified)".into(),
                                build_key: None,
                                cdn_key: None,
                            }])
                        }
                    })
                    .await
                    .map(|builds| Some((selected, builds)))
                    .map_err(|error| error.to_string())
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                match result {
                    Ok(Some((path, builds))) => {
                        view.prefs.remember_installation(&path);
                        view.installation = Some(path);
                        view.remote_summary = None;
                        view.remote_visible = false;
                        view.builds = builds;
                        view.active_build = None;
                        view.resource_ids = Arc::new(Vec::new());
                        view.reset_category();
                        view.listfile = None;
                        view.clear_filter();
                        view.page = 0;
                        view.clear_inspection();
                        view.selected.clear();
                        view.catalog = None;
                        view.catalog_page = 0;
                        view.clear_install();
                        view.batch_status = None;
                        view.error = None;
                    }
                    Ok(None) => {}
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn load_tact_keys(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let receiver = path.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(self.t("Import local TACT keys").into()),
            })
        });
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                    Ok(Ok(None)) => Ok(None),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(error) => Err(error.to_string()),
                },
                None => Ok(path),
            };
            let result = match picked {
                Ok(Some(path)) => {
                    cx.background_spawn(async move {
                        TactKeys::read(&path)
                            .map(|keys| Some((path, Arc::new(keys))))
                            .map_err(|error| error.to_string())
                    })
                    .await
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                match result {
                    Ok(Some((path, keys))) => {
                        view.prefs.remember_tact_keys(&path);
                        view.tact_keys = Some(keys);
                    }
                    Ok(None) => {}
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn load_build(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(path) = self.installation.clone() else {
            return;
        };
        let Some(info) = self.builds.get(index) else {
            return;
        };
        let legacy = info.product == "legacy-mpq";
        let listfile_path = self.prefs.listfile_path.clone();
        let listfile_cache = self.prefs.listfile_cache();
        let key = info.build_key.clone();
        if !legacy && key.is_none() {
            self.error = Some("Selected build has no Build Key in .build.info".into());
            cx.notify();
            return;
        }
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        let locale = self.locale;
        let preferred_keys = self.prefs.tact_keys_path.clone();
        let tact_cache = self.prefs.tact_cache();
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let keys = if legacy {
                        None
                    } else {
                        tact_source::load(
                            preferred_keys.as_deref(),
                            Some(&path),
                            tact_cache.as_deref(),
                            &token,
                        )
                        .map(Arc::new)
                        .map_err(|error| eprintln!("TACT metadata unavailable: {error}"))
                        .ok()
                    };
                    if token.load(Ordering::Relaxed) {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::Interrupted,
                            "Build loading cancelled",
                        ));
                    }
                    let (build, listfile) = if legacy {
                        let mpq = MpqInstall::open(&path, &token)?;
                        let listfile = Arc::new(Listfile::from_names(mpq.names()));
                        (
                            ActiveBuild::Mpq(Arc::new(std::sync::Mutex::new(mpq))),
                            Some(listfile),
                        )
                    } else {
                        let key = parse_key(
                            key.as_deref()
                                .ok_or_else(|| std::io::Error::other("missing build key"))?,
                        )?;
                        (
                            ActiveBuild::Local(Arc::new(LocalBuild::open_with_keys(
                                &path,
                                key,
                                4_000_000,
                                256 * 1024 * 1024,
                                keys.clone(),
                            )?)),
                            None,
                        )
                    };
                    let ids = build.file_ids(locale)?;
                    let listfile = if legacy {
                        listfile
                    } else {
                        listfile_source::load(
                            listfile_path.as_deref(),
                            Some(&path),
                            listfile_cache.as_deref(),
                            &token,
                        )
                        .map(Arc::new)
                        .map_err(|error| eprintln!("Automatic listfile unavailable: {error}"))
                        .ok()
                    };
                    Ok::<_, std::io::Error>((build, ids, listfile, keys))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok((build, ids, listfile, keys)) => {
                        view.tact_keys = keys;
                        view.listfile = listfile;
                        view.active_build = Some(build);
                        view.resource_ids = Arc::new(ids);
                        view.reset_category();
                        view.clear_filter();
                        view.page = 0;
                        view.clear_inspection();
                        view.selected.clear();
                        view.catalog = None;
                        view.catalog_page = 0;
                        view.clear_install();
                        view.batch_status = None;
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn load_remote(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let listfile_path = self.prefs.listfile_path.clone();
        let listfile_cache = self.prefs.listfile_cache();
        let product = self.remote_product;
        let region = self.remote_region;
        let preferred_keys = self.prefs.tact_keys_path.clone();
        let tact_cache = self.prefs.tact_cache();
        let locale = self.locale;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let keys = tact_source::load(
                        preferred_keys.as_deref(),
                        None,
                        tact_cache.as_deref(),
                        &token,
                    )
                    .map(Arc::new)
                    .map_err(|error| eprintln!("TACT metadata unavailable: {error}"))
                    .ok();
                    if token.load(Ordering::Relaxed) {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::Interrupted,
                            "Build loading cancelled",
                        ));
                    }
                    let (build, summary) =
                        ActiveBuild::remote(product, region, &token, keys.clone())?;
                    let ids = build.file_ids(locale)?;
                    let listfile = listfile_source::load(
                        listfile_path.as_deref(),
                        None,
                        listfile_cache.as_deref(),
                        &token,
                    )
                    .map(Arc::new)
                    .map_err(|error| eprintln!("Automatic listfile unavailable: {error}"))
                    .ok();
                    Ok::<_, std::io::Error>((build, summary, ids, listfile, keys))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok((build, summary, ids, listfile, keys)) => {
                        view.tact_keys = keys;
                        view.active_build = Some(build);
                        view.remote_summary = Some(summary);
                        view.installation = None;
                        view.builds.clear();
                        view.resource_ids = Arc::new(ids);
                        view.reset_category();
                        view.clear_filter();
                        view.clear_inspection();
                        view.selected.clear();
                        view.catalog = None;
                        view.catalog_page = 0;
                        view.clear_install();
                        view.batch_status = None;
                        view.listfile = listfile;
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn remote_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap_2()
            .child(div().id("remote-toggle").role(Role::Button).px_3().py_2().rounded_md()
                .bg(rgb(0x3c4147)).cursor_pointer()
                .on_click(cx.listener(|view, _, _, cx| {view.remote_visible = !view.remote_visible; cx.notify();}))
                .child(self.t(if self.remote_visible {"Hide CDN options"} else {"Remote Battle.net CDN"})))
            .when(self.remote_visible, |panel| panel
                .child(div().flex().flex_wrap().gap_1().children(REGIONS.into_iter().map(|region| {
                    div().id(region).role(Role::Button).px_2().py_1().rounded_md()
                        .bg(rgb(if self.remote_region == region {0x22b549} else {0x3c4147}))
                        .cursor_pointer().on_click(cx.listener(move |view, _, _, cx| {view.remote_region=region; cx.notify();}))
                        .child(region)
                })))
                .child(div().flex().flex_wrap().gap_1().children(PRODUCTS.into_iter().map(|(product,label)| {
                    div().id(product).role(Role::Button).px_2().py_1().rounded_md()
                        .bg(rgb(if self.remote_product == product {0x22b549} else {0x3c4147}))
                        .cursor_pointer().on_click(cx.listener(move |view, _, _, cx| {view.remote_product=product; cx.notify();}))
                        .child(self.t(label))
                })))
                .child(div().id("load-remote").role(Role::Button).px_3().py_2().rounded_md().bg(rgb(0x22b549))
                    .cursor_pointer().on_click(cx.listener(|view, _, _, cx| view.load_remote(cx)))
                    .child(self.t("Load selected CDN build")))
                .child(div().text_sm().text_color(rgb(0xb7b9be)).child(self.t("Downloads build metadata; game resources are requested only on inspection."))))
    }

    fn select_locale(&mut self, locale: u32, cx: &mut Context<Self>) {
        if self.loading || self.locale == locale {
            return;
        }
        let Some(build) = self.active_build.clone() else {
            self.locale = locale;
            self.prefs.remember_locale(locale);
            cx.notify();
            return;
        };
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let ids = cx
                .background_spawn(async move { build.file_ids(locale) })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                match ids {
                    Ok(ids) => {
                        view.locale = locale;
                        view.prefs.remember_locale(locale);
                        view.resource_ids = Arc::new(ids);
                        view.reset_category();
                        view.clear_filter();
                        view.clear_inspection();
                        view.selected.clear();
                        view.catalog = None;
                        view.catalog_page = 0;
                        view.clear_install();
                        view.batch_status = None;
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn inspect_resource(&mut self, id: u32, cx: &mut Context<Self>) {
        self.inspect_map_tile(id, None, cx);
    }

    fn inspect_map_tile(
        &mut self,
        id: u32,
        tile: Option<map_export::MapTile>,
        cx: &mut Context<Self>,
    ) {
        self.inspect_variant(id, tile, Vec::new(), None, None, cx);
    }

    fn inspect_variant(
        &mut self,
        id: u32,
        tile: Option<map_export::MapTile>,
        variants: Vec<u32>,
        character_selection: Option<(u32, Option<u32>)>,
        npc_identity: Option<(u32, u32)>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        let Some(build) = self.active_build.clone() else {
            return;
        };
        let (character_model, character_race_entry) = character_selection
            .map_or((None, None), |(model, race_entry)| {
                (Some(model), race_entry)
            });
        let (npc_display, npc_creature_id) = npc_identity
            .map_or((None, None), |(display, creature)| {
                (Some(display), Some(creature))
            });
        let locale = self.locale;
        let auto_data = self.category == Some(ui_nav::Category::Data);
        let auto_font = self.category == Some(ui_nav::Category::Fonts);
        let auto_map = self.category == Some(ui_nav::Category::Maps);
        let schema_dir = self.schema_directory();
        let schema_cache = self.prefs.schema_cache();
        let version = if self.builds.len() == 1 && self.builds[0].product != "legacy-mpq" {
            Some(self.builds[0].version.clone())
        } else {
            None
        };
        let listfile = self.listfile.clone();
        let resource_ids = self.resource_ids.clone();
        let data_names = self.data_names.clone();
        let map_entries = self.map_entries.clone();
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    build.read_file(id, locale, &token).and_then(|bytes| {
                        let name = data_names
                            .as_ref()
                            .and_then(|names| names.get(&id))
                            .map(String::as_str)
                            .or_else(|| {
                                map_entries
                                    .as_ref()
                                    .and_then(|entries| entries.get(&id))
                                    .map(|entry| entry.path.as_str())
                            })
                            .or_else(|| listfile.as_ref().and_then(|list| list.name(id)));
                        let mut asset = Asset::inspect(
                            id,
                            bytes,
                            name,
                            matches!(build, ActiveBuild::Mpq(_)),
                            &variants,
                            |name| build.resolve_name(name, listfile.as_deref()),
                            |child| build.read_file(child, locale, &token),
                        );
                        if let Some((map, _)) = asset.map.as_mut() {
                            map_export::fill_named_tiles(
                                map,
                                asset.display_name.as_deref(),
                                |name| build.resolve_name(name, listfile.as_deref()),
                            );
                        }
                        asset.map_tile = tile;
                        asset.character_model = character_model;
                        asset.character_race_entry = character_race_entry;
                        asset.npc_display = npc_display;
                        asset.npc_creature_id = npc_creature_id;
                        if let (Some(display), Some(model), Some(list)) =
                            (npc_display, character_model, listfile.as_ref())
                        {
                            let context = catalog_ui::TableContext {
                                build: &build,
                                list,
                                dir: schema_dir.as_deref(),
                                cache: schema_cache.as_deref(),
                                version: version.as_deref(),
                                locale,
                                cancel: &token,
                            };
                            if let Err(error) = character_ui::apply_npc_appearance(
                                &mut asset,
                                &context,
                                display,
                                model,
                                &resource_ids,
                            ) {
                                asset.preview_error =
                                    Some(format!("NPC appearance unavailable: {error}"));
                            }
                        }
                        if auto_font {
                            match font_ui::inspect(&asset.bytes) {
                                Ok(font) => asset.font = Some(font),
                                Err(error) => asset.preview_error = Some(error.to_string()),
                            }
                        }
                        let load_wmo_minimap = |bytes: &[u8]| {
                            listfile.as_ref().and_then(|list| {
                                wmo_minimap::load(
                                    bytes,
                                    &catalog_ui::TableContext {
                                        build: &build,
                                        list,
                                        dir: schema_dir.as_deref(),
                                        cache: schema_cache.as_deref(),
                                        version: version.as_deref(),
                                        locale,
                                        cancel: &token,
                                    },
                                )
                                .ok()
                                .flatten()
                            })
                        };
                        if asset.map.is_none()
                            && asset.model.is_some()
                            && asset.bytes.starts_with(b"REVM")
                        {
                            asset.wmo_minimap = load_wmo_minimap(&asset.bytes);
                        }
                        if let Some(global) = asset
                            .map
                            .as_ref()
                            .and_then(|(map, _)| map.global_wmo.as_ref())
                        {
                            let file = if let Some(name) = global.name.as_deref() {
                                build.resolve_name(name, listfile.as_deref())
                            } else {
                                (global.file_id != 0).then_some(global.file_id)
                            };
                            if let Some(file) = file {
                                let result = (|| {
                                    let bytes = build.read_file(file, locale, &token)?;
                                    let model = if matches!(build, ActiveBuild::Mpq(_)) {
                                        let name = global.name.as_deref().ok_or_else(|| {
                                            std::io::Error::other("global WMO name unavailable")
                                        })?;
                                        let (mesh, _) = wow_export_core::model::legacy_mesh(
                                            &bytes,
                                            name,
                                            |name| build.resolve_name(name, listfile.as_deref()),
                                            |id| build.read_file(id, locale, &token),
                                        )?;
                                        ModelPreview::with_textures(Arc::new(mesh), |id| {
                                            build.read_file(id, locale, &token)
                                        })
                                    } else {
                                        ModelPreview::load(&bytes, |id| {
                                            build.read_file(id, locale, &token)
                                        })?
                                    };
                                    let doodads = wmo_ui::WmoPreview::new(&bytes, &model)?;
                                    Ok::<_, std::io::Error>((
                                        model,
                                        doodads,
                                        load_wmo_minimap(&bytes),
                                    ))
                                })();
                                match result {
                                    Ok((model, doodads, minimap)) => {
                                        asset.global_wmo_id = Some(file);
                                        asset.ribbon = model_ui::texture_ribbon(&model);
                                        asset.model = Some(model);
                                        asset.wmo_doodads = doodads;
                                        asset.wmo_minimap = minimap;
                                    }
                                    Err(error) => {
                                        asset.preview_error =
                                            Some(format!("Global WMO unavailable: {error}"))
                                    }
                                }
                            } else {
                                asset.preview_error =
                                    Some("Global WMO resource unavailable".into());
                            }
                        }
                        if let (Some((map, _)), Some(map_id), Some(list)) = (
                            asset.map.as_ref(),
                            map_entries
                                .as_ref()
                                .and_then(|entries| entries.get(&id))
                                .and_then(|entry| entry.map_id),
                            listfile.as_ref(),
                        ) {
                            let context = catalog_ui::TableContext {
                                build: &build,
                                list,
                                dir: schema_dir.as_deref(),
                                cache: schema_cache.as_deref(),
                                version: version.as_deref(),
                                locale,
                                cancel: &token,
                            };
                            if let Ok(positions) = wow_export_core::encounters::world_positions(
                                map_id,
                                |table, fields| catalog_ui::read_table(&context, table, fields),
                            ) {
                                asset.encounter_markers = if let (Some(minimap), Some(global)) =
                                    (asset.wmo_minimap.as_ref(), map.global_wmo.as_ref())
                                {
                                    positions
                                        .iter()
                                        .filter_map(|p| {
                                            wow_export_core::encounters::wmo(
                                                p,
                                                &minimap.layout,
                                                global,
                                            )
                                        })
                                        .collect()
                                } else {
                                    positions
                                        .iter()
                                        .filter_map(wow_export_core::encounters::terrain)
                                        .collect()
                                };
                            }
                        }
                        if auto_map && let Some((map, _)) = asset.map.as_ref() {
                            let preview = map_minimap::load_batch(
                                &map.tiles,
                                asset.display_name.as_deref(),
                                None,
                                &token,
                                |id| build.read_file(id, locale, &token),
                                |path| build.resolve_name(path, listfile.as_deref()),
                            )?;
                            asset.minimap = Some(Arc::new(preview));
                        }
                        if auto_data {
                            data_ui::automatic_preview(
                                &mut asset,
                                version.as_deref(),
                                schema_dir.as_deref(),
                                schema_cache.as_deref(),
                                &token,
                            );
                        }
                        if token.load(Ordering::Relaxed) {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::Interrupted,
                                "Inspection cancelled",
                            ));
                        }
                        Ok(asset)
                    })
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(mut asset) => {
                        let same_map = view.inspected.as_ref().is_some_and(|current| {
                            asset.map_tile.is_some_and(|tile| tile.map_id == current.id)
                                || current.map_tile.is_some_and(|tile| tile.map_id == asset.id)
                        });
                        let retained_minimap = if same_map {
                            view.inspected.as_ref().and_then(|a| a.minimap.clone())
                        } else {
                            None
                        };
                        let retained = same_map
                            .then(|| (view.map_selected.clone(), view.map_page, view.map_zoom));
                        view.clear_inspection();
                        if let Some(preview) = retained_minimap {
                            asset.minimap = Some(preview);
                        }
                        if let Some((selected, page, zoom)) = retained {
                            view.map_selected = selected;
                            view.map_page = page;
                            view.map_zoom = zoom;
                        }
                        if auto_font {
                            view.register_font(&mut asset, cx);
                        }
                        let auto_character = asset.npc_display.is_none()
                            && asset.character_model.is_some()
                            && asset.model.is_some();
                        let auto_equipment = asset.npc_display.is_some()
                            && asset.character_model.is_some()
                            && asset.model.is_some();
                        view.inspected = Some(asset);
                        view.compact_preview = true;
                        if auto_equipment {
                            view.toggle_npc_equipment(cx);
                        } else if auto_character {
                            view.load_character_options(cx);
                        }
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn clear_inspection(&mut self) {
        self.data_query.clear();
        self.texture_menu_open = false;
        self.model_menu_open = false;
        self.compact_preview = false;
        self.stop_animation();
        self.map_page = 0;
        self.map_zoom = 1;
        self.map_menu_open = false;
        self.group_page = 0;
        self.character_options.clear();
        self.character_choices.clear();
        self.character_page = 0;
        self.player_items = None;
        self.player_equipped.clear();
        self.player_picker_slot = None;
        self.player_picker_page = 0;
        self.player_picker_query.clear();
        self.npc_equipment_applied = false;
        self.npc_slot_displays.clear();
        self.npc_slot_enabled.clear();
        self.map_selected.clear();
        if let Some(asset) = self.inspected.take() {
            if let Some((_, image)) = asset.map {
                self.retired_images.push(image);
            }
            if let Some(minimap) = asset.minimap {
                self.retired_images.push(minimap.image.clone());
            }
            if let Some(minimap) = asset.wmo_minimap {
                self.retired_images.push(minimap.image.clone());
            }
            if let Some(texture) = asset.texture {
                self.retired_images.push(texture.image);
            }
            if let Some(model) = asset.model {
                self.retired_images.push(model.image);
            }
            self.retired_images
                .extend(asset.ribbon.into_iter().map(|(_, image)| image));
            if let Some((_, texture)) = asset.ribbon_texture {
                self.retired_images.push(texture.image);
            }
        }
        self.export_status = None;
    }

    fn change_texture(&mut self, level: usize, mask: u8, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let bytes = asset.bytes.clone();
        let id = asset.id;
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { Texture::decode(&bytes, level, mask) })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                if let Some(asset) = view.inspected.as_mut().filter(|asset| asset.id == id) {
                    match result {
                        Ok(texture) => {
                            if let Some(old) = asset.texture.replace(texture) {
                                view.retired_images.push(old.image);
                            }
                            asset.preview_error = None;
                        }
                        Err(error) => asset.preview_error = Some(error.to_string()),
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn stop_animation(&mut self) {
        self.animation_playing = false;
        self.animation_task = None;
    }

    fn change_model(&mut self, yaw: i32, zoom: f32, cx: &mut Context<Self>) {
        let pose = self
            .inspected
            .as_ref()
            .and_then(|asset| asset.model.as_ref())
            .and_then(|model| model.pose);
        self.render_model(yaw, zoom, pose, cx);
    }

    fn preview_pose(&mut self, pose: Option<(usize, u32)>, cx: &mut Context<Self>) {
        let Some(model) = self
            .inspected
            .as_ref()
            .and_then(|asset| asset.model.as_ref())
        else {
            return;
        };
        self.render_model(model.yaw, model.zoom, pose, cx);
    }

    fn next_clip(&mut self, cx: &mut Context<Self>) {
        let Some(model) = self
            .inspected
            .as_ref()
            .and_then(|asset| asset.model.as_ref())
        else {
            return;
        };
        let clips: Vec<_> = model
            .mesh
            .rig
            .clips
            .iter()
            .enumerate()
            .filter(|(_, clip)| !clip.channels.is_empty())
            .map(|(i, _)| i)
            .collect();
        if clips.is_empty() {
            return;
        }
        let next = model
            .pose
            .and_then(|(index, _)| clips.iter().position(|&i| i == index))
            .map_or(0, |index| (index + 1) % clips.len());
        self.preview_pose(Some((clips[next], 0)), cx);
    }

    fn load_preview_tracks(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = &self.inspected else {
            return;
        };
        let Some(model) = &asset.model else {
            return;
        };
        if model.mesh.rig.pending_count() == 0 {
            return;
        }
        let Some(build) = self.active_build.clone() else {
            return;
        };
        let (id, locale, yaw, zoom) = (asset.id, self.locale, model.yaw, model.zoom);
        let mesh = model.mesh.clone();
        let textures = model.textures.clone();
        let hidden = model.hidden.clone();
        let options = model.options;
        self.stop_animation();
        self.loading = true;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let (model, missing) = cx
                .background_spawn(async move {
                    let mut mesh = (*mesh).clone();
                    let missing = mesh
                        .rig
                        .resolve_external(|id| build.read_file(id, locale, &token));
                    mesh.rig.unsupported_tracks += missing;
                    let pose = mesh
                        .rig
                        .clips
                        .iter()
                        .position(|clip| !clip.channels.is_empty())
                        .map(|index| (index, 0));
                    (
                        ModelPreview::at_pose(
                            Arc::new(mesh),
                            textures,
                            hidden,
                            yaw,
                            zoom,
                            pose,
                            options,
                        ),
                        missing,
                    )
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                if let Some(asset) = view.inspected.as_mut().filter(|asset| asset.id == id) {
                    if let Some(old) = asset.model.replace(model) {
                        view.retired_images.push(old.image);
                    }
                    if missing > 0 {
                        asset.preview_error =
                            Some(format!("{missing} external animation tracks unavailable"));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn toggle_animation(&mut self, cx: &mut Context<Self>) {
        if self.animation_playing {
            self.stop_animation();
            cx.notify();
            return;
        }
        if self.loading {
            return;
        }
        let Some(asset) = &self.inspected else {
            return;
        };
        let Some(model) = &asset.model else {
            return;
        };
        let Some((clip, time)) = model.pose.or_else(|| {
            model
                .mesh
                .rig
                .clips
                .iter()
                .position(|clip| !clip.channels.is_empty())
                .map(|index| (index, 0))
        }) else {
            return;
        };
        let duration = model.mesh.rig.clips[clip].duration_ms.max(1);
        let (yaw, zoom, id, mesh) = (model.yaw, model.zoom, asset.id, model.mesh.clone());
        let textures = model.textures.clone();
        let hidden = model.hidden.clone();
        let options = model.options;
        self.animation_playing = true;
        cx.notify();
        self.animation_task = Some(cx.spawn(async move |this, cx| {
            let start = std::time::Instant::now();
            loop {
                let time = ((u64::from(time) + start.elapsed().as_millis() as u64)
                    % u64::from(duration)) as u32;
                let mesh = mesh.clone();
                let textures = textures.clone();
                let hidden = hidden.clone();
                let model = cx
                    .background_spawn(async move {
                        ModelPreview::at_pose(
                            mesh,
                            textures,
                            hidden,
                            yaw,
                            zoom,
                            Some((clip, time)),
                            options,
                        )
                    })
                    .await;
                let active = this
                    .update(cx, |view, cx| {
                        if !view.animation_playing || view.loading {
                            view.animation_playing = false;
                            cx.notify();
                            return false;
                        }
                        let Some(asset) = view.inspected.as_mut().filter(|asset| asset.id == id)
                        else {
                            view.animation_playing = false;
                            return false;
                        };
                        if let Some(old) = asset.model.replace(model) {
                            view.retired_images.push(old.image);
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
            }
        }));
    }

    fn render_model(
        &mut self,
        yaw: i32,
        zoom: f32,
        pose: Option<(usize, u32)>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        let Some(asset) = &self.inspected else {
            return;
        };
        let Some(model) = &asset.model else {
            return;
        };
        let mesh = model.mesh.clone();
        let textures = model.textures.clone();
        let hidden = model.hidden.clone();
        let options = model.options;
        let id = asset.id;
        self.stop_animation();
        self.loading = true;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let model = cx
                .background_spawn(async move {
                    ModelPreview::at_pose(mesh, textures, hidden, yaw, zoom, pose, options)
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                if let Some(asset) = view.inspected.as_mut().filter(|asset| asset.id == id)
                    && let Some(old) = asset.model.replace(model)
                {
                    view.retired_images.push(old.image);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn export_model(
        &mut self,
        format: ModelFormat,
        directory: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        let Some(asset) = &self.inspected else {
            return;
        };
        let Some(model) = &asset.model else {
            return;
        };
        let Some(build) = self.active_build.clone() else {
            return;
        };
        let split = format == ModelFormat::Obj
            && self.prefs.split_wmo_groups
            && (asset.bytes.starts_with(b"REVM") || asset.global_wmo_id.is_some());
        if split
            && asset.global_wmo_id.is_none()
            && asset
                .wmo_doodads
                .as_ref()
                .is_some_and(|wmo| !wmo.selected.is_empty())
        {
            self.export_wmo_scene(directory, cx);
            return;
        }
        let mesh = if split {
            asset
                .wmo_doodads
                .as_ref()
                .map_or_else(|| model.mesh.clone(), |wmo| wmo.base.clone())
        } else {
            model.mesh.clone()
        };
        let generated = asset.generated_textures.clone();
        let hidden = model.hidden.clone();
        if mesh
            .primitives
            .iter()
            .enumerate()
            .all(|(i, _)| hidden.contains(&i))
        {
            self.error = Some("Select at least one model group to export".into());
            cx.notify();
            return;
        }
        let id = asset
            .character_source
            .as_ref()
            .map_or(asset.global_wmo_id.unwrap_or(asset.id), |(id, _)| *id);
        let locale = self.locale;
        let model_options = self.prefs.model_options;
        let pose = (model_options.apply_pose
            && matches!(format, ModelFormat::Obj | ModelFormat::Stl)
            && (asset.bytes.starts_with(b"MD20") || asset.bytes.starts_with(b"MD21")))
        .then_some(model.pose)
        .flatten();
        let collision_requested = self.model_export_collision
            && matches!(format, ModelFormat::Obj | ModelFormat::Stl)
            && (asset.bytes.starts_with(b"MD21") || asset.bytes.starts_with(b"MD20"));
        let overwrite = self.overwrite;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        let directory = directory.or_else(|| self.prefs.configured_export_directory());
        let receiver = directory.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.t("Select model export directory").into()),
            })
        });
        self.loading = true;
        self.export_status = None;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                    Ok(Ok(None)) => Ok(None),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(error) => Err(error.to_string()),
                },
                None => Ok(directory),
            };
            let result = match picked {
                Ok(Some(path)) => {
                    cx.background_spawn(async move {
                        let mut mesh = model_preview::selected_mesh(mesh, &hidden);
                        if let Some((clip,time))=pose {
                            pose::bake_pose(Arc::make_mut(&mut mesh),clip,time).ok_or_else(|| "Current animation pose cannot be applied; disable Apply pose to export bind geometry".to_owned())?;
                        }
                        let collision=if collision_requested{wow_export_core::model::m2_collision_mesh(&build.read_file(id,locale,&token).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?}else{None};
                        if collision.is_some()&&!overwrite&&path.join(format!("file_{id}.phys.obj")).exists(){return Err("Collision file already exists".into());}
                        let read=|id|if let Some(texture)=generated.get(&id){Ok((*texture.bytes).clone())}else{build.read_file(id,locale,&token)};
                        let report=if split{model_export::export_wmo_groups(&path,id,&mesh,model_options,overwrite,&token,read)}else{model_export::export_model(&path,id,&mesh,format,model_options,overwrite,&token,read)}.map_err(|error|error.to_string())?;
                        let collision=collision.as_ref().map(|mesh|model_export::export_collision(&path,id,mesh,overwrite,&token)).transpose().map_err(|e|e.to_string())?;
                        Ok(Some((report,collision)))
                    })
                    .await
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(Some((report,collision))) => {
                        if report.split_groups>0{
                            view.export_status=Some(i18n::Notice::new("Exported {0} WMO groups | Directory: {1} | Missing textures: {2}",&[&report.split_groups,&report.path.parent().unwrap_or_else(||std::path::Path::new(".")).display(),&report.missing_textures]));
                        }else{
                        view.export_status = Some(i18n::Notice::new(if collision.is_some() {"Exported {0} and collision OBJ | Missing textures: {1} | Missing/unsupported animation tracks: {2}"} else if collision_requested {"Exported {0} | Collision mesh unavailable | Missing textures: {1} | Missing/unsupported animation tracks: {2}"} else {"Exported {0} | Missing textures: {1} | Missing/unsupported animation tracks: {2}"}, &[&report.path.display(), &report.missing_textures, &report.missing_animation_tracks]))
                        }
                    }
                    Ok(None) => {}
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn model_controls(
        &self,
        model: &ModelPreview,
        cx: &mut Context<Self>,
        show_export: bool,
    ) -> impl IntoElement {
        let (yaw, zoom) = (model.yaw, model.zoom);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .when(model.mesh.primitives.len() > 1, |panel| {
                panel.child(self.group_controls(model, cx))
            })
            .child(div().text_sm().child(self.fmt(
                "{0} joints | {1} clips{2}",
                &[
                    &model.mesh.rig.bones.len(),
                    &model.mesh.rig.clips.len(),
                    &model.pose.map_or(String::new(), |(index, time)| {
                        self.fmt(
                            " | Clip {0} @ {1} ms",
                            &[&model.mesh.rig.clips[index].id, &time],
                        )
                    }),
                ],
            )))
            .when(!model.mesh.rig.clips.is_empty(), |panel| {
                panel.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            div()
                                .id("animation-next")
                                .role(Role::Button)
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(0x3c4147))
                                .cursor_pointer()
                                .on_click(cx.listener(|view, _, _, cx| view.next_clip(cx)))
                                .child(self.t("Next clip")),
                        )
                        .child(
                            div()
                                .id("animation-play")
                                .role(Role::Button)
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(0x22b549))
                                .cursor_pointer()
                                .on_click(cx.listener(|view, _, _, cx| view.toggle_animation(cx)))
                                .child(self.t(if self.animation_playing {
                                    "Pause"
                                } else {
                                    "Play"
                                })),
                        )
                        .child(
                            div()
                                .id("animation-bind")
                                .role(Role::Button)
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(0x3c4147))
                                .cursor_pointer()
                                .on_click(cx.listener(|view, _, _, cx| view.preview_pose(None, cx)))
                                .child(self.t("Bind pose")),
                        )
                        .when(model.mesh.rig.pending_count() > 0, |row| {
                            row.child(
                                div()
                                    .id("animation-load")
                                    .role(Role::Button)
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(0x22b549))
                                    .cursor_pointer()
                                    .on_click(
                                        cx.listener(|view, _, _, cx| view.load_preview_tracks(cx)),
                                    )
                                    .child(self.t("Load AFID tracks")),
                            )
                        }),
                )
            })
            .child(div().text_sm().child(self.fmt(
                "Static mesh | {0} vertices | {1} triangles | {2} groups{3}",
                &[
                    &model.mesh.vertices.len(),
                    &model.mesh.triangle_count(),
                    &model.mesh.primitives.len(),
                    &if model.limited {
                        self.t(" | Bounded preview")
                    } else {
                        ""
                    },
                ],
            )))
            .child(
                div().flex().flex_wrap().gap_1().children(
                    [
                        ("Rotate -", yaw - 15, zoom),
                        ("Rotate +", yaw + 15, zoom),
                        ("Zoom -", yaw, zoom / 1.25),
                        ("Zoom +", yaw, zoom * 1.25),
                        ("Reset", 0, 1.),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (label, yaw, zoom))| {
                        div()
                            .id(("model-camera", i))
                            .role(Role::Button)
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(0x3c4147))
                            .cursor_pointer()
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.change_model(yaw.rem_euclid(360), zoom, cx)
                            }))
                            .child(self.t(label))
                    }),
                ),
            )
            .when(show_export, |p| {
                p.child(self.model_export_option_controls(Some(ModelFormat::Glb), true, cx))
                    .child(
                        div().flex().flex_wrap().gap_1().children(
                            [
                                (ModelFormat::Obj, "OBJ/MTL"),
                                (ModelFormat::Gltf, "glTF"),
                                (ModelFormat::Glb, "GLB"),
                                (ModelFormat::Stl, "STL"),
                            ]
                            .into_iter()
                            .enumerate()
                            .map(|(i, (format, label))| {
                                div()
                                    .id(("model-export", i))
                                    .role(Role::Button)
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(0x22b549))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.export_model(format, None, cx)
                                    }))
                                    .child(self.t(label))
                            }),
                        ),
                    )
            })
    }

    fn export_asset(
        &mut self,
        format: ExportFormat,
        path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.export_asset_impl(format, path, false, cx);
    }

    fn export_model_raw(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.export_asset_impl(ExportFormat::Raw, path, true, cx);
    }

    fn export_asset_impl(
        &mut self,
        format: ExportFormat,
        path: Option<PathBuf>,
        model_raw: bool,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let (level, mask) = asset
            .texture
            .as_ref()
            .map_or((0, 15), |texture| (texture.level, texture.mask));
        if matches!(format, ExportFormat::Png | ExportFormat::Webp) && asset.texture.is_none() {
            return;
        }
        let bytes = asset.bytes.clone();
        let schema = asset.schema.clone();
        let name = asset
            .display_name
            .as_deref()
            .or_else(|| self.resource_name(asset.id));
        let root_name = self.resource_name(asset.id).or(name).map(str::to_owned);
        let raw_options = self.prefs.raw_model_options;
        let raw_wmo = model_raw
            && bytes.starts_with(b"REVM")
            && raw_options.wmo_enabled(self.prefs.model_options.textures);
        let raw_bundle = model_raw
            && ((bytes.starts_with(b"MD21") && raw_options.enabled())
                || (bytes.starts_with(b"MD20")
                    && (self.prefs.model_options.textures
                        || (bytes.get(4..8) == Some(&264u32.to_le_bytes())
                            && (raw_options.skins || raw_options.animations)))))
            || raw_wmo;
        let list = self.listfile.clone();
        let build = self.active_build.clone();
        if raw_bundle && build.is_none() {
            return;
        }
        let (id, locale, textures) = (asset.id, self.locale, self.prefs.model_options.textures);
        let suggested = format.filename(
            asset.id,
            name.or(
                if model_raw && matches!(bytes.get(..4), Some(b"MD21" | b"MD20")) {
                    Some("model.m2")
                } else if model_raw && bytes.starts_with(b"REVM") {
                    Some("model.wmo")
                } else {
                    None
                },
            ),
        );
        let options = ExportOptions {
            format,
            level,
            mask,
            overwrite: self.overwrite,
        };
        let receiver = path.is_none().then(|| {
            let directory = self.prefs.export_directory();
            cx.prompt_for_new_path(&directory, Some(&suggested))
        });
        self.loading = true;
        self.error = None;
        self.export_status = None;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(path)) => Ok(path),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(error) => Err(error.to_string()),
                },
                None => Ok(path),
            };
            let result = match picked {
                Ok(Some(path)) => {
                    cx.background_spawn(async move {
                        if raw_bundle && let Some(build) = build {
                            return model_export::export_raw_model(
                                &path,
                                id,
                                &bytes,
                                raw_options,
                                textures,
                                options.overwrite,
                                &token,
                                |id| build.read_file(id, locale, &token),
                                |name| build.resolve_name(name, list.as_deref()),
                                root_name.as_deref(),
                                |id| list.as_ref().and_then(|l| l.name(id)).map(str::to_owned),
                            )
                            .map(|(count, missing)| {
                                Some(i18n::Notice::new(
                                    "Exported {0} | Raw dependencies: {1} | Missing: {2}",
                                    &[&path.display(), &count, &missing],
                                ))
                            })
                            .map_err(|error| error.to_string());
                        }
                        let result = if format == ExportFormat::Csv
                            && let Some(schema) = schema
                        {
                            assets::write_atomic(&path, options.overwrite, &token, |file| {
                                let mut writer = std::io::BufWriter::new(file);
                                if bytes.starts_with(b"WDBC") {
                                    schema.write_dbc_csv(
                                        &wow_export_core::table_data::Dbc::parse(&bytes)?,
                                        &mut writer,
                                    )?;
                                } else {
                                    wow_export_core::wdc::Wdc::parse(&bytes)?
                                        .write_typed_csv(&schema, &mut writer)?;
                                }
                                std::io::Write::flush(&mut writer)
                            })
                        } else {
                            assets::export(&path, &bytes, options, &token)
                        };
                        result
                            .map(|()| Some(i18n::Notice::new("Exported {0}", &[&path.display()])))
                            .map_err(|error| error.to_string())
                    })
                    .await
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(Some(notice)) => view.export_status = Some(notice),
                    Ok(None) => {}
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn export_batch(
        &mut self,
        format: ExportFormat,
        directory: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.loading || self.selected.is_empty() {
            return;
        }
        let Some(build) = self.active_build.clone() else {
            return;
        };
        let items = self
            .selected
            .iter()
            .map(|&id| {
                let name = self.resource_name(id);
                (id, format.filename(id, name))
            })
            .collect();
        let options = ExportOptions {
            format,
            level: 0,
            mask: 15,
            overwrite: self.overwrite,
        };
        let directory = directory.or_else(|| self.prefs.configured_export_directory());
        let receiver = directory.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.t("Select export directory").into()),
            })
        });
        let locale = self.locale;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.batch_running = true;
        self.error = None;
        self.batch_status = Some("Exporting selected resources...".into());
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                    Ok(Ok(None)) => Ok(None),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(error) => Err(error.to_string()),
                },
                None => Ok(directory),
            };
            let result = match picked {
                Ok(Some(path)) => Ok(Some(
                    cx.background_spawn(async move {
                        assets::batch(&path, items, options, &token, |id| {
                            build.read_file(id, locale, &token)
                        })
                    })
                    .await,
                )),
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                view.batch_running = false;
                view.cancel_token = None;
                match result {
                    Ok(Some(report)) => {
                        view.selected = report.retry.into_iter().collect();
                        view.batch_status = Some(i18n::Notice::new(
                            "Exported {0} | Failed {1} | Cancelled {2}{3}",
                            &[
                                &report.written,
                                &report.failed,
                                &report.cancelled,
                                &report
                                    .first_failure
                                    .map_or(String::new(), |error| format!(" | {error}")),
                            ],
                        ));
                    }
                    Ok(None) => {
                        view.batch_status = Some("No directory selected; nothing exported".into())
                    }
                    Err(error) => {
                        view.batch_status = None;
                        view.error = Some(error);
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn batch_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap_1().child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .child(div().text_sm().child(format!(
                    "{}: {}",
                    self.t("Selected"),
                    self.selected.len()
                )))
                .child(
                    div()
                        .id("select-page")
                        .role(Role::Button)
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(0x3c4147))
                        .cursor_pointer()
                        .on_click(cx.listener(|view, _, _, cx| {
                            if view.loading {
                                return;
                            }
                            let page = view
                                .display_ids()
                                .iter()
                                .skip(view.page * PAGE_SIZE)
                                .take(PAGE_SIZE)
                                .copied()
                                .collect::<Vec<_>>();
                            view.selected.extend(page);
                            cx.notify();
                        }))
                        .child(self.t("Select page")),
                )
                .child(
                    div()
                        .id("clear-selection")
                        .role(Role::Button)
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(0x3c4147))
                        .cursor_pointer()
                        .on_click(cx.listener(|view, _, _, cx| {
                            if !view.loading {
                                view.selected.clear();
                                view.catalog = None;
                                view.catalog_page = 0;
                                view.clear_install();
                                cx.notify();
                            }
                        }))
                        .child(self.t("Clear selection")),
                )
                .children(
                    [
                        (ExportFormat::Raw, "Batch RAW"),
                        (ExportFormat::Png, "Batch PNG"),
                        (ExportFormat::Webp, "Batch WebP"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (format, label))| {
                        div()
                            .id(("batch-format", i))
                            .role(Role::Button)
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(if self.selected.is_empty() {
                                0x3c4147
                            } else {
                                0x22b549
                            }))
                            .cursor_pointer()
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.export_batch(format, None, cx)
                            }))
                            .child(self.t(label))
                    }),
                )
                .child(
                    div()
                        .id("overwrite")
                        .role(Role::Button)
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(if self.overwrite { 0x9d4827 } else { 0x3c4147 }))
                        .cursor_pointer()
                        .on_click(cx.listener(|view, _, _, cx| {
                            if !view.loading {
                                view.overwrite = !view.overwrite;
                                cx.notify();
                            }
                        }))
                        .child(self.t(if self.overwrite {
                            "Overwrite ON"
                        } else {
                            "No overwrite"
                        })),
                ),
        )
    }

    fn return_to_installations(&mut self, cx: &mut Context<Self>) {
        self.support_page = None;
        if self.loading {
            return;
        }
        self.return_to_builds(cx);
        self.installation = None;
        self.builds.clear();
        self.listfile = None;
        self.remote_visible = false;
        cx.notify();
    }

    fn return_to_builds(&mut self, cx: &mut Context<Self>) {
        if self.batch_running {
            self.cancel(cx);
            return;
        }
        self.selected.clear();
        self.catalog = None;
        self.catalog_page = 0;
        self.clear_install();
        self.batch_status = None;
        self.cancel(cx);
        self.active_build = None;
        self.remote_summary = None;
        self.resource_ids = Arc::new(Vec::new());
        self.reset_category();
        self.clear_filter();
        self.clear_inspection();
        self.error = None;
        self.page = 0;
        cx.notify();
    }

    fn resource_name(&self, id: u32) -> Option<&str> {
        self.data_names
            .as_ref()
            .and_then(|names| names.get(&id))
            .map(String::as_str)
            .or_else(|| {
                self.map_entries
                    .as_ref()
                    .and_then(|entries| entries.get(&id))
                    .map(|entry| entry.path.as_str())
            })
            .or_else(|| self.listfile.as_ref().and_then(|list| list.name(id)))
    }

    fn resource_label(&self, id: u32) -> &str {
        if let Some(entry) = self.map_entries.as_ref().and_then(|e| e.get(&id)) {
            return &entry.label;
        }
        let name = self.resource_name(id).unwrap_or(self.t("Unnamed"));
        if self.data_names.is_some() {
            name.rsplit('/')
                .next()
                .and_then(|n| n.rsplit_once('.').map(|(stem, _)| stem))
                .unwrap_or(name)
        } else {
            name
        }
    }

    fn display_ids(&self) -> &[u32] {
        self.filtered_ids
            .as_deref()
            .or_else(|| self.category_ids.as_ref().map(|ids| ids.as_slice()))
            .unwrap_or(self.resource_ids.as_slice())
    }

    fn clear_filter(&mut self) {
        self.zone_page = 0;
        self.search_query.clear();
        self.filtered_ids = None;
        self.page = 0;
    }

    fn retry_automatic_listfile(&mut self, cx: &mut Context<Self>) {
        if self.loading || matches!(self.active_build, None | Some(ActiveBuild::Mpq(_))) {
            return;
        }
        let preferred = self.prefs.listfile_path.clone();
        let install = self.installation.clone();
        let cache = self.prefs.listfile_cache();
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    listfile_source::load(
                        preferred.as_deref(),
                        install.as_deref(),
                        cache.as_deref(),
                        &token,
                    )
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(list) => {
                        view.listfile = Some(Arc::new(list));
                        view.reset_category();
                        view.clear_filter();
                    }
                    Err(error) => {
                        view.error = Some(format!(
                            "{}: {error}",
                            view.t("Automatic listfile unavailable; import manually")
                        ))
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn load_listfile(&mut self, path: Option<PathBuf>, binary: bool, cx: &mut Context<Self>) {
        if matches!(self.active_build, Some(ActiveBuild::Mpq(_))) {
            self.error = Some("MPQ uses its own named file catalog".into());
            cx.notify();
            return;
        }
        if self.loading {
            return;
        }
        let receiver = path.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: !binary,
                directories: binary,
                multiple: false,
                prompt: Some(
                    self.t(if binary {
                        "Open binary listfile folder"
                    } else {
                        "Open FileDataID;path text listfile"
                    })
                    .into(),
                ),
            })
        });
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                    Ok(Ok(None)) => Ok(None),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(error) => Err(error.to_string()),
                },
                None => Ok(path),
            };
            let result = match picked {
                Ok(Some(path)) => {
                    cx.background_spawn(async move {
                        Listfile::read(&path, 256 * 1024 * 1024, 4_000_000)
                            .map(|listfile| Some((path, Arc::new(listfile))))
                            .map_err(|error| error.to_string())
                    })
                    .await
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                match result {
                    Ok(Some((path, listfile))) => {
                        view.prefs.remember_listfile(&path);
                        view.listfile = Some(listfile);
                        view.select_raw_section(cx);
                    }
                    Ok(None) => {}
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn toggle_resource_regex(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.prefs.remember_regex_filters(!self.prefs.regex_filters);
        self.apply_filter(cx);
        cx.notify();
    }
    fn apply_filter(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if self.catalog.is_some() || self.install_catalog.is_some() {
            self.catalog_page = 0;
            self.install_page = 0;
            cx.notify();
            return;
        }
        if self.zone_catalog.is_some() {
            self.zone_page = 0;
            cx.notify();
            return;
        }
        if self.search_query.trim().is_empty() {
            self.clear_filter();
            cx.notify();
            return;
        }
        let ids = self
            .category_ids
            .clone()
            .unwrap_or_else(|| self.resource_ids.clone());
        let listfile = self.listfile.clone();
        let data_names = self.data_names.clone();
        let map_entries = self.map_entries.clone();
        let query = self.search_query.clone();
        let regex = self.prefs.regex_filters;
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let filtered = cx
                .background_spawn(async move {
                    if let Some(entries) = map_entries.as_ref() {
                        return map_catalog::filter(entries, &ids, &query, regex);
                    }
                    let mapped = data_names.as_ref().map(|names| {
                        Listfile::from_names(names.iter().map(|(&id, name)| (id, name.as_str())))
                    });
                    let list = mapped.as_ref().or(listfile.as_deref());
                    let matcher = search_filter::Matcher::new(query.trim(), regex);
                    if matcher.is_regex() {
                        ids.iter()
                            .copied()
                            .filter(|&id| {
                                matcher.matches_id(id)
                                    || list
                                        .and_then(|l| l.name(id))
                                        .is_some_and(|name| matcher.matches(name))
                            })
                            .collect()
                    } else {
                        filter_ids(&ids, list, &query)
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.filtered_ids = Some(filtered);
                view.page = 0;
                cx.notify();
            })
            .ok();
        }));
    }

    fn search_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" => {
                self.apply_filter(cx);
                return;
            }
            "escape" => {
                window.focus(&self.focus, cx);
                return;
            }
            "backspace" => {
                self.search_query.pop();
            }
            "v" if event.keystroke.modifiers.control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.append_search(&text);
                }
            }
            _ if event.keystroke.modifiers.control => {}
            _ => {
                if let Some(text) = &event.keystroke.key_char {
                    self.append_search(text);
                }
            }
        }
        cx.notify();
    }

    fn append_search(&mut self, text: &str) {
        let remaining = 256usize.saturating_sub(self.search_query.chars().count());
        self.search_query.extend(
            text.chars()
                .filter(|character| !character.is_control())
                .take(remaining),
        );
    }

    fn asset_panel(&self, asset: &Asset, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id: &'static str,
                      label: &'static str,
                      format: ExportFormat,
                      cx: &mut Context<Self>| {
            div()
                .id(id)
                .role(Role::Button)
                .px_2()
                .py_1()
                .rounded_md()
                .bg(rgb(0x22b549))
                .cursor_pointer()
                .on_click(cx.listener(move |view, _, _, cx| view.export_asset(format, None, cx)))
                .child(self.t(label))
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .rounded_md()
            .bg(rgb(0x3c4147))
            .when_some(asset.model.as_ref(), |panel, model| {
                panel.child(
                    img(model.image.clone())
                        .w_full()
                        .h(px(256.))
                        .object_fit(ObjectFit::Contain)
                        .bg(rgb(0x111820)),
                )
            })
            .when_some(asset.texture.as_ref(), |panel, texture| {
                panel.child(
                    img(texture.image.clone())
                        .w_full()
                        .h(px(256.))
                        .object_fit(ObjectFit::Contain)
                        .bg(rgb(0x111820)),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_sm().text_color(rgb(0x7dc9a2)).child(self.fmt(
                        "{0} {1} - {2} decoded bytes",
                        &[
                            &self.t(if matches!(self.active_build, Some(ActiveBuild::Mpq(_))) {
                                "MPQ catalog index"
                            } else if asset.id == 0 {
                                "Install catalog index"
                            } else {
                                "Verified FileDataID"
                            }),
                            &asset.id,
                            &asset.bytes.len(),
                        ],
                    )))
                    .when_some(asset.display_name.as_ref(), |panel, name| {
                        panel.child(name.clone())
                    })
                    .when_some(asset.preview_error.as_ref(), |panel, error| {
                        panel.child(
                            div()
                                .text_sm()
                                .text_color(rgb(0xefab85))
                                .child(self.t(error).to_owned()),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(button("export-raw", "Export RAW", ExportFormat::Raw, cx))
                            .when_some(media::kind(&asset.bytes), |row, (kind, _)| {
                                row.child(div().text_sm().child(self.t(kind))).when(
                                    matches!(
                                        self.active_build,
                                        Some(ActiveBuild::Local(_) | ActiveBuild::Mpq(_))
                                    ),
                                    |row| {
                                        row.child(
                                            div()
                                                .id("open-media")
                                                .role(Role::Button)
                                                .px_2()
                                                .py_1()
                                                .rounded_md()
                                                .bg(rgb(0x22b549))
                                                .cursor_pointer()
                                                .child(self.t("Open with Windows viewer"))
                                                .on_click(cx.listener(|view, _, _, cx| {
                                                    view.open_media(cx)
                                                })),
                                        )
                                    },
                                )
                            })
                            .when(
                                asset.bytes.starts_with(b"WDBC")
                                    || matches!(
                                        asset.bytes.get(..4),
                                        Some(b"WDC2" | b"WDC3" | b"WDC4" | b"WDC5" | b"1SLC")
                                    ),
                                |row| {
                                    row.child(
                                        div()
                                            .id("import-dbd")
                                            .role(Role::Button)
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(0x22b549))
                                            .cursor_pointer()
                                            .child(self.t("Import DBD"))
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.import_dbd(None, cx)
                                            })),
                                    )
                                },
                            )
                            .when(asset.data.as_ref().is_some_and(|data| data.csv), |row| {
                                row.child(button("export-csv", "CSV", ExportFormat::Csv, cx))
                            })
                            .when(asset.data.as_ref().is_some_and(|data| data.text), |row| {
                                row.child(
                                    div()
                                        .id("copy-text")
                                        .role(Role::Button)
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(0x22b549))
                                        .cursor_pointer()
                                        .child(self.t("Copy text"))
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            if let Some(asset) = view.inspected.as_ref()
                                                && let Ok(text) = std::str::from_utf8(&asset.bytes)
                                            {
                                                cx.write_to_clipboard(
                                                    gpui::ClipboardItem::new_string(
                                                        text.to_string(),
                                                    ),
                                                );
                                            }
                                        })),
                                )
                            })
                            .when(asset.texture.is_some(), |row| {
                                row.child(button("export-png", "PNG", ExportFormat::Png, cx))
                                    .child(button(
                                        "export-webp",
                                        "WebP lossless",
                                        ExportFormat::Webp,
                                        cx,
                                    ))
                            }),
                    )
                    .when_some(asset.data.as_ref(), |panel, data| {
                        if self.category == Some(ui_nav::Category::Data)
                            && let (Some(schema), Some(page)) =
                                (asset.schema.as_ref(), data.table.as_ref())
                        {
                            panel.child(self.data_grid(schema, page, cx))
                        } else {
                            panel.child(
                                div()
                                    .text_sm()
                                    .max_h(px(180.))
                                    .overflow_hidden()
                                    .child(data.content.clone()),
                            )
                        }
                    })
                    .when_some(asset.model.as_ref(), |panel, model| {
                        panel
                            .child(self.model_controls(model, cx, true))
                            .when_some(asset.wmo_doodads.as_ref(), |panel, doodads| {
                                panel.child(self.wmo_controls(doodads, cx))
                            })
                            .when(
                                asset.character_model.is_some() && asset.npc_display.is_none(),
                                |panel| {
                                    panel
                                        .child(self.character_controls(cx))
                                        .child(self.player_equipment_controls(cx))
                                },
                            )
                            .when(asset.npc_display.is_some(), |panel| {
                                panel.child(self.npc_equipment_controls(cx))
                            })
                    })
                    .when_some(asset.texture.as_ref(), |panel, texture| {
                        let (level, mask, mips) = (texture.level, texture.mask, texture.mips);
                        panel
                            .child(div().text_sm().child(format!(
                                "{} x {} | Mip {} / {}",
                                texture.width,
                                texture.height,
                                level + 1,
                                mips
                            )))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id("mip-prev")
                                            .role(Role::Button)
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(0x3c4147))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                if level > 0 {
                                                    view.change_texture(level - 1, mask, cx);
                                                }
                                            }))
                                            .child(self.t("Mip -")),
                                    )
                                    .child(
                                        div()
                                            .id("mip-next")
                                            .role(Role::Button)
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(0x3c4147))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                if level + 1 < mips {
                                                    view.change_texture(level + 1, mask, cx);
                                                }
                                            }))
                                            .child(self.t("Mip +")),
                                    )
                                    .children(
                                        [(1u8, "R"), (2, "G"), (4, "B"), (8, "A")].into_iter().map(
                                            |(bit, name)| {
                                                div()
                                                    .id(("channel", bit as usize))
                                                    .role(Role::Button)
                                                    .px_2()
                                                    .py_1()
                                                    .rounded_md()
                                                    .bg(rgb(if mask & bit != 0 {
                                                        0x22b549
                                                    } else {
                                                        0x3c4147
                                                    }))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |view, _, _, cx| {
                                                        view.change_texture(level, mask ^ bit, cx)
                                                    }))
                                                    .child(name)
                                            },
                                        ),
                                    ),
                            )
                    })
                    .when_some(self.export_status.as_ref(), |panel, status| {
                        panel.child(
                            div()
                                .text_sm()
                                .text_color(rgb(0x7dc9a2))
                                .child(status.render(self.prefs.language)),
                        )
                    }),
            )
    }

    fn select_workspace_pane(&mut self, preview: bool, cx: &mut Context<Self>) {
        self.compact_preview = preview;
        cx.notify();
    }

    fn resource_panel(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pages = self.display_ids().len().div_ceil(PAGE_SIZE).max(1);
        let wide = wide_workspace(window.viewport_size().width);
        let raw_view = self.catalog.is_none() && self.install_catalog.is_none();
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .id("back-builds")
                                    .role(Role::Button)
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0x3c4147))
                                    .cursor_pointer()
                                    .on_click(
                                        cx.listener(|view, _, _, cx| view.return_to_builds(cx)),
                                    )
                                    .child(self.t("Back to sources")),
                            )
                            .child(format!(
                                "{} / {} {}",
                                self.display_ids().len(),
                                self.resource_ids.len(),
                                if matches!(self.active_build, Some(ActiveBuild::Mpq(_))) {
                                    self.t("MPQ files")
                                } else {
                                    "FileDataIDs"
                                }
                            )),
                    )
                    .child(
                        div()
                            .id("resource-options")
                            .role(Role::Button)
                            .cursor_pointer()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x3c4147))
                            .child(self.t(if self.resource_options_open {
                                "Hide data options"
                            } else {
                                "Data options"
                            }))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.resource_options_open = !view.resource_options_open;
                                cx.notify();
                            })),
                    )
                    .when(
                        !matches!(self.active_build, Some(ActiveBuild::Mpq(_))),
                        |row| {
                            row.child(div().text_sm().text_color(rgb(0xb7b9be)).child(
                                self.listfile.as_ref().map_or_else(
                                    || self.t("No names loaded").to_owned(),
                                    |list| self.fmt("Listfile: {0} names", &[&list.count()]),
                                ),
                            ))
                            .when(self.listfile.is_none(), |row| {
                                row.child(
                                    div()
                                        .id("retry-listfile")
                                        .role(Role::Button)
                                        .cursor_pointer()
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(0x3c4147))
                                        .child(self.t("Load Listfile automatically"))
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            view.retry_automatic_listfile(cx)
                                        })),
                                )
                            })
                        },
                    ),
            )
            .when(self.resource_options_open, |panel| {
                panel.child(
                    div()
                        .id("resource-options-scroll")
                        .max_h(px(150.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(0x2c3136))
                        .when(self.active_build.is_some(), |p| {
                            p.child(
                                div()
                                    .id("choose-dbd-folder")
                                    .role(Role::Button)
                                    .cursor_pointer()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(0x3c4147))
                                    .child(self.t("Choose local DBD folder"))
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.choose_schema_directory(cx)
                                    })),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_1()
                                .child(self.t("Game data locale"))
                                .children(LOCALES.into_iter().map(|(mask, name)| {
                                    div()
                                        .id(("locale", mask as usize))
                                        .role(Role::Button)
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(if self.locale == mask {
                                            0x22b549
                                        } else {
                                            0x3c4147
                                        }))
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.select_locale(mask, cx)
                                        }))
                                        .child(name)
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .id("import-listfile")
                                        .role(Role::Button)
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(0x22b549))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            view.load_listfile(None, false, cx)
                                        }))
                                        .child(self.t("Text listfile")),
                                )
                                .child(
                                    div()
                                        .id("import-binary-listfile")
                                        .role(Role::Button)
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(0x22b549))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            view.load_listfile(None, true, cx)
                                        }))
                                        .child(self.t("Binary folder")),
                                )
                                .child(div().text_sm().text_color(rgb(0xb7b9be)).child(
                                    self.listfile.as_ref().map_or_else(
                                        || self.t("No names loaded").to_owned(),
                                        |listfile| {
                                            self.fmt(
                                                "{0} names · {1} skipped",
                                                &[&listfile.count(), &listfile.skipped()],
                                            )
                                        },
                                    ),
                                )),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id("resource-search")
                            .role(Role::TextInput)
                            .aria_label(self.t(if self.zone_catalog.is_some(){"Filter zones by ID or name"}else{"Filter by FileDataID or path"}))
                            .track_focus(&self.search_focus)
                            .flex_1()
                            .min_w_0()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(if self.search_focus.is_focused(window) {
                                0x57afe2
                            } else {
                                0x6c757d
                            }))
                            .bg(rgb(0x3c4147))
                            .on_click(cx.listener(|view, _, window, cx| {
                                window.focus(&view.search_focus, cx)
                            }))
                            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                                view.search_key(event, window, cx)
                            }))
                            .child(if self.search_query.is_empty() {
                                self.t("Type/paste ID or path, press Enter").to_owned()
                            } else {
                                self.search_query.clone()
                            }),
                    )
                    .child(
                        div()
                            .id("resource-regex")
                            .role(Role::Button).px_2().py_2().rounded_md()
                            .bg(rgb(if self.prefs.regex_filters{0x22b549}else{0x3c4147}))
                            .child(self.t(if self.prefs.regex_filters{"☑ Regex"}else{"☐ Regex"}))
                            .on_click(cx.listener(|view,_,_,cx|view.toggle_resource_regex(cx))),
                    )
                    .child(
                        div().id("search-apply")
                            .role(Role::Button)
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x22b549))
                            .cursor_pointer()
                            .on_click(cx.listener(|view, _, _, cx| view.apply_filter(cx)))
                            .child(self.t("Search")),
                    )
                    .child(
                        div()
                            .id("search-clear")
                            .role(Role::Button)
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x3c4147))
                            .cursor_pointer()
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.clear_filter();
                                cx.notify();
                            }))
                            .child(self.t("Clear")),
                    ),
            )
            .when(!wide, |panel| {
                panel.child(
                    div().flex().gap_2().children(
                        [(false, "Resources"), (true, "Preview and export")]
                            .into_iter()
                            .enumerate()
                            .map(|(index, (preview, label))| {
                                div()
                                    .flex_1()
                                    .id(("workspace-pane", index))
                                    .role(Role::Button)
                                    .cursor_pointer()
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(if self.compact_preview == preview {
                                        0x22b549
                                    } else {
                                        0x3c4147
                                    }))
                                    .child(self.t(label))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.select_workspace_pane(preview, cx)
                                    }))
                            }),
                    ),
                )
            })
            .when(self.zone_catalog.is_none(), |panel|panel.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .gap_3()
                    .when(wide, |row| row.flex_row())
                    .when(wide || !self.compact_preview, |row| {
                        row.child(
                            div()
                                .flex_1()
                                .when(wide && self.data_names.is_some(), |p|p.flex_none().w(window.viewport_size().width*0.23))
                                .when(wide && (matches!(self.category,Some(ui_nav::Category::Models|ui_nav::Category::Maps))||self.catalog.is_some()),|p|p.flex_none().w(window.viewport_size().width*0.33))
                                .min_h_0()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .p_3()
                                .rounded_md()
                                .bg(rgb(0x343a40))
                                .child(div().text_lg().child(self.t(self.resource_section_label())))
                                .when(self.map_entries.is_some(),|p|p.child(self.map_expansion_buttons(cx)))
                                .when(raw_view, |panel| {
                                    panel
                                        .child(self.batch_panel(cx))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .id("previous-page")
                                                        .role(Role::Button)
                                                        .px_2()
                                                        .py_1()
                                                        .rounded_md()
                                                        .bg(rgb(0x3c4147))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|view, _, _, cx| {
                                                            view.page = view.page.saturating_sub(1);
                                                            cx.notify();
                                                        }))
                                                        .child(self.t("Previous")),
                                                )
                                                .child(format!(
                                                    "{} {} / {pages}",
                                                    self.t("Page"),
                                                    self.page + 1
                                                ))
                                                .child(
                                                    div()
                                                        .id("next-page")
                                                        .role(Role::Button)
                                                        .px_2()
                                                        .py_1()
                                                        .rounded_md()
                                                        .bg(rgb(0x3c4147))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|view, _, _, cx| {
                                                            if view.page + 1
                                                                < view
                                                                    .display_ids()
                                                                    .len()
                                                                    .div_ceil(PAGE_SIZE)
                                                            {
                                                                view.page += 1;
                                                            }
                                                            cx.notify();
                                                        }))
                                                        .child(self.t("Next")),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("resource-list")
                                                .flex_1()
                                                .min_h_0()
                                                .overflow_y_scroll()
                                                .flex()
                                                .flex_col()
                                                .gap_1()
                                                .children(
                                                    self.display_ids()
                                                        .iter()
                                                        .skip(self.page * PAGE_SIZE)
                                                        .take(PAGE_SIZE)
                                                        .copied()
                                                        .map(|id| {
                                                            div()
                                                            .id(("resource", id as usize))
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .role(Role::Button)
                                                            .py_1()
                                                            .px_3()
                                                            .rounded_md()
                                                            .bg(rgb(
                                                                if self
                                                                    .inspected
                                                                    .as_ref()
                                                                    .is_some_and(|a| a.id == id)
                                                                {
                                                                    0x2c563d
                                                                } else {
                                                                    0x3c4147
                                                                },
                                                            ))
                                                            .hover(|style| style.bg(rgb(0x22b549)))
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(
                                                                move |view, _, _, cx| {
                                                                    view.inspect_resource(id, cx)
                                                                },
                                                            ))
                                                            .child(
                                                                div()
                                                                    .id((
                                                                        "select-resource",
                                                                        id as usize,
                                                                    ))
                                                                    .role(Role::Button)
                                                                    .px_2()
                                                                    .py_1()
                                                                    .rounded_md()
                                                                    .bg(rgb(
                                                                        if self
                                                                            .selected
                                                                            .contains(&id)
                                                                        {
                                                                            0x22b549
                                                                        } else {
                                                                            0x3c4147
                                                                        },
                                                                    ))
                                                                    .cursor_pointer()
                                                                    .on_click(cx.listener(
                                                                        move |view, _, _, cx| {
                                                                            cx.stop_propagation();
                                                                            if view.loading {
                                                                                return;
                                                                            }
                                                                            if !view
                                                                                .selected
                                                                                .remove(&id)
                                                                            {
                                                                                view.selected
                                                                                    .insert(id);
                                                                            }
                                                                            cx.notify();
                                                                        },
                                                                    ))
                                                                    .child(
                                                                        if self
                                                                            .selected
                                                                            .contains(&id)
                                                                        {
                                                                            "[x]"
                                                                        } else {
                                                                            "[ ]"
                                                                        },
                                                                    ),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .truncate()
                                                                    .child(
                                                                        self.resource_label(id).to_owned(),
                                                                    ),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .text_sm()
                                                                    .text_color(rgb(0xb7b9be))
                                                                    .child(format!("#{id}")),
                                                            )
                                                        }),
                                                ),
                                        )
                                })
                                .when(!raw_view, |panel| {
                                    panel.child(
                                        div()
                                            .id("catalog-scroll")
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_y_scroll()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .when(self.catalog.is_some(), |p| {
                                                p.child(self.catalog_controls(cx))
                                            })
                                            .when(self.install_catalog.is_some(), |p| {
                                                p.child(self.install_controls(cx))
                                            }),
                                    )
                                }),
                        )
                    })
                    .when(wide || self.compact_preview, |row| {
                        row.child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .p_3()
                                .rounded_md()
                                .bg(rgb(0x343a40))
                                .child(div().text_lg().child(self.t("Preview and export")))
                                .child(
                                    div()
                                        .id("inspector-scroll")
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .when_some(self.inspected.as_ref(), |panel, asset| {
                                            if self.category==Some(ui_nav::Category::Textures) && let Some(texture)=asset.texture.as_ref(){panel.child(self.texture_panel(asset,texture,window,cx))}else if self.category==Some(ui_nav::Category::Text){panel.child(self.text_panel(asset,window,cx))}else if self.category==Some(ui_nav::Category::Fonts){panel.child(self.font_panel(asset,window,cx))}else if self.category==Some(ui_nav::Category::Maps)&&(asset.map.is_some()||asset.terrain.is_some()){panel.child(self.map_workspace(asset,window,cx))}else if (self.category==Some(ui_nav::Category::Models)||self.catalog.is_some()) && let Some(model)=asset.model.as_ref(){panel.child(self.model_panel(asset,model,window,cx))}else{panel.child(self.asset_panel(asset,cx)).when(asset.map.is_some()||asset.terrain.is_some(),|panel|panel.child(self.map_controls(asset,cx,false)))}
                                        })
                                        .when(self.inspected.is_none(), |panel| {
                                            panel.child(
                                                div()
                                                    .flex_1()
                                                    .min_h_0()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_sm()
                                                    .text_color(rgb(0xb7b9be))
                                                    .child(self.t(
                                                        "Select a resource to preview and export.",
                                                    )),
                                            )
                                        }),
                                ),
                        )
                    }),
            ))
            .when(self.zone_catalog.is_some(),|p|p.child(self.zone_workspace(window,cx)))
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.stop_animation();
        if self.batch_running {
            if let Some(token) = &self.cancel_token {
                token.store(true, Ordering::Relaxed);
            }
            self.batch_status = Some("Cancelling after current resource...".into());
            cx.notify();
            return;
        }
        if let Some(token) = self.cancel_token.take() {
            token.store(true, Ordering::Relaxed);
        }
        // Dropping the foreground task stops stale results from updating the view.
        self.task = None;
        self.loading = false;
        cx.notify();
    }
}

impl Render for SourceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.retired_images.drain(..) {
            let _ = window.drop_image(image);
        }
        let status = if self.loading {
            "Reading source or resource metadata…"
        } else if matches!(self.active_build, Some(ActiveBuild::Mpq(_))) {
            "MPQ resource catalog loaded"
        } else if self.active_build.is_some() {
            "CASC resource catalog loaded"
        } else if self.installation.is_some() {
            "Build metadata loaded — Choose a build to read archives"
        } else {
            "Select an installation to begin"
        };
        div()
            .id("source-view")
            .role(Role::Application)
            .aria_label("wow.export")
            .track_focus(&self.focus)
            .on_action(cx.listener(|view, _: &OpenInstallation, _, cx| view.open_installation(cx)))
            .on_action(cx.listener(|view, _: &CancelLoad, _, cx| view.cancel(cx)))
            .size_full()
            .font_family("Segoe UI")
            .flex()
            .flex_col()
            .bg(rgb(0x343a40))
            .text_color(rgb(0xd5d6d7))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_4()
                    .min_h(px(53.))
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(0x6c757d))
                    .bg(rgb(0x2c3136))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(self.original_brand(cx))
                            .child(self.support_buttons(cx)),
                    )
                    .when(
                        self.active_build.is_some() && self.support_page.is_none(),
                        |p| p.child(self.original_navigation(cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0xb7b9be))
                                    .child(self.t("Language")),
                            )
                            .child(div().flex().flex_wrap().gap_1().children(
                                i18n::Language::ALL.into_iter().enumerate().map(
                                    |(index, language)| {
                                        div()
                                            .id(("ui-language", index))
                                            .role(Role::Button)
                                            .aria_label(language.name())
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(if self.prefs.language == language {
                                                0x22b549
                                            } else {
                                                0x3c4147
                                            }))
                                            .cursor_pointer()
                                            .child(language.name())
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                view.set_ui_language(language, cx);
                                            }))
                                    },
                                ),
                            ))
                            .when(self.loading, |row| {
                                row.child(
                                    div()
                                        .id("cancel")
                                        .role(Role::Button)
                                        .aria_label(self.t("Cancel loading"))
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(0x3c4147))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|view, _, _, cx| view.cancel(cx)))
                                        .child(self.t("Cancel")),
                                )
                            }),
                    ),
            )
            .when(
                self.nav_extra_open && self.active_build.is_some(),
                |panel| panel.child(self.original_extra_menu(cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_1()
                    .text_sm()
                    .bg(rgb(0x343a40))
                    .text_color(rgb(0xb7b9be))
                    .child(self.t(status))
                    .when_some(self.remote_summary.as_ref(), |panel, summary| {
                        panel.child(summary.clone())
                    })
                    .when_some(self.batch_status.as_ref(), |panel, status| {
                        panel.child(
                            div()
                                .text_color(rgb(0x7dc9a2))
                                .child(status.render(self.prefs.language)),
                        )
                    }),
            )
            .when_some(self.error.as_ref(), |panel, error| {
                panel.child(
                    div()
                        .px_4()
                        .py_2()
                        .bg(rgb(0x47282d))
                        .child(self.t(error).to_owned()),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .p_3()
                    .when_some(
                        self.support_page
                            .filter(|p| *p != support_ui::SupportPage::Settings),
                        |panel, page| panel.child(self.support_panel(page, window, cx)),
                    )
                    .when(
                        self.support_page == Some(support_ui::SupportPage::Settings),
                        |panel| panel.child(self.settings_panel(cx)),
                    )
                    .when(
                        self.support_page.is_none() && self.active_build.is_none(),
                        |panel| panel.child(self.original_source_panel(cx)),
                    )
                    .when(
                        self.support_page.is_none() && self.active_build.is_some(),
                        |panel| panel.child(self.resource_panel(window, cx)),
                    ),
            )
            .child(self.original_footer(cx))
    }
}

#[derive(Clone, Copy)]
enum SmokeOutput {
    Model,
    Map,
    Catalog,
    Install,
    Zone,
}
fn verify_source(
    window: &mut Window,
    cx: &mut Context<SourceView>,
    verify_build: bool,
    verify_texture: bool,
    preview_smoke: Option<ui_nav::Category>,
    verify_animation: bool,
    output_mode: Option<(SmokeOutput, PathBuf)>,
) {
    cx.spawn_in(window, async move |this, cx| {
        let (model_output,map_output,catalog_output,install_output,zone_output)=match output_mode{
            Some((SmokeOutput::Model,p))=>(Some(p),None,None,None,None),
            Some((SmokeOutput::Map,p))=>(None,Some(p),None,None,None),
            Some((SmokeOutput::Catalog,p))=>(None,None,Some(p),None,None),
            Some((SmokeOutput::Install,p))=>(None,None,None,Some(p),None),
            Some((SmokeOutput::Zone,p))=>(None,None,None,None,Some(p)),
            None=>(None,None,None,None,None),
        };
        let mut zone_step=0;
        let mut zone_overlay_step=0;
        let mut language_step=0;
        let mut support_step=0;
        let mut source_restore=None;
        let mut source_roundtrip=false;
        let mut layout_step=0;
        let mut navigation_step=0;
        let mut catalog_step=0;
        let mut collision_step=0;
        let mut install_step=0;
        let mut started_build = false;
        let mut started_inspect = false;
        let mut attempted_listfile = false;
        let mut attempted_search = false;
        let mut texture_step = 0;
        let mut atlas_step = 0;
        let verify_text=preview_smoke==Some(ui_nav::Category::Text);
        let verify_font=preview_smoke==Some(ui_nav::Category::Fonts);
        let mut font_step=0;
        let font_output=verify_font.then(|| tempfile::tempdir().expect("font smoke output"));
        let mut text_step = 0;
        let text_output=verify_text.then(|| tempfile::tempdir().expect("text smoke output"));
        let mut model_step = 0;
        let mut ribbon_step=0;
        let mut style_step=0;
        let mut map_step = 0;
        let mut raw_map_step = 0;
        let mut quality_step = 0;
        let mut alpha_map_step = 0;
        let mut shaded_step=0;
        let mut split_step=0;
        let mut minimap_step=0;
        let mut map_directory_step=0;
        let mut game_object_step=0;
        let mut map_options_step=0;
        let mut mpq_step=0;
        let mut animation_step=0;
        let output = verify_texture.then(|| tempfile::tempdir().expect("smoke output directory"));
        for _ in 0..if map_output.is_some() || model_output.is_some() || catalog_output.is_some() || install_output.is_some() || zone_output.is_some() {120} else {30} {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(1))
                .await;
            match this.update_in(cx, |view, window, _cx| {
                if view.loading {
                    return false;
                }
                if let Some(path)=source_restore.take() {
                    assert!(view.builds.is_empty() && view.installation.is_none());
                    view.load_installation(Some(path),_cx);
                    source_roundtrip=true;
                    return false;
                }
                if view.error.is_some() || view.builds.is_empty() || view.installation.is_none() {
                    eprintln!("SOURCE SMOKE FAIL: {:?}", view.error);
                    std::process::exit(1);
                }
                if language_step < 2 {
                    let locale = view.locale;
                    if language_step == 0 {
                        view.set_ui_language(i18n::Language::Chinese, _cx);
                        assert_eq!(view.t("Language"), "界面语言");
                    } else {
                        view.set_ui_language(i18n::Language::English, _cx);
                        assert_eq!(view.t("Language"), "Language");
                        println!("I18N SMOKE PASS: live language switch and unchanged game locale");
                    }
                    assert_eq!(view.locale, locale);
                    language_step += 1;
                    return false;
                }
                if verify_build && support_step<4 {
                    match support_step {
                        0=>{view.open_support(support_ui::SupportPage::Help,_cx);assert!(view.support_page.is_some());view.help_query="KB007".into();view.help_selected=7;_cx.notify();},
                        1=>{assert_eq!(support_ui::matching_articles(&view.help_query),[7]);view.open_support(support_ui::SupportPage::Changes,_cx);},
                        2=>{view.open_support(support_ui::SupportPage::Settings,_cx);view.select_locale(0x40,_cx);assert_eq!(view.prefs.locale,0x40);assert_eq!(view.locale,0x40);},
                        _=>{assert_eq!(view.support_page,Some(support_ui::SupportPage::Settings));assert!(!view.overwrite&&!view.data_sql_ddl);view.select_locale(2,_cx);view.close_support(_cx);assert!(view.support_page.is_none());assert!(view.installation.is_some());println!("SUPPORT SMOKE PASS: original KB search, changelog, settings game locale and return without source reset");}
                    }
                    support_step+=1;return false;
                }
                if !verify_build && !source_roundtrip {
                    source_restore=view.installation.clone();
                    view.return_to_installations(_cx);
                    return false;
                }
                if verify_build {
                    if !started_build {
                        started_build = true;
                        view.load_build(0, _cx);
                        return false;
                    }
                    if view.active_build.is_none() || view.resource_ids.is_empty() {
                        eprintln!("BUILD SMOKE FAIL: {:?}", view.error);
                        std::process::exit(1);
                    }
                    if !attempted_listfile {
                        attempted_listfile = true;
                        if view.installation.as_ref().is_some_and(|p|p.join("tact-keys.txt").is_file()) { assert!(view.tact_keys.as_ref().is_some_and(|keys|keys.count()>0));println!("AUTO TACT SMOKE PASS: local keyring loaded with build"); }
                        if let Some(path) = view.installation.as_ref().and_then(|path| {
                            let binary = path.join("listfile-binary");
                            let text = path.join("listfile.csv");
                            if binary.is_dir() {
                                Some(binary)
                            } else if text.is_file() {
                                Some(text)
                            } else {
                                None
                            }
                        }) {
                            let binary = path.is_dir();
                            assert!(view.listfile.is_some(), "local CASC listfile should load automatically");
                            if binary { assert!(path.is_dir()); }
                            println!("AUTO LISTFILE SMOKE PASS: local fixture names loaded with source");
                        }
                    }
                    if let Some(path)=zone_output.as_ref(){
                        if view.installation.as_ref().is_some_and(|p|p.join("zone-batch.fixture").is_file()){
                            match zone_step {
                                0=>view.load_zones(_cx),
                                1=>{assert_eq!(view.zone_catalog.as_ref().unwrap().len(),2);view.toggle_zone_selection(100,_cx);view.toggle_zone_selection(101,_cx);assert_eq!(view.zone_selected.len(),2);view.search_query="100".into();view.apply_filter(_cx);assert_eq!(view.filtered_zones().len(),1);assert_eq!(view.zone_selected.len(),2);view.select_zone(100,Some(7),_cx);},
                                2=>{assert_eq!(view.zone_selected.get(&100),Some(&7));assert_eq!(view.zone_selected.get(&101),Some(&0));view.set_zone_options(wow_export_core::zone::Options{base:false,overlays:false},_cx);},
                                3=>{assert!(view.zone_preview.as_ref().unwrap().source.pixels().all(|p|p.0==[0,0,0,0]));let dir=path.join("png");std::fs::create_dir(&dir).unwrap();view.prefs.remember_export_directory(&dir).unwrap();view.zone_batch_webp=false;view.export_selected_zones(None,_cx);},
                                4=>{let a=image::open(path.join("png/Zone_100_Valley_Test_Phase7.png")).unwrap().into_rgba8();let b=image::open(path.join("png/Zone_101_Harbor_Coast.png")).unwrap().into_rgba8();assert_eq!(a.get_pixel(0,0).0,[4,137,114,254]);assert_eq!(a.get_pixel(1,0).0,[230,20,10,255]);assert_eq!(b.get_pixel(0,0).0,[230,20,10,255]);assert_eq!(b.get_pixel(1,0).0,[4,137,114,254]);view.prefs.reset_export_directory();let dir=path.join("webp");std::fs::create_dir(&dir).unwrap();view.zone_batch_webp=true;view.export_selected_zones(Some(dir),_cx);},
                                5=>{for name in ["Zone_100_Valley_Test_Phase7","Zone_101_Harbor_Coast"]{let a=image::open(path.join(format!("png/{name}.png"))).unwrap().into_rgba8();let b=image::open(path.join(format!("webp/{name}.webp"))).unwrap().into_rgba8();assert_eq!(a,b);}view.zone_batch_webp=false;view.export_selected_zones(Some(path.join("png")),_cx);},
                                _=>{assert!(view.export_status.as_ref().unwrap().render(view.prefs.language).contains("Failed 2"));assert_eq!(view.zone_selected.len(),2);println!("ZONE BATCH SMOKE PASS: multi-select, independent phases, filter retained, full art/overlay PNG/WebP and no overwrite");window.remove_window();return true;}
                            }
                            zone_step+=1;return false;
                        }
                        if zone_step==2 && zone_overlay_step<5 && view.installation.as_ref().is_some_and(|p|p.join("zone-overlay.fixture").is_file()){
                            let p=view.zone_preview.as_ref().unwrap();match zone_overlay_step{
                                0=>{let mixed=p.source.get_pixel(1,0).0;assert_eq!(p.source.get_pixel(0,0).0,[230,20,10,255]);assert!(mixed[0]<=5&&(136..=139).contains(&mixed[1])&&(113..=116).contains(&mixed[2])&&mixed[3]>=254);view.export_zone_png(Some(path.join("overlays.png")),_cx);},
                                1=>{assert_eq!(image::open(path.join("overlays.png")).unwrap().to_rgba8().as_raw(),p.source.as_raw());view.set_zone_options(wow_export_core::zone::Options{base:false,overlays:true},_cx);},
                                2=>{assert_eq!(p.source.as_raw(),&[0,0,0,0,0,255,0,128]);view.set_zone_options(wow_export_core::zone::Options{base:false,overlays:false},_cx);},
                                3=>{assert!(p.source.pixels().all(|p|p.0==[0,0,0,0]));view.set_zone_options(wow_export_core::zone::Options{base:true,overlays:false},_cx);},
                                _=>{assert_eq!(p.source.as_raw(),&[230,20,10,255,10,20,230,255]);println!("ZONE OVERLAY SMOKE PASS: relation offsets, alpha blend, independent layer switches and PNG");}
                            }zone_overlay_step+=1;return false;
                        }
                        match zone_step {
                            0=>view.load_zones(_cx),
                            1=>{let zones=view.zone_catalog.as_ref().unwrap();assert_eq!(zones.len(),1);assert_eq!(zones[0].id,100);assert_eq!(zones[0].phases.iter().map(|p|p.id).collect::<Vec<_>>(),[0,7]);view.search_query="100".into();view.apply_filter(_cx); assert_eq!(view.filtered_zones().len(),1);view.select_zone(100,Some(0),_cx);},
                            2=>{let p=view.zone_preview.as_ref().unwrap();assert_eq!(p.source.as_raw(),&[230,20,10,255,10,20,230,255]);view.export_zone_png(Some(path.join("phase0.png")),_cx);},
                            3=>{assert_eq!(image::open(path.join("phase0.png")).unwrap().to_rgba8().as_raw(),&[230,20,10,255,10,20,230,255]);view.select_zone(100,Some(7),_cx);},
                            4=>{assert_eq!(view.zone_preview.as_ref().unwrap().source.as_raw(),&[10,20,230,255,230,20,10,255]);view.export_zone_png(Some(path.join("phase7.png")),_cx);},
                            _=>{assert_eq!(image::open(path.join("phase7.png")).unwrap().to_rgba8().as_raw(),&[10,20,230,255,230,20,10,255]);println!("ZONE SMOKE PASS: actual AreaTable/UiMap linking, phase switch, exact tile composition and PNG");window.remove_window();return true;}
                        }
                        zone_step+=1;return false;
                    }
                    if catalog_output.is_some() && view.installation.as_ref().is_some_and(|p|p.ends_with("smoke-casc-global-wmo")||p.ends_with("smoke-casc-global-wmo-minimap")||p.ends_with("smoke-casc-global-wmo-encounters")) && view.category!=Some(ui_nav::Category::Maps){view.select_category(ui_nav::Category::Maps,_cx);return false;}
                    if verify_font && view.category!=Some(ui_nav::Category::Fonts){view.select_category(ui_nav::Category::Fonts,_cx);return false;}
                    if verify_text && view.category!=Some(ui_nav::Category::Text){view.select_category(ui_nav::Category::Text,_cx);return false;}
                    if verify_texture && view.category!=Some(ui_nav::Category::Textures){view.select_category(ui_nav::Category::Textures,_cx);return false;}
                    if model_output.is_some() && navigation_step < 6 && !matches!(view.active_build,Some(ActiveBuild::Mpq(_))) {
                        match navigation_step {
                            0=>view.select_category(ui_nav::Category::Models,_cx),
                            1=>{
                                assert_eq!(view.display_ids(),[42,45,46,47]);
                                view.search_query="world".into();
                                view.apply_filter(_cx);
                            }
                            2=>{
                                assert_eq!(view.display_ids(),[45]);
                                view.search_query="^(42|45)$".into();view.toggle_resource_regex(_cx);
                            }
                            3=>{
                                assert_eq!(view.display_ids(),[42,45]);assert!(view.prefs.regex_filters);
                                view.search_query="world".into();view.toggle_resource_regex(_cx);
                            }
                            4=>{
                                assert_eq!(view.display_ids(),[45]);assert!(!view.prefs.regex_filters);
                                view.select_category(ui_nav::Category::Textures,_cx);
                            }
                            _=>{
                                assert_eq!(view.display_ids(),[44]);
                                view.select_raw_section(_cx);
                                assert_eq!(view.display_ids().len(),6);
                                println!("NAVIGATION SMOKE PASS: category filters, regex ID intersection, literal restoration and raw navigation");
                            }
                        }
                        navigation_step+=1;
                        return false;
                    }
                    if model_output.is_some() && !matches!(view.active_build,Some(ActiveBuild::Mpq(_))) && view.category!=Some(ui_nav::Category::Models){view.select_category(ui_nav::Category::Models,_cx);return false;}
                    if map_output.is_some() && view.installation.as_ref().is_some_and(|p|p.join("definitions/Map.dbd").is_file()) && map_directory_step<5{
                        match map_directory_step {
                            0=>view.select_category(ui_nav::Category::Maps,_cx),
                            1=>{assert_eq!(view.map_entries.as_ref().unwrap().len(),2);assert!(view.resource_label(42).contains("Synthetic Valley"));assert_eq!(view.resource_name(42),Some("world/maps/SyntheticValley/SyntheticValley.wdt"));view.select_map_expansion(Some(10),_cx);},
                            2=>{assert_eq!(view.display_ids(),[50]);view.select_map_expansion(Some(0),_cx);},
                            3=>{assert_eq!(view.display_ids(),[42]);view.search_query="100".into();view.apply_filter(_cx);attempted_search=true;},
                            _=>{assert_eq!(view.display_ids(),[42]);println!("MAP DIRECTORY SMOKE PASS: DB2 names, unnamed WDT FDID, current build, expansion and map ID search");}
                        }
                        map_directory_step+=1;return false;
                    }
                    if map_output.is_some()&&view.category!=Some(ui_nav::Category::Maps){view.select_category(ui_nav::Category::Maps,_cx);return false;}
                    if view.listfile.is_some() && !attempted_search {
                        attempted_search = true;
                        view.search_query = if view.installation.as_ref().is_some_and(|p|p.ends_with("smoke-casc-global-wmo-encounters")){"100".to_owned()}else if view.installation.as_ref().is_some_and(|p|p.ends_with("smoke-casc-collision-legacy")||p.join("legacy-animation.fixture").is_file()){"synthetic/asset.m2".to_owned()}else if view.installation.as_ref().is_some_and(|p|p.join("legacy-wmo-raw.fixture").is_file()){"synthetic/asset.wmo".to_owned()}else{"synthetic/asset".to_owned()};
                        view.apply_filter(_cx);
                        return false;
                    }
                    let is_mpq=matches!(view.active_build,Some(ActiveBuild::Mpq(_)));
                    if attempted_search && !is_mpq && catalog_step == 0 && install_step == 0 && view.display_ids() != [42] {
                        eprintln!(
                            "BUILD SMOKE FAIL: listfile filter did not resolve synthetic asset"
                        );
                        std::process::exit(1);
                    }
                    if !started_inspect {
                        started_inspect = true;
                        view.inspect_resource(view.display_ids()[0], _cx);
                        return false;
                    }
                    if view.inspected.is_none() && !(catalog_output.is_some() && (4..=5).contains(&catalog_step) && view.category==Some(ui_nav::Category::Data)) {
                        eprintln!("BUILD SMOKE FAIL: {:?}", view.error);
                        std::process::exit(1);
                    }
                    if model_output.is_some() && layout_step < 3 {
                        match layout_step {
                            0 => {
                                assert!(view.compact_preview);
                                window.resize(size(px(720.),px(520.)));
                                view.select_workspace_pane(false,_cx);
                            }
                            1 => {
                                if wide_workspace(window.viewport_size().width) {return false;}
                                assert!(!view.compact_preview);
                                view.select_workspace_pane(true,_cx);
                                window.resize(size(px(1040.),px(680.)));
                            }
                            _ => {
                                if !wide_workspace(window.viewport_size().width) {return false;}
                                assert!(view.compact_preview);
                                println!("LAYOUT SMOKE PASS: compact resource/preview navigation and wide workspace");
                            }
                        }
                        layout_step+=1;
                        return false;
                    }
                    if let Some(output)=font_output.as_ref(){
                        let asset=view.inspected.as_ref().unwrap();
                        let font=asset.font.as_ref().unwrap_or_else(||panic!("Font preview failed: {:?}",asset.preview_error));
                        assert!(!font.glyphs.is_empty());
                        match font_step {
                            0=>{assert!(!font.family.is_empty()); let ch=font.glyphs[0];view.append_font_text(&ch.to_string(),_cx);},
                            1=>{assert_eq!(font.text, font.glyphs[0].to_string());view.export_asset(ExportFormat::Raw,Some(output.path().join("font.ttf")),_cx);},
                            _=>{assert_eq!(std::fs::read(output.path().join("font.ttf")).unwrap(),*asset.bytes);println!("FONT SMOKE PASS: private native registration, actual glyphs, sample input and raw export");}
                        }
                        font_step+=1;if font_step<3{return false;}
                    }
                    if let Some(output)=text_output.as_ref(){
                        let asset=view.inspected.as_ref().unwrap();
                        let text=text_ui::text_content(&asset.bytes).unwrap();
                        let (part,pages)=text_ui::text_page(text,asset.text_page);
                        assert_eq!(pages,2);
                        match text_step {
                            0=>{assert_eq!(part,"a".repeat(16383));view.change_text_page(true,_cx);},
                            1=>{assert_eq!(part,"中文\r\n<xml>\tend");view.change_text_page(false,_cx);view.export_asset(ExportFormat::Raw,Some(output.path().join("text.txt")),_cx);},
                            _=>{assert_eq!(std::fs::read(output.path().join("text.txt")).unwrap(),*asset.bytes);println!("TEXT SMOKE PASS: native category, complete UTF-8 pages and byte-exact export");}
                        }
                        text_step+=1;if text_step<3{return false;}
                    }
                    if let Some(output) = output.as_ref() {
                        assert_eq!(view.category,Some(ui_nav::Category::Textures));
                        let asset = view.inspected.as_ref().expect("inspected texture");
                        let texture = asset.texture.as_ref().expect("decoded texture preview");
                        let path = output.path();
                        if view.installation.as_ref().is_some_and(|p|p.join("definitions/UiTextureAtlas.dbd").is_file()) && atlas_step < 4 {
                            match atlas_step {
                                0 => view.toggle_atlas(_cx),
                                1 => { assert_eq!(asset.atlas.as_ref().unwrap().regions.len(),2); view.export_atlas_regions(Some(path.to_path_buf()),_cx); },
                                2 => {
                                    let left=image::open(path.join("1_left.png")).unwrap().to_rgba8();
                                    let right=image::open(path.join("2_right.png")).unwrap().to_rgba8();
                                    assert_eq!(left.as_raw(), &[3,2,1,4]); assert_eq!(right.as_raw(), &[7,6,5,8]);
                                    view.texture_export_format=ExportFormat::Webp; view.export_atlas_regions(Some(path.to_path_buf()),_cx);
                                },
                                _ => {
                                    let right=image::open(path.join("2_right.webp")).unwrap().to_rgba8(); assert_eq!(right.as_raw(), &[7,6,5,8]);
                                    view.texture_export_format=ExportFormat::Png; view.toggle_atlas(_cx);
                                    println!("ATLAS SMOKE PASS: automatic DB2 metadata and exact PNG/WebP crops");
                                }
                            }
                            atlas_step+=1;return false;
                        }
                        if asset.bytes.starts_with(b"BLP1") && asset.bytes.get(4..8)==Some(&0u32.to_le_bytes()){
                            match texture_step {
                                0=>{assert_eq!((texture.width,texture.height,texture.mips),(8,8,1));view.export_asset(ExportFormat::Png,Some(path.join("jpeg.png")),_cx);}
                                1=>{let image=image::open(path.join("jpeg.png")).unwrap().into_rgba8();assert!(image.pixels().all(|p|p.0==[192,64,16,224]));view.change_texture(0,1,_cx);}
                                2=>{assert_eq!(texture.mask,1);view.export_asset(ExportFormat::Webp,Some(path.join("jpeg.webp")),_cx);}
                                3=>{let image=image::open(path.join("jpeg.webp")).unwrap().into_rgba8();assert!(image.pixels().all(|p|p.0==[192,0,0,255]));view.export_asset(ExportFormat::Raw,Some(path.join("jpeg.blp")),_cx);}
                                _=>{assert_eq!(std::fs::read(path.join("jpeg.blp")).unwrap(),*asset.bytes);println!("BLP1 JPEG SMOKE PASS: four raw channels, exact RGBA and masked WebP, RAW");}
                            }
                            texture_step+=1;
                            if texture_step<=4{return false;}
                        }else{
                        match texture_step {
                            0 => {
                                assert_eq!((texture.width, texture.height, texture.mips), (2, 1, 2));
                                view.change_texture(1, 1, _cx);
                            }
                            1 => {
                                assert_eq!((texture.width, texture.height, texture.level, texture.mask), (1,1,1,1));
                                view.export_asset(ExportFormat::Raw, Some(path.join("raw.blp")), _cx);
                            }
                            2 => {
                                assert_eq!(std::fs::read(path.join("raw.blp")).unwrap(), *asset.bytes);
                                view.export_asset(ExportFormat::Png, Some(path.join("texture.png")), _cx);
                            }
                            3 => {
                                let image = image::open(path.join("texture.png")).unwrap().to_rgba8();
                                assert_eq!(image.as_raw(), &[11,0,0,255]);
                                view.export_asset(ExportFormat::Webp, Some(path.join("texture.webp")), _cx);
                            }
                            4 => {
                                let image = image::open(path.join("texture.webp")).unwrap().to_rgba8();
                                assert_eq!(image.as_raw(), &[11,0,0,255]);
                                view.selected.insert(asset.id);
                                view.export_batch(ExportFormat::Png, Some(path.to_path_buf()), _cx);
                            }
                            5 => {
                                let image = image::open(path.join("file_42.png")).unwrap().to_rgba8();
                                assert_eq!(image.as_raw(), &[3,2,1,4,7,6,5,8]);
                                assert!(view.selected.is_empty());
                                view.selected.insert(asset.id);
                                view.export_batch(ExportFormat::Png, Some(path.to_path_buf()), _cx);
                            }
                            6 => {
                                assert!(view.selected.contains(&42));
                                assert!(view.batch_status.as_ref().unwrap().render(i18n::Language::English).contains("Failed 1"));
                                view.overwrite = true;
                                view.export_batch(ExportFormat::Png, Some(path.to_path_buf()), _cx);
                            }
                            _ => {
                                assert!(view.selected.is_empty());
                                assert!(view.batch_status.as_ref().unwrap().render(i18n::Language::English).contains("Exported 1"));
                                view.overwrite = false;
                                println!("TEXTURE SMOKE PASS: mip/channel preview, RAW/PNG/WebP, batch retry and overwrite verified");
                            }
                        }
                        texture_step += 1;
                        if texture_step <= 7 { return false; }
                        }
                    }
                    if let Some(path)=install_output.as_ref(){
                        match install_step {
                            0 => view.load_install(_cx),
                            1 => {
                                let asset = view.inspected.as_ref().unwrap();
                                assert!(asset.bytes.starts_with(b"IN"));
                                assert!(view.install_catalog.is_some());
                                view.export_asset(ExportFormat::Csv, Some(path.join("manifest.csv")), _cx);
                            }
                            2 => {
                                let csv=std::fs::read_to_string(path.join("manifest.csv")).unwrap();
                                assert!(csv.contains("synthetic/file.txt") && csv.contains("windows"));
                                view.inspect_install(0,_cx);
                            }
                            3 => {
                                let asset=view.inspected.as_ref().unwrap();
                                assert_eq!(asset.bytes.as_slice(),b"synthetic install file");
                                view.export_asset(ExportFormat::Raw,Some(path.join("single.txt")),_cx);
                            }
                            4 => {
                                assert_eq!(std::fs::read(path.join("single.txt")).unwrap(),b"synthetic install file");
                                view.install_selected.insert(0);
                                view.export_install(Some(path.clone()),_cx);
                            }
                            _ => {
                                assert_eq!(std::fs::read(path.join("file_0.txt")).unwrap(),b"synthetic install file");
                                assert!(view.install_selected.is_empty());
                                println!("INSTALL SMOKE PASS: manifest from build config, content key, CSV, RAW and batch");
                            }
                        }
                        install_step+=1;
                        if install_step<=5{return false}
                    }
                    if let Some(path)=catalog_output.as_ref(){
                        use wow_export_core::catalog::CatalogKind;
                        let character_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/ChrModel.dbd").is_file());
                        let itemset_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/ItemSet.dbd").is_file());
                        let npc_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/NPCModelItemSlotDisplayInfo.dbd").is_file());
                        if view.installation.as_ref().is_some_and(|p|p.ends_with("smoke-casc-global-wmo")||p.ends_with("smoke-casc-global-wmo-minimap")||p.ends_with("smoke-casc-global-wmo-encounters")) {
                            let minimap_fixture=view.installation.as_ref().is_some_and(|p|p.ends_with("smoke-casc-global-wmo-minimap")||p.ends_with("smoke-casc-global-wmo-encounters"));
                            match catalog_step{
                                0=>{view.inspect_variant(42,None,Vec::new(),None,None,_cx);}
                                1=>{let asset=view.inspected.as_ref().unwrap();assert_eq!(asset.id,42);assert_eq!(asset.global_wmo_id,Some(43));let map=&asset.map.as_ref().unwrap().0;assert!(map.tiles.is_empty());let global=map.global_wmo.as_ref().unwrap();assert_eq!(global.doodad_set,1);assert_eq!(global.position,[1.,2.,3.]);assert_eq!(asset.model.as_ref().unwrap().mesh.vertices.len(),3);if view.installation.as_ref().is_some_and(|p|p.ends_with("smoke-casc-global-wmo-encounters")){assert_eq!(asset.encounter_markers.len(),1);let marker=&asset.encounter_markers[0];assert_eq!(marker.label,"Test Boss");assert!((marker.x-0.5).abs()<0.0001&&(marker.y-0.5).abs()<0.0001);println!("ENCOUNTER SMOKE PASS: actual Map/Journal/UiMapAssignment tables and placed WMO projection");}view.export_global_wmo(Some(path.clone()),_cx);}
                                2=>{let csv=std::fs::read_to_string(path.join("file_43_ModelPlacementInformation.csv")).unwrap();let lines:Vec<_>=csv.lines().collect();assert_eq!(lines.len(),2);assert_eq!(lines[1],"models/file_46.obj;4;5;6;0.70710677;0;0;0.70710677;1;Second;46");assert!(path.join("file_43.obj").is_file());assert!(path.join("models/file_46.obj").is_file());view.export_asset(ExportFormat::Raw,Some(path.join("original.wdt")),_cx);}
                                3=>{assert_eq!(std::fs::read(path.join("original.wdt")).unwrap(),*view.inspected.as_ref().unwrap().bytes);println!("GLOBAL WMO SMOKE PASS: no MAIN terrain, native MODF, actual WMO preview, selected doodad-set OBJ/CSV and WDT RAW");if minimap_fixture{let preview=view.inspected.as_ref().unwrap().wmo_minimap.as_ref().unwrap();assert_eq!((preview.layout.width,preview.layout.height,preview.loaded),(512,512,2));assert_eq!(preview.source.get_pixel(0,511).0,[10,20,30,255]);assert_eq!(preview.source.get_pixel(256,255).0,[40,50,60,255]);assert_eq!(preview.source.get_pixel(0,256).0,[0,0,0,0]);view.export_wmo_minimap(Some(path.join("minimap.png")),_cx);}}
                                _=>{let preview=view.inspected.as_ref().unwrap().wmo_minimap.as_ref().unwrap();assert_eq!(image::open(path.join("minimap.png")).unwrap().into_rgba8().as_raw(),preview.source.as_raw());let meta:serde_json::Value=serde_json::from_slice(&std::fs::read(path.join("minimap.json")).unwrap()).unwrap();assert_eq!(meta["wmo_id"],77);assert_eq!(meta["ppu"],2);assert_eq!(meta["modf"]["position"],serde_json::json!([1.,2.,3.]));assert_eq!(meta["corners"]["top_left"],serde_json::json!({"world_x":10.,"world_y":-236.}));println!("WMO MINIMAP SMOKE PASS: actual WMOMinimapTexture/MOGI, block orientation, cropped bottom anchor, exact PNG and world JSON");}
                            }
                            catalog_step+=1;
                            if catalog_step<=if minimap_fixture{4}else{3}{return false;}
                        } else if view.installation.as_ref().is_some_and(|p|p.join("split-wmo.fixture").is_file()) {
                            match catalog_step{
                                0=>view.inspect_variant(45,None,Vec::new(),None,None,_cx),
                                1=>{let model=view.inspected.as_ref().unwrap().model.as_ref().unwrap();assert_eq!(model.mesh.primitives.len(),2);view.prefs.remember_split_wmo_groups(true);view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);}
                                2=>{let first=std::fs::read_to_string(path.join("file_45_group_000.obj")).unwrap();let second=std::fs::read_to_string(path.join("file_45_group_001.obj")).unwrap();for obj in [&first,&second]{assert_eq!(obj.lines().filter(|l|l.starts_with("v ")).count(),3);assert!(obj.contains("mtllib file_45_groups.mtl"));assert_eq!(obj.lines().filter(|l|l.starts_with("f ")).count(),1);}assert!(first.contains("usemtl material_0"));assert!(second.contains("usemtl material_1"));assert!(path.join("texture_44.png").exists());assert_eq!(std::fs::read_to_string(path.join("file_45_groups.mtl")).unwrap().lines().filter(|l|l.starts_with("newmtl ")).count(),2);view.toggle_group(0,_cx);}
                                3=>{let out=path.join("visible");std::fs::create_dir(&out).unwrap();view.export_model(ModelFormat::Obj,Some(out),_cx);}
                                4=>{assert!(!path.join("visible/file_45_group_000.obj").exists());assert!(path.join("visible/file_45_group_001.obj").exists());view.toggle_group(0,_cx);}
                                5=>{view.prefs.remember_split_wmo_groups(false);view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);}
                                _=>{assert_eq!(std::fs::read_to_string(path.join("file_45.obj")).unwrap().lines().filter(|l|l.starts_with("f ")).count(),2);println!("SPLIT WMO SMOKE PASS: two compact group OBJs, shared MTL/texture, visible mask and combined regression");}
                            }
                            catalog_step+=1;
                            if catalog_step<=6{return false;}
                        } else if view.installation.as_ref().is_some_and(|p|p.join("split-wmo-scene.fixture").is_file()) {
                            match catalog_step{
                                0=>view.inspect_variant(42,None,Vec::new(),None,None,_cx),
                                1=>view.toggle_wmo_doodad_set(1,_cx),
                                2=>{view.prefs.remember_split_wmo_groups(true);view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);}
                                _=>{assert!(path.join("file_42_group_000.obj").is_file());assert!(path.join("file_42_groups.mtl").is_file());assert!(!path.join("file_42.obj").exists());assert!(path.join("models/file_45.obj").is_file());let csv=std::fs::read_to_string(path.join("file_42_ModelPlacementInformation.csv")).unwrap();assert_eq!(csv.lines().count(),2);assert!(csv.contains("models/file_45.obj"));assert!(csv.contains("Second"));println!("SPLIT WMO SCENE SMOKE PASS: split root, shared material, child OBJ and selected native CSV");}
                            }
                            catalog_step+=1;
                            if catalog_step<=3{return false;}
                        } else if view.installation.as_ref().is_some_and(|p|p.join("legacy-raw.fixture").is_file()||p.join("legacy-wmo-raw.fixture").is_file()) {
                            let wmo=view.installation.as_ref().is_some_and(|p|p.join("legacy-wmo-raw.fixture").is_file());
                            let ext=if wmo{"wmo"}else{"m2"};
                            match catalog_step{
                                0=>view.inspect_variant(42,None,Vec::new(),None,None,_cx),
                                1=>{assert!(view.inspected.as_ref().unwrap().bytes.starts_with(if wmo{b"REVM"}else{b"MD20"}));view.prefs.remember_model_options(model_export::ModelExportOptions{textures:false,..Default::default()});view.prefs.remember_raw_model_options(Default::default());view.export_model_raw(Some(path.join(format!("single.{ext}"))),_cx);}
                                2=>{assert_eq!(std::fs::read(path.join(format!("single.{ext}"))).unwrap(),*view.inspected.as_ref().unwrap().bytes);assert!(!path.join("single.manifest.json").exists());view.prefs.remember_model_options(model_export::ModelExportOptions::default());view.prefs.remember_raw_model_options(model_export::RawModelOptions{skins:true,animations:true,wmo_groups:true,wmo_doodads:true,..Default::default()});view.export_model_raw(Some(path.join(format!("bundle.{ext}"))),_cx);}
                                _=>{let build=view.active_build.as_ref().unwrap();let token=AtomicBool::new(false);assert_eq!(std::fs::read(path.join(format!("bundle.{ext}"))).unwrap(),build.read_file(42,view.locale,&token).unwrap());let deps:Vec<_>=if wmo{vec![(43,"wmo"),(44,"blp"),(45,"m2"),(46,"skin")]}else{vec![(43,"skin"),(44,"blp"),(46,"anim")]};for (id,ext) in deps{assert_eq!(std::fs::read(path.join(format!("file_{id}.{ext}"))).unwrap(),build.read_file(id,view.locale,&token).unwrap());}let doc:serde_json::Value=serde_json::from_slice(&std::fs::read(path.join("bundle.manifest.json")).unwrap()).unwrap();assert_eq!(doc["filePath"],format!("synthetic/asset.{ext}"));assert_eq!(doc["missing"],0);assert_eq!(doc["textures"][0]["path"],"synthetic/texture.blp");if wmo{assert_eq!(doc["groups"][0]["path"],"synthetic/asset_000.wmo");assert_eq!(doc["groups"][0]["index"],0);}else{assert_eq!(doc["skins"][0]["path"],"synthetic/asset00.skin");assert_eq!(doc["anims"][0]["path"],"synthetic/asset0005-02.anim");assert_eq!(doc["anims"][0]["subAnimID"],2);}println!("LEGACY RAW SMOKE PASS: {ext}, byte-exact named dependencies, missing-free source manifest");}
                            }
                            catalog_step+=1;
                            if catalog_step<=3{return false;}
                        } else if view.installation.as_ref().is_some_and(|p|p.join("raw-wmo.fixture").is_file()) {
                            match catalog_step {
                                0=>view.inspect_variant(42,None,Vec::new(),None,None,_cx),
                                1=>{assert!(view.inspected.as_ref().unwrap().bytes.starts_with(b"REVM"));view.prefs.remember_model_options(model_export::ModelExportOptions{textures:false,..Default::default()});view.prefs.remember_raw_model_options(Default::default());view.export_model_raw(Some(path.join("single.wmo")),_cx);}
                                2=>{assert_eq!(std::fs::read(path.join("single.wmo")).unwrap(),*view.inspected.as_ref().unwrap().bytes);assert!(!path.join("single.manifest.json").exists());view.prefs.remember_model_options(model_export::ModelExportOptions::default());view.prefs.remember_raw_model_options(model_export::RawModelOptions{skins:true,wmo_groups:true,wmo_doodads:true,..Default::default()});view.export_model_raw(Some(path.join("bundle.wmo")),_cx);}
                                _=>{let build=view.active_build.as_ref().unwrap();let token=AtomicBool::new(false);assert_eq!(std::fs::read(path.join("bundle.wmo")).unwrap(),build.read_file(42,view.locale,&token).unwrap());for (id,ext) in [(43,"wmo"),(44,"blp"),(45,"m2"),(46,"skin")]{assert_eq!(std::fs::read(path.join(format!("file_{id}.{ext}"))).unwrap(),build.read_file(id,view.locale,&token).unwrap());}let doc:serde_json::Value=serde_json::from_slice(&std::fs::read(path.join("bundle.manifest.json")).unwrap()).unwrap();assert_eq!(doc["fileDataID"],42);assert_eq!(doc["missing"],0);assert_eq!(doc["groups"][0]["fileDataID"],43);assert_eq!(doc["textures"][0]["fileDataID"],44);assert_eq!(doc["doodads"].as_array().unwrap().len(),1);assert!(doc["dependencies"].as_array().unwrap().iter().any(|r|r["parentFileDataID"]==45&&r["fileDataID"]==46));println!("RAW WMO SMOKE PASS: exact WMO, group, shared BLP, deduplicated child M2 and SKIN and manifest");}
                            }
                            catalog_step+=1;
                            if catalog_step<=3{return false;}
                        } else if view.installation.as_ref().is_some_and(|p|p.join("raw-model.fixture").is_file()) {
                            match catalog_step {
                                0=>view.inspect_variant(42,None,Vec::new(),None,None,_cx),
                                1=>{assert!(view.inspected.as_ref().unwrap().bytes.starts_with(b"MD21"));view.prefs.remember_raw_model_options(Default::default());view.export_model_raw(Some(path.join("single.m2")),_cx);}
                                2=>{assert_eq!(std::fs::read(path.join("single.m2")).unwrap(),*view.inspected.as_ref().unwrap().bytes);assert!(!path.join("single.manifest.json").exists());view.prefs.remember_raw_model_options(model_export::RawModelOptions{skins:true,skeleton:true,bones:true,animations:true,..Default::default()});view.export_asset(ExportFormat::Raw,Some(path.join("generic.m2")),_cx);}
                                3=>{assert!(!path.join("generic.manifest.json").exists());view.export_model_raw(Some(path.join("bundle.m2")),_cx);}
                                _=>{let build=view.active_build.as_ref().unwrap();let token=AtomicBool::new(false);assert_eq!(std::fs::read(path.join("bundle.m2")).unwrap(),build.read_file(42,view.locale,&token).unwrap());for (id,ext) in [(43,"skin"),(44,"blp"),(48,"anim")]{assert_eq!(std::fs::read(path.join(format!("file_{id}.{ext}"))).unwrap(),build.read_file(id,view.locale,&token).unwrap());}let doc:serde_json::Value=serde_json::from_slice(&std::fs::read(path.join("bundle.manifest.json")).unwrap()).unwrap();assert_eq!(doc["fileDataID"],42);assert_eq!(doc["missing"],0);assert_eq!(doc["dependencies"].as_array().unwrap().len(),3);println!("RAW MODEL SMOKE PASS: exact M2, SKIN, BLP, AFID sources, manifest, defaults and generic RAW isolation");}
                            }
                            catalog_step+=1;
                            if catalog_step<=4{return false;}
                        } else if view.installation.as_ref().is_some_and(|p|p.join("pose-export.fixture").is_file()) {
                            match catalog_step {
                                0=>{view.inspect_variant(42,None,Vec::new(),None,None,_cx);}
                                1=>{let model=view.inspected.as_ref().unwrap().model.as_ref().unwrap();assert_eq!(model.mesh.vertices[0].position,[0.,0.,0.]);assert_eq!(model.mesh.vertices[0].normal,[0.,0.,1.]);view.preview_pose(Some((0,500)),_cx);}
                                2=>{assert!(view.inspected.as_ref().unwrap().model.as_ref().unwrap().pose.is_some());view.prefs.remember_model_options(model_export::ModelExportOptions::default());let out=path.join("posed");std::fs::create_dir(&out).unwrap();view.export_model(ModelFormat::Obj,Some(out),_cx);}
                                3=>{let obj=std::fs::read_to_string(path.join("posed/file_42.obj")).unwrap();for (prefix,expected) in [("v ",[0.5,1.5,-1.]),("vn ",[0.,-1.,0.])]{let line=obj.lines().find_map(|line|line.strip_prefix(prefix)).unwrap();let values:Vec<f32>=line.split_whitespace().map(|s|s.parse().unwrap()).collect();for (a,b) in values.into_iter().zip(expected){assert!((a-b).abs()<0.0001);}}view.prefs.remember_model_options(model_export::ModelExportOptions{apply_pose:false,..Default::default()});let out=path.join("bind");std::fs::create_dir(&out).unwrap();view.export_model(ModelFormat::Obj,Some(out),_cx);}
                                4=>{let obj=std::fs::read_to_string(path.join("bind/file_42.obj")).unwrap();assert!(obj.lines().any(|line|line=="v 0 0 -0"||line=="v 0 0 0"));assert!(obj.lines().any(|line|line=="vn 0 0 1"||line=="vn 0 -0 1"));view.prefs.remember_model_options(model_export::ModelExportOptions::default());view.export_model(ModelFormat::Stl,Some(path.clone()),_cx);}
                                5=>{let stl=std::fs::read(path.join("file_42.stl")).unwrap();let position=std::array::from_fn::<_,3,_>(|i|f32::from_le_bytes(stl[96+4*i..100+4*i].try_into().unwrap()));for (actual,expected) in position.into_iter().zip([0.5,1.5,-1.]){assert!((actual-expected).abs()<0.0001);}view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);}
                                _=>{let bytes=std::fs::read(path.join("file_42.glb")).unwrap();let n=u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;let json:serde_json::Value=serde_json::from_slice(&bytes[20..20+n]).unwrap();assert_eq!(json["animations"].as_array().unwrap().len(),2);assert_eq!(json["skins"].as_array().unwrap().len(),1);let position=std::array::from_fn::<_,3,_>(|i|f32::from_le_bytes(bytes[28+n+4*i..32+n+4*i].try_into().unwrap()));assert_eq!(position,[0.,0.,0.]);let model=view.inspected.as_ref().unwrap().model.as_ref().unwrap();assert_eq!(model.mesh.vertices[0].position,[0.,0.,0.]);assert_eq!(model.pose,Some((0,500)));println!("APPLY POSE SMOKE PASS: posed OBJ position/normal, STL, disabled bind OBJ and unchanged animated GLB");}
                            }
                            catalog_step+=1;
                            if catalog_step<=6{return false;}
                        } else if view.installation.as_ref().is_some_and(|p|p.join("model-options.fixture").is_file()) {
                            match catalog_step {
                                0=>{view.inspect_variant(42,None,Vec::new(),None,None,_cx);}
                                1=>{view.prefs.remember_model_options(model_export::ModelExportOptions{textures:false,alpha:true,animations:false,..Default::default()});let out=path.join("geometry");std::fs::create_dir(&out).unwrap();view.export_model(ModelFormat::Glb,Some(out),_cx);}
                                2=>{let bytes=std::fs::read(path.join("geometry/file_42.glb")).unwrap();let n=u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;let doc:serde_json::Value=serde_json::from_slice(&bytes[20..20+n]).unwrap();assert_eq!(doc["skins"].as_array().unwrap().len(),1);assert!(doc["animations"].as_array().is_none_or(|a|a.is_empty()));assert!(doc["images"].as_array().is_none_or(|a|a.is_empty()));assert!(!path.join("geometry/texture_44.png").exists());view.prefs.remember_model_options(model_export::ModelExportOptions{textures:true,alpha:false,animations:false,..Default::default()});let out=path.join("opaque");std::fs::create_dir(&out).unwrap();view.export_model(ModelFormat::Obj,Some(out),_cx);}
                                3=>{assert_eq!(image::open(path.join("opaque/texture_44.png")).unwrap().into_rgba8().as_raw(),&[230,20,10,255]);view.prefs.remember_model_options(model_export::ModelExportOptions::default());let out=path.join("alpha");std::fs::create_dir(&out).unwrap();view.export_model(ModelFormat::Obj,Some(out),_cx);}
                                4=>{assert_eq!(image::open(path.join("alpha/texture_44.png")).unwrap().into_rgba8().as_raw(),&[230,20,10,128]);view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);}
                                _=>{let bytes=std::fs::read(path.join("file_42.glb")).unwrap();let n=u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;let doc:serde_json::Value=serde_json::from_slice(&bytes[20..20+n]).unwrap();assert_eq!(doc["animations"].as_array().unwrap().len(),2);assert_eq!(doc["images"].as_array().unwrap().len(),1);println!("MODEL EXPORT OPTIONS SMOKE PASS: texture/animation omission, opaque/alpha PNG, preserved skeleton and full GLB");}
                            }
                            catalog_step+=1;
                            if catalog_step<=5{return false;}
                        } else if view.installation.as_ref().is_some_and(|p|p.ends_with("smoke-casc-wmo-doodads") || p.ends_with("smoke-casc-wmo-doodads-collision") || p.ends_with("smoke-casc-wmo-options")) {
                            match catalog_step {
                                0=>{view.inspect_variant(42,None,Vec::new(),None,None,_cx);}
                                1=>{let asset=view.inspected.as_ref().unwrap();let wmo=asset.wmo_doodads.as_ref().unwrap();assert_eq!(wmo.data.sets.len(),2);assert!(wmo.selected.is_empty());assert_eq!(asset.model.as_ref().unwrap().mesh.vertices.len(),3);view.toggle_wmo_doodad_set(0,_cx);}
                                2=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(asset.wmo_doodads.as_ref().unwrap().selected,BTreeSet::from([0]));assert_eq!(model.mesh.vertices.len(),6);assert_eq!(model.mesh.vertices[3].position,[1.,3.,-2.]);assert!(model.mesh.primitives[1].name.starts_with("doodad_0_45_"));view.toggle_wmo_doodad_set(1,_cx);}
                                3=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(model.mesh.vertices.len(),9);assert_eq!(model.mesh.vertices[6].position,[4.,6.,-5.]);assert!(model.mesh.primitives[2].name.starts_with("doodad_1_45_"));view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);}
                                4=>{assert_eq!(&std::fs::read(path.join("file_42.glb")).unwrap()[..4],b"glTF");view.model_export_collision=view.installation.as_ref().is_some_and(|p|p.join("collision.fixture").is_file());if view.installation.as_ref().is_some_and(|p|p.join("child-model-options.fixture").is_file()){view.prefs.remember_model_options(model_export::ModelExportOptions{textures:false,..Default::default()});}view.export_wmo_scene(Some(path.clone()),_cx);}
                                5=>{let csv=std::fs::read_to_string(path.join("file_42_ModelPlacementInformation.csv")).unwrap();let lines:Vec<_>=csv.lines().collect();assert_eq!(lines.len(),3);assert_eq!(lines[0],wow_export_core::model::doodads::DOODAD_HEADER);assert_eq!(lines[1],"models/file_45.obj;1;2;3;1;0;0;0;2;First;45");assert_eq!(lines[2],"models/file_45.obj;4;5;6;0.70710677;0;0;0.70710677;1;Second;45");for obj in ["file_42.obj","models/file_45.obj"]{assert_eq!(std::fs::read_to_string(path.join(obj)).unwrap().lines().filter(|line|line.starts_with("v ")).count(),3);}assert!(path.join("models/file_45.mtl").is_file());assert_eq!(path.join("models/texture_44.png").is_file(),view.prefs.model_options.textures);if !view.prefs.model_options.textures{assert!(!path.join("texture_44.png").is_file());println!("WMO MODEL OPTIONS SMOKE PASS: visual geometry and CSV without textures");view.prefs.remember_model_options(model_export::ModelExportOptions::default());}assert_eq!(path.join("models/file_45.phys.obj").is_file(),view.model_export_collision);if view.model_export_collision{let phy=std::fs::read_to_string(path.join("models/file_45.phys.obj")).unwrap();assert_eq!(phy.lines().filter(|line|line.starts_with("f ")).count(),1);println!("WMO CHILD COLLISION SMOKE PASS");}view.model_export_collision=false;view.toggle_wmo_doodad_set(0,_cx);}
                                6=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(model.mesh.vertices.len(),6);assert_eq!(model.mesh.vertices[3].position,[4.,6.,-5.]);view.toggle_wmo_doodad_set(1,_cx);}
                                _=>{let asset=view.inspected.as_ref().unwrap();assert!(asset.wmo_doodads.as_ref().unwrap().selected.is_empty());assert_eq!(asset.model.as_ref().unwrap().mesh.vertices.len(),3);println!("WMO DOODAD SMOKE PASS: actual MODS/MODD/MODI, independent selections, repeated model instances, transform, GLB, separate root/child OBJ, native placement CSV and reset");}
                            }
                            catalog_step+=1;
                            if catalog_step<=7{return false;}
                        } else if npc_fixture {
                            let attachment_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/ModelFileData.dbd").is_file());
                            let shoulder_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/ComponentModelFileData.dbd").is_file());
                            let collection_fixture=view.installation.as_ref().is_some_and(|p|p.ends_with("smoke-casc-npc-collection"));
                            let npc_appearance_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/CreatureDisplayInfoOption.dbd").is_file());
                            let held_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/ItemModifiedAppearance.dbd").is_file());
                            let helmet_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/HelmetGeosetData.dbd").is_file());
                            let gear_skin_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/ItemDisplayInfoMaterialRes.dbd").is_file());
                            match catalog_step {
                                0=>{view.load_catalog(CatalogKind::Creatures,false,_cx);}
                                1=>{
                                    let catalog=view.catalog.as_ref().expect("DB2 creature catalog");
                                    assert_eq!(catalog.entries.len(),1);
                                    let entry=&catalog.entries[0];
                                    assert_eq!(entry.name,"Test NPC");
                                    assert_eq!(entry.display_id,12);
                                    assert_eq!(entry.models,[42]);if npc_appearance_fixture {assert_eq!(entry.character_model,Some(13));}view.inspect_variant(42,None,entry.textures.clone(),entry.character_model.map(|model|(model,None)),Some((entry.display_id,entry.id)),_cx);
                                }
                                2=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();if npc_appearance_fixture {assert!(view.npc_equipment_applied);assert!(view.npc_slot_enabled.contains(&0));assert_eq!(view.npc_slot_displays.get(&0),Some(&18));assert_eq!(asset.character_model,Some(13));assert_eq!(*asset.equipment_base_hidden,BTreeSet::from([1]));assert_eq!(asset.character_skin_layers[0].file_id,48);let base=asset.equipment_base.as_ref().unwrap();assert_eq!(base.mesh.primitives.len(),if helmet_fixture {3} else {2});let (key,texture)=asset.equipment_base_generated.iter().next().unwrap();assert_eq!(base.mesh.primitives[0].materials[0].texture_ids,[*key]);assert_eq!(wow_export_core::blp::Blp::parse(&texture.bytes).unwrap().decode(0,15).unwrap().as_raw(),&[10,20,30,255,40,50,60,255]);println!("NPC AUTOMATIC EQUIPMENT SMOKE PASS: selected character-model NPC loads fixed appearance and checked equipment by default");}else{assert_eq!(model.mesh.primitives.len(),2);view.toggle_npc_equipment(_cx);}}
                                3=>{assert!(view.npc_equipment_applied);let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(*model.hidden,if helmet_fixture {BTreeSet::from([0,2])} else {BTreeSet::from([0])});if attachment_fixture {assert_eq!(model.mesh.primitives.len(),if collection_fixture || held_fixture {6} else if shoulder_fixture {5} else if helmet_fixture {4} else {3});assert_eq!(model.mesh.vertices.len(),if collection_fixture || held_fixture {15} else if shoulder_fixture {12} else {6});assert_eq!(model.mesh.vertices[3].position, [2.,4.,-3.]);assert_eq!(model.mesh.vertices[3].weights,[255,0,0,0]);assert_eq!(model.mesh.primitives[if helmet_fixture {3} else {2}].materials[0].texture_ids,[47]);assert!(asset.ribbon.iter().any(|(id,_)|*id==47));assert!(asset.equipment_base.is_some());if npc_appearance_fixture {let key=asset.generated_textures.keys().next().unwrap();assert_eq!(model.mesh.primitives[1].materials[0].texture_ids,[*key]);assert!(asset.ribbon.iter().any(|(id,_)|id==key));if gear_skin_fixture {let texture=asset.generated_textures.get(key).unwrap();assert_eq!(wow_export_core::blp::Blp::parse(&texture.bytes).unwrap().decode(0,15).unwrap().as_raw(),&[10,20,30,255,20,125,30,191]);let fixed=asset.equipment_base_generated.get(key).unwrap();assert_eq!(wow_export_core::blp::Blp::parse(&fixed.bytes).unwrap().decode(0,15).unwrap().as_raw(),&[10,20,30,255,40,50,60,255]);}}
                                if shoulder_fixture {assert!(model.mesh.primitives[3].name.starts_with("attachment_49_"));assert!(model.mesh.primitives[4].name.starts_with("attachment_50_"));assert_eq!(model.mesh.vertices[6].position,[-2.,4.,0.]);assert_eq!(model.mesh.vertices[9].position,[2.,4.,0.]);}
                                if held_fixture {assert_eq!(asset.npc_creature_id,Some(13));assert!(model.mesh.primitives[3].name.starts_with("attachment_48_"));assert!(model.mesh.primitives[4].name.starts_with("attachment_49_"));assert!(model.mesh.primitives[5].name.starts_with("attachment_50_"));assert_eq!(model.mesh.vertices[6].position,[1.,1.,0.]);assert_eq!(model.mesh.vertices[9].position,[-1.,1.,0.]);assert_eq!(model.mesh.vertices[12].position,[3.,2.,0.]);}
                                if collection_fixture {assert_eq!(model.mesh.primitives[5].name,"collection_52_geoset_801_0");assert_eq!(model.mesh.vertices[12].position,[0.,0.,0.]);assert_eq!(model.mesh.vertices[12].weights,[128,127,0,0]);assert_eq!(model.mesh.vertices[12].joints,[1,0,0,0]);assert_eq!(model.mesh.primitives[5].materials[0].texture_ids,[47]);}}view.export_model(ModelFormat::Stl,Some(path.clone()),_cx);}
                                4 if gear_skin_fixture=>{assert_eq!(std::fs::read(path.join("file_42.stl")).unwrap().len(),184);view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);}
                                5 if gear_skin_fixture=>{let asset=view.inspected.as_ref().unwrap();let key=asset.generated_textures.keys().next().unwrap();assert_eq!(image::open(path.join(format!("texture_{key}.png"))).unwrap().into_rgba8().as_raw(),&[10,20,30,255,20,125,30,191]);view.toggle_npc_slot(0,_cx);}
                                6 if gear_skin_fixture=>{let asset=view.inspected.as_ref().unwrap();assert!(!view.npc_equipment_applied);assert_eq!(*asset.model.as_ref().unwrap().hidden,BTreeSet::from([1]));let texture=asset.generated_textures.values().next().unwrap();assert_eq!(wow_export_core::blp::Blp::parse(&texture.bytes).unwrap().decode(0,15).unwrap().as_raw(),&[10,20,30,255,40,50,60,255]);println!("NPC EQUIPMENT SKIN SMOKE PASS: actual DB2 component section, alpha overlay, OBJ PNG and per-slot reset");}
                                4 if held_fixture=>{assert_eq!(std::fs::read(path.join("file_42.stl")).unwrap().len(),334);assert_eq!(view.npc_slot_displays,std::collections::BTreeMap::from([(0,18),(100,19),(101,20)]));assert_eq!(view.npc_slot_enabled,BTreeSet::from([0,100,101]));view.toggle_npc_slot(0,_cx);}
                                5 if held_fixture=>{let model=view.inspected.as_ref().unwrap().model.as_ref().unwrap();assert_eq!(view.npc_slot_enabled,BTreeSet::from([100,101]));assert_eq!(model.mesh.primitives.len(),5);assert_eq!(model.mesh.vertices.len(),12);assert!(model.hidden.is_empty());assert!(model.mesh.primitives.iter().all(|p|!p.name.starts_with("attachment_45_")));view.toggle_npc_slot(100,_cx);}
                                6 if held_fixture=>{let model=view.inspected.as_ref().unwrap().model.as_ref().unwrap();assert_eq!(view.npc_slot_enabled,BTreeSet::from([101]));assert_eq!(model.mesh.primitives.len(),4);assert_eq!(model.mesh.vertices.len(),9);assert!(model.mesh.primitives.iter().all(|p|!p.name.starts_with("attachment_48_")));view.toggle_npc_slot(101,_cx);}
                                7 if held_fixture=>{let asset=view.inspected.as_ref().unwrap();assert!(!view.npc_equipment_applied);assert!(view.npc_slot_enabled.is_empty());assert_eq!(view.npc_slot_displays.len(),3);assert_eq!(asset.model.as_ref().unwrap().mesh.primitives.len(),2);assert!(asset.equipment_base.is_none());assert!(asset.ribbon.iter().all(|(id,_)|*id!=47));view.toggle_npc_slot(100,_cx);}
                                8 if held_fixture=>{let model=view.inspected.as_ref().unwrap().model.as_ref().unwrap();assert_eq!(view.npc_slot_enabled,BTreeSet::from([100]));assert_eq!(model.mesh.primitives.len(),3);assert_eq!(model.mesh.vertices.len(),6);assert!(model.mesh.primitives[2].name.starts_with("attachment_48_"));view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);}
                                9 if held_fixture=>{assert!(path.join("file_42.obj").is_file());assert!(std::fs::read_to_string(path.join("file_42.mtl")).unwrap().contains("map_Kd texture_47.png"));view.toggle_npc_equipment(_cx);}
                                10 if held_fixture=>{let asset=view.inspected.as_ref().unwrap();assert!(!view.npc_equipment_applied);assert!(view.npc_slot_enabled.is_empty());assert_eq!(asset.model.as_ref().unwrap().mesh.primitives.len(),2);assert!(asset.equipment_base.is_none());println!("NPC SLOT CHECKLIST SMOKE PASS: actual slot display entries, independent head and held model toggles, no duplicate geometry, OBJ and reset");}
                                4=>{assert_eq!(std::fs::read(path.join("file_42.stl")).unwrap().len(),if collection_fixture || held_fixture {334} else if shoulder_fixture {284} else if attachment_fixture {184} else {134});view.toggle_npc_equipment(_cx);}
                                6 if npc_appearance_fixture=>{let asset=view.inspected.as_ref().unwrap();let key=asset.generated_textures.keys().next().unwrap();assert!(std::fs::read_to_string(path.join("file_42.mtl")).unwrap().contains(&format!("map_Kd texture_{key}.png")));assert_eq!(image::open(path.join(format!("texture_{key}.png"))).unwrap().into_rgba8().as_raw(),&[10,20,30,255,40,50,60,255]);if helmet_fixture {println!("NPC HELMET VISIBILITY SMOKE PASS: exact female/race helmet rules hide hair and preserve other groups and fixed reset");}println!("NPC FIXED APPEARANCE SMOKE PASS: actual race/sex body, saved geoset choice, HD baked texture, equipment reset and OBJ PNG");}
                                _=>{assert!(!view.npc_equipment_applied);let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();if npc_appearance_fixture {assert_eq!(*model.hidden,BTreeSet::from([1]));assert_eq!(asset.generated_textures.len(),1);}else{assert!(model.hidden.is_empty());}assert_eq!(model.mesh.primitives.len(),if helmet_fixture {3} else {2});assert!(asset.equipment_base.is_none());assert!(asset.ribbon.iter().all(|(id,_)|*id!=47));if held_fixture {println!("NPC HELD ITEM SMOKE PASS: concrete creature AlwaysItem array, default appearance and original hand/shield attachment geometry");}
                                if collection_fixture {println!("NPC COLLECTION SMOKE PASS: actual DB2 collection, selected geoset, CRC bone remap, weights and STL");}
                                if shoulder_fixture {println!("NPC SHOULDER SMOKE PASS: actual race/sex and left/right component metadata, geometry and export");}
                                if attachment_fixture {println!("NPC ATTACHMENT SMOKE PASS: actual equipment DB2, bind coordinates, weights, replaceable texture, STL and reset");}println!("NPC EQUIPMENT SMOKE PASS: display slots, selected geoset, filtered STL and reset");if npc_appearance_fixture {view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);}}
                            }
                            catalog_step+=1;
                            if catalog_step<=if held_fixture {10} else if npc_appearance_fixture || gear_skin_fixture {6} else {5}{return false;}
                        } else if itemset_fixture {
                            match catalog_step {
                                0=>{view.load_catalog(CatalogKind::ItemSets,false,_cx);}
                                1=>{
                                    let catalog=view.catalog.as_ref().expect("DB2 item set catalog");
                                    assert_eq!(catalog.entries.len(),1);
                                    let entry=&catalog.entries[0];
                                    assert_eq!(entry.name,"Test Set");
                                    assert_eq!(entry.item_members,[16]);
                                    assert_eq!(entry.models,[42]);
                                    assert_eq!(entry.textures,[44]);
                                    view.inspect_variant(42,None,entry.textures.clone(),None,None,_cx);
                                }
                                2=>{assert_eq!(view.inspected.as_ref().unwrap().model.as_ref().unwrap().mesh.primitives.len(),2);view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);}
                                _=>{assert_eq!(&std::fs::read(path.join("file_42.glb")).unwrap()[..4],b"glTF");println!("ITEM SET SMOKE PASS: DB2 member, model and texture links, GLB");}
                            }
                            catalog_step+=1;
                            if catalog_step<=3{return false;}
                        } else if character_fixture && view.installation.as_ref().is_some_and(|p|p.join("definitions/ChrCustomizationCondModel.dbd").is_file()) {
                            match catalog_step {
                                0=>{view.load_catalog(CatalogKind::Characters,false,_cx);}
                                1=>{let entry=&view.catalog.as_ref().unwrap().entries[0];view.inspect_variant(42,None,entry.textures.clone(),entry.character_model.map(|m|(m,Some(entry.id))),None,_cx);}
                                2=>{let asset=view.inspected.as_ref().unwrap();assert!(asset.character_source.is_none());assert_eq!(asset.id,42);assert_eq!(view.character_choices.get(&0),Some(&0));view.open_player_item_picker(0,_cx);}
                                3=>{view.choose_player_item(0,101,_cx);}
                                4=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(model.mesh.vertices[3].position,[2.,4.,-3.]);assert_eq!(view.player_equipped.get(&0).unwrap().item_id,101);view.cycle_character_choice(0,_cx);}
                                5=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(asset.character_source.as_ref().unwrap().0,49);assert_eq!(asset.id,42);assert_ne!(asset.bytes,asset.character_source.as_ref().unwrap().1);assert_eq!(model.mesh.vertices[0].position[0],5.);assert_eq!(model.mesh.vertices[3].position,[7.,4.,-3.]);assert_eq!(view.player_equipped.get(&0).unwrap().item_id,101);assert_eq!(*model.hidden,BTreeSet::from([0]));view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);}
                                6=>{assert_eq!(&std::fs::read(path.join("file_49.glb")).unwrap()[..4],b"glTF");view.cycle_character_choice(0,_cx);}
                                7=>{let asset=view.inspected.as_ref().unwrap();assert!(asset.character_source.is_none());let model=asset.model.as_ref().unwrap();assert_eq!(model.mesh.vertices[0].position[0],0.);assert_eq!(model.mesh.vertices[3].position,[2.,4.,-3.]);assert_eq!(view.player_equipped.get(&0).unwrap().item_id,101);view.remove_player_item(0,_cx);}
                                _=>{assert!(view.player_equipped.is_empty());assert_eq!(view.inspected.as_ref().unwrap().model.as_ref().unwrap().mesh.vertices.len(),3);println!("CHARACTER CONDITIONAL MODEL SMOKE PASS: actual DB2 body swap and return, original RAW, equipment attachment reposition and GLB");}
                            }
                            catalog_step+=1;
                            if catalog_step<=8{return false;}
                        } else if character_fixture && view.installation.as_ref().is_some_and(|p|p.join("definitions/ChrCustomizationSkinnedModel.dbd").is_file()) {
                            match catalog_step {
                                0=>{view.load_catalog(CatalogKind::Characters,false,_cx);}
                                1=>{let entry=&view.catalog.as_ref().unwrap().entries[0];assert_eq!(entry.character_model,Some(13));view.inspect_variant(42,None,entry.textures.clone(),entry.character_model.map(|m|(m,Some(entry.id))),None,_cx);}
                                2=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(*model.hidden,BTreeSet::from([1]));assert!(asset.character_skinned.is_empty());view.cycle_character_choice(0,_cx);}
                                3=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(asset.character_skinned,std::collections::BTreeMap::from([(52,BTreeSet::from([801]))]));assert_eq!(*model.hidden,BTreeSet::from([0,1]));assert_eq!(model.mesh.primitives.len(),3);assert_eq!(model.mesh.primitives[2].name,"collection_52_geoset_801_0");assert_eq!(model.mesh.vertices[3].weights,[128,127,0,0]);assert_eq!(model.mesh.vertices[3].joints,[1,0,0,0]);assert_eq!(model.mesh.primitives[2].materials[0].texture_ids,[47]);view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);}
                                4=>{assert_eq!(&std::fs::read(path.join("file_42.glb")).unwrap()[..4],b"glTF");view.cycle_character_choice(0,_cx);}
                                _=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert!(asset.character_skinned.is_empty());assert!(model.hidden.is_empty());assert_eq!(model.mesh.primitives.len(),2);assert_eq!(model.mesh.vertices.len(),3);println!("CHARACTER SKINNED MODELS SMOKE PASS: actual DB2 external mesh, replaced base geosets, bone remap, direct material, GLB and reset");}
                            }
                            catalog_step+=1;
                            if catalog_step<=5{return false;}
                        } else if character_fixture {
                            let direct_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/ChrCustomizationMaterial.dbd").is_file());
                            let skin_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/ChrModelMaterial.dbd").is_file());
                            let player_equipment_fixture=view.installation.as_ref().is_some_and(|p|p.join("definitions/ItemSparse.dbd").is_file());
                            match catalog_step{
                                0=>{view.load_catalog(CatalogKind::Characters,false,_cx);}
                                1=>{
                                    let entry=&view.catalog.as_ref().unwrap().entries[0];
                                    assert_eq!(entry.name,"Test Race / Male");assert_eq!(entry.character_model,Some(13));
                                    view.inspect_variant(42,None,entry.textures.clone(),entry.character_model.map(|model|(model,Some(entry.id))),None,_cx);
                                }
                                2=>{assert_eq!(view.inspected.as_ref().unwrap().model.as_ref().unwrap().mesh.primitives.len(),2);assert!(!view.character_options.is_empty());assert_eq!(view.character_choices.get(&0),Some(&0));assert_eq!(*view.inspected.as_ref().unwrap().model.as_ref().unwrap().hidden,BTreeSet::from([1]));println!("CHARACTER DEFAULT OPTIONS SMOKE PASS: model automatically loads real default customization choices");}
                                3=>{assert_eq!(view.character_options[0].name,"Hair");if direct_fixture {assert_eq!(view.character_choices.get(&1),Some(&0));view.cycle_character_choice(1,_cx);}}
                                4=>{assert_eq!(*view.inspected.as_ref().unwrap().model.as_ref().unwrap().hidden,BTreeSet::from([1]));view.cycle_character_choice(0,_cx);}
                                5=>{let asset=view.inspected.as_ref().unwrap();assert_eq!(*asset.model.as_ref().unwrap().hidden,BTreeSet::from([0]));if skin_fixture {assert_eq!(asset.generated_textures.len(),1);let (key,texture)=asset.generated_textures.iter().next().unwrap();assert_eq!(texture.texture_type,1);assert_eq!(asset.model.as_ref().unwrap().mesh.primitives[1].materials[0].texture_ids,[*key]);assert_eq!(wow_export_core::blp::Blp::parse(&texture.bytes).unwrap().decode(0,15).unwrap().as_raw(),&[100,20,10,255,100,20,10,255]);view.cycle_character_choice(1,_cx);}else if direct_fixture {assert!(asset.character_direct.is_empty());assert_eq!(asset.model.as_ref().unwrap().mesh.primitives[1].materials[0].texture_ids,[44]);assert_eq!(view.character_options[1].name,"Eyes");assert!(view.character_options[1].choices[0].supported());view.cycle_character_choice(1,_cx);}else{view.export_model(ModelFormat::Stl,Some(path.clone()),_cx);}}
                                9 if player_equipment_fixture=>{let asset=view.inspected.as_ref().unwrap();assert_eq!(asset.character_race_entry,Some(15));assert!(asset.model.as_ref().unwrap().hidden.is_empty());view.open_player_item_picker(0,_cx);}
                                10 if player_equipment_fixture=>{let items=view.player_items.as_ref().unwrap();let helm=items.iter().find(|item|item.id==101).unwrap();assert_eq!(helm.name,"Test Helm");assert_eq!(helm.quality,3);assert_eq!(helm.slots,[0]);assert_eq!(helm.modifiers,[0,1]);assert_eq!(view.player_picker_slot,Some(0));view.choose_player_item(0,101,_cx);}
                                11 if player_equipment_fixture=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(view.player_equipped.get(&0).unwrap().modifier,0);assert_eq!(model.mesh.primitives.len(),3);assert_eq!(model.mesh.vertices.len(),6);assert!(model.mesh.primitives[2].name.starts_with("attachment_46_"));assert!(asset.equipment_base.is_some());view.cycle_player_skin(0,_cx);}
                                12 if player_equipment_fixture=>{let model=view.inspected.as_ref().unwrap().model.as_ref().unwrap();assert_eq!(view.player_equipped.get(&0).unwrap().modifier,1);assert_eq!(model.mesh.primitives.len(),3);assert_eq!(model.mesh.vertices.len(),6);assert!(model.mesh.primitives[2].name.starts_with("attachment_48_"));view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);}
                                13 if player_equipment_fixture=>{assert_eq!(&std::fs::read(path.join("file_42.glb")).unwrap()[..4],b"glTF");view.cycle_character_choice(0,_cx);}
                                14 if player_equipment_fixture=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(view.player_equipped.get(&0).unwrap().modifier,1);assert_eq!(*model.hidden,BTreeSet::from([1]));assert_eq!(model.mesh.vertices.len(),6);assert!(model.mesh.primitives[2].name.starts_with("attachment_48_"));view.remove_player_item(0,_cx);}
                                15 if player_equipment_fixture=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert!(view.player_equipped.is_empty());assert!(asset.equipment_base.is_none());assert_eq!(model.mesh.primitives.len(),2);assert_eq!(*model.hidden,BTreeSet::from([1]));println!("PLAYER EQUIPMENT SMOKE PASS: actual item picker, default and alternate appearance, GLB, customization with equipped item, and remove");}
                                6 if skin_fixture=>{let asset=view.inspected.as_ref().unwrap();let (key,texture)=asset.generated_textures.iter().next().unwrap();assert_eq!(wow_export_core::blp::Blp::parse(&texture.bytes).unwrap().decode(0,15).unwrap().as_raw(),&[100,20,10,255,50,110,5,255]);assert_eq!(asset.model.as_ref().unwrap().textures.get(key).unwrap().as_raw(),&[100,20,10,255,50,110,5,255]);assert!(asset.ribbon.iter().any(|(id,_)|id==key));view.preview_ribbon_texture(*key,_cx);}
                                7 if skin_fixture=>{let (_,texture)=view.inspected.as_ref().unwrap().ribbon_texture.as_ref().unwrap();assert_eq!((texture.width,texture.height),(2,1));view.export_ribbon_texture(Some(path.join("generated-skin.png")),_cx);}
                                8 if skin_fixture=>{assert_eq!(image::open(path.join("generated-skin.png")).unwrap().into_rgba8().as_raw(),&[100,20,10,255,50,110,5,255]);view.close_ribbon_texture(_cx);view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);}
                                9 if skin_fixture=>{let asset=view.inspected.as_ref().unwrap();let key=asset.generated_textures.keys().next().unwrap();assert!(std::fs::read_to_string(path.join("file_42.mtl")).unwrap().contains(&format!("map_Kd texture_{key}.png")));assert_eq!(image::open(path.join(format!("texture_{key}.png"))).unwrap().into_rgba8().as_raw(),&[100,20,10,255,50,110,5,255]);view.cycle_character_choice(1,_cx);}
                                10 if skin_fixture=>{let asset=view.inspected.as_ref().unwrap();let texture=asset.generated_textures.values().next().unwrap();assert_eq!(wow_export_core::blp::Blp::parse(&texture.bytes).unwrap().decode(0,15).unwrap().as_raw(),&[100,20,10,255,100,20,10,255]);view.cycle_character_choice(0,_cx);}
                                11 if skin_fixture=>{let asset=view.inspected.as_ref().unwrap();assert!(asset.generated_textures.is_empty());assert!(asset.character_skin_layers.is_empty());assert!(asset.model.as_ref().unwrap().hidden.is_empty());assert_eq!(asset.model.as_ref().unwrap().mesh.primitives[0].materials[0].texture_ids,[44]);println!("CHARACTER SKIN SMOKE PASS: actual model layout/section/alpha blend, generated ribbon PNG, OBJ/MTL texture and reset");}
                                6 if direct_fixture=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert_eq!(asset.character_direct.get(&9),Some(&45));assert_eq!(model.mesh.primitives[1].materials[0].texture_ids,[45]);assert_eq!(*model.hidden,BTreeSet::from([0]));assert!(asset.ribbon.iter().any(|(id,_)|*id==45));view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);}
                                7 if direct_fixture=>{assert!(std::fs::read_to_string(path.join("file_42.mtl")).unwrap().contains("map_Kd texture_45.png"));assert!(path.join("texture_45.png").is_file());view.cycle_character_choice(1,_cx);}
                                8 if direct_fixture=>{let asset=view.inspected.as_ref().unwrap();let model=asset.model.as_ref().unwrap();assert!(asset.character_direct.is_empty());assert_eq!(model.mesh.primitives[1].materials[0].texture_ids,[44]);assert_eq!(*model.hidden,BTreeSet::from([0]));assert!(asset.ribbon.iter().all(|(id,_)|*id!=45));view.cycle_character_choice(0,_cx);}
                                6=>{assert_eq!(std::fs::read(path.join("file_42.stl")).unwrap().len(),134);view.cycle_character_choice(0,_cx);}
                                _=>{assert!(view.inspected.as_ref().unwrap().model.as_ref().unwrap().hidden.is_empty());if direct_fixture {println!("CHARACTER MATERIAL SMOKE PASS: actual DB2, related choice gating, texture ribbon, OBJ/MTL PNG and reset");}else{println!("CHARACTER SMOKE PASS: race/model, DBD options, two geoset choices, filtered STL and reset");}}
                            }
                            catalog_step+=1;
                            if catalog_step<=if player_equipment_fixture {15} else if skin_fixture {11} else if direct_fixture {9} else {7}{return false;}
                        } else {
                        if view.installation.as_ref().is_some_and(|p|p.join("collision.fixture").is_file())&&catalog_step==3&&collision_step<2 {
                            if collision_step==0 {
                                view.model_export_collision=true;let output=path.join("collision");std::fs::create_dir(&output).unwrap();view.export_model(ModelFormat::Obj,Some(output),_cx);
                            }else{
                                let directory=path.join("collision");
                                let phys=std::fs::read_to_string(directory.join("file_42.phys.obj")).unwrap();
                                let vertices=phys.lines().filter_map(|line|line.strip_prefix("v ")).map(|line|line.split_whitespace().map(|n|n.parse::<f32>().unwrap()).collect::<Vec<_>>()).collect::<Vec<_>>();
                                assert_eq!(vertices,[vec![0.,0.,0.],vec![2.,0.,0.],vec![0.,0.,-3.]]);
                                assert_eq!(phys.lines().filter(|line|line.starts_with("f ")).count(),1);assert!(phys.contains("g Collision"));assert!(directory.join("file_42.obj").is_file());assert!(directory.join("file_42.mtl").is_file());
                                view.model_export_collision=false;println!("M2 COLLISION SMOKE PASS: actual M2 bounding arrays, transformed positions, face normals and separate PHY OBJ");
                            }
                            collision_step+=1;return false;
                        }
                        if view.installation.as_ref().is_some_and(|p|p.join("data-cross-page.fixture").is_file())&&catalog_step>=6{
                            match catalog_step{
                                6=>{let page=view.inspected.as_ref().unwrap().data.as_ref().unwrap().table.as_ref().unwrap();assert_eq!(page.rows.len(),32);assert_eq!(page.rows[0],["7","Test Chair","42"]);view.toggle_data_row(0,_cx);view.change_data_page(1,_cx);}
                                7=>{let page=view.inspected.as_ref().unwrap().data.as_ref().unwrap().table.as_ref().unwrap();assert_eq!(page.rows[0],["39","Extra 32","0"]);assert_eq!(page.selected_count(),1);view.toggle_data_row(0,_cx);view.data_query="CHAIR".into();view.apply_data_filter(_cx);}
                                8=>{let page=view.inspected.as_ref().unwrap().data.as_ref().unwrap().table.as_ref().unwrap();assert_eq!(page.rows.len(),1);assert!(page.is_selected(0));assert_eq!(page.selected_count(),2);view.export_selected_rows(Some(path.join("cross-page.csv")),_cx);}
                                9=>{assert_eq!(std::fs::read_to_string(path.join("cross-page.csv")).unwrap(),"ID;Name_lang;ModelFileDataID\n7;Test Chair;42\n39;Extra 32;0\n");view.export_rows(true,Some(path.join("cross-page.sql")),_cx);}
                                10=>{let sql=std::fs::read_to_string(path.join("cross-page.sql")).unwrap();assert!(sql.contains("(7, 'Test Chair', 42)"));assert!(sql.contains("(39, 'Extra 32', 0)"));assert!(!sql.contains("DROP TABLE"));assert!(!view.data_sql_ddl);view.data_sql_ddl=true;view.export_rows(true,Some(path.join("selected-ddl.sql")),_cx);}
                                11=>{let sql=std::fs::read_to_string(path.join("selected-ddl.sql")).unwrap();assert!(sql.starts_with("DROP TABLE IF EXISTS"));assert!(sql.contains("CREATE TABLE"));assert!(sql.contains("`ID` INT UNSIGNED NOT NULL"));assert!(sql.contains("`Name_lang` TEXT"));assert!(sql.contains("PRIMARY KEY (`ID`)"));assert!(sql.contains("(39, 'Extra 32', 0)"));view.export_all_sql(Some(path.join("all-ddl.sql")),_cx);}
                                12=>{let sql=std::fs::read_to_string(path.join("all-ddl.sql")).unwrap();assert!(sql.contains("CREATE TABLE"));assert!(sql.contains("(71, 'Extra 64', 0);"));assert_eq!(sql.matches("DROP TABLE").count(),1);println!("DATA DDL SMOKE PASS: explicit selected/all table schema, default INSERT-only");view.data_sql_ddl=false;view.toggle_data_row(0,_cx);view.data_query.clear();view.apply_data_filter(_cx);}
                                13=>{let page=view.inspected.as_ref().unwrap().data.as_ref().unwrap().table.as_ref().unwrap();assert_eq!(page.selected_count(),1);assert!(!page.is_selected(0));view.change_data_page(1,_cx);}
                                14=>{let page=view.inspected.as_ref().unwrap().data.as_ref().unwrap().table.as_ref().unwrap();assert!(page.is_selected(0));view.clear_data_selection(_cx);assert_eq!(view.inspected.as_ref().unwrap().data.as_ref().unwrap().table.as_ref().unwrap().selected_count(),0);view.data_query="Name_lang:\"Extra 32\" ModelFileDataID:0".into();view.apply_data_filter(_cx);}
                                15=>{let page=view.inspected.as_ref().unwrap().data.as_ref().unwrap().table.as_ref().unwrap();assert_eq!(page.rows.len(),1);assert_eq!(page.rows[0],["39","Extra 32","0"]);view.toggle_data_row(0,_cx);view.data_query="Name_lang:\"^Extra 3[2-4]$\"".into();view.toggle_data_regex(_cx);}
                                16=>{let page=view.inspected.as_ref().unwrap().data.as_ref().unwrap().table.as_ref().unwrap();assert_eq!(page.rows.len(),3);assert!(page.is_selected(0));assert_eq!(page.selected_count(),1);view.data_query.clear();view.toggle_data_regex(_cx);}
                                _=>{assert_eq!(view.inspected.as_ref().unwrap().data.as_ref().unwrap().table.as_ref().unwrap().selected_count(),1);assert!(!view.prefs.regex_filters);view.clear_data_selection(_cx);println!("DATA CROSS PAGE SMOKE PASS: 65 rows, stable WDC IDs, column filters and regex, CSV/SQL and clear");window.remove_window();return true;}
                            }
                            catalog_step+=1;return false;
                        }
                        match catalog_step{
                            0=>{
                                view.load_catalog(CatalogKind::Decor,false,_cx);
                            }
                            1=>{
                                let catalog=view.catalog.as_ref().expect("DB2 decor catalog");
                                assert_eq!(catalog.entries.len(),1);
                                let entry=&catalog.entries[0];
                                assert_eq!(entry.name,"Test Chair");
                                assert_eq!(entry.models,[42]);
                                view.inspect_variant(42,None,Vec::new(),None,None,_cx);
                            }
                            2=>{
                                assert_eq!(view.inspected.as_ref().unwrap().model.as_ref().unwrap().mesh.triangle_count(),1);
                                assert!(!view.inspected.as_ref().unwrap().model.as_ref().unwrap().textures.is_empty());
                                view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);
                            }
                            3=>{
                                assert_eq!(&std::fs::read(path.join("file_42.glb")).unwrap()[..4],b"glTF");
                                println!("CATALOG SMOKE PASS: typed HouseDecor DB2 -> local DBD -> named model -> GLB");
                                if view.installation.as_ref().unwrap().join("definitions/manifest.json").is_file(){view.listfile=None;}
                                view.select_category(ui_nav::Category::Data,_cx);
                            }
                            4=>{assert_eq!(view.display_ids(),[45]);assert!(view.resource_label(45).eq_ignore_ascii_case("HouseDecor"));view.search_query="housedecor".into();view.apply_filter(_cx);}
                            5=>{assert_eq!(view.display_ids(),[45]);view.inspect_resource(45,_cx);}
                            6=>{let asset=view.inspected.as_ref().unwrap();assert!(asset.schema.is_some());let data=asset.data.as_ref().unwrap();assert!(data.csv);assert_eq!(data.table.as_ref().unwrap().rows[0],["7","Test Chair","42"]);view.data_query="CHAIR".into();view.apply_data_filter(_cx);}
                            7=>{assert_eq!(view.inspected.as_ref().unwrap().data.as_ref().unwrap().table.as_ref().unwrap().rows.len(),1);view.toggle_data_row(0,_cx);view.export_selected_rows(Some(path.join("selected.csv")),_cx);}
                            8=>{assert_eq!(std::fs::read_to_string(path.join("selected.csv")).unwrap(),"ID;Name_lang;ModelFileDataID
7;Test Chair;42
");view.export_asset(ExportFormat::Csv,Some(path.join("auto-data.csv")),_cx);}
                            9=>{assert!(std::fs::read_to_string(path.join("auto-data.csv")).unwrap().contains("ID;"));view.export_rows(true,Some(path.join("selected.sql")),_cx);}
                            10=>{view.export_all_sql(Some(path.join("all.sql")),_cx);}
                            _=>{let selected=std::fs::read_to_string(path.join("selected.sql")).unwrap();assert_eq!(selected,std::fs::read_to_string(path.join("all.sql")).unwrap());assert!(selected.contains("INSERT INTO"));assert!(selected.contains("(7, 'Test Chair', 42);"));println!("DATA AUTO DBD SMOKE PASS: category, typed preview, CSV, SQL");}
                        }
                        catalog_step+=1;
                        if catalog_step<=11{return false} }
                    }
                    if let Some(path) = map_output.as_ref() {
                        use wow_export_core::terrain::HeightFormat;
                        use map_export::{MapExport,MapTile};
                        let asset=view.inspected.as_ref().expect("map asset");
                        if view.installation.as_ref().is_some_and(|p|p.join("minimap.fixture").is_file())&&minimap_step<3{
                            let (wdt,_)=asset.map.as_ref().unwrap();let preview=asset.minimap.as_ref().unwrap();assert_eq!((preview.loaded,preview.missing,preview.next),(2,0,2));assert_eq!(preview.tile_pixel(wdt.tiles[0]),[10,20,230,255]);assert_eq!(preview.tile_pixel(wdt.tiles[1]),[10,20,230,255]);
                            if minimap_step==0{let ids=wdt.tiles.iter().map(|t|t.root_adt).collect::<Vec<_>>();for id in ids{view.toggle_map_tile(id,_cx);}view.export_minimap_tiles(Some(path.clone()),_cx);}
                            else if minimap_step==1{for name in ["map03_02.png","map04_02.png"]{let image=image::open(path.join(name)).unwrap().to_rgba8();assert_eq!(image.dimensions(),(512,512));assert!(image.pixels().all(|p|p.0==[230,20,10,255]));}view.export_stitched_minimap(Some(path.clone()),_cx);}
                            else{
                                let hash=format!("{:x}",md5::compute("194,258"));
                                let stem=format!("SyntheticValley_{}",&hash[..8]);
                                let image=image::open(path.join(format!("{stem}.png"))).unwrap().to_rgba8();
                                assert_eq!(image.dimensions(),(1024,512));assert!(image.pixels().all(|p|p.0==[230,20,10,255]));
                                let meta:serde_json::Value=serde_json::from_slice(&std::fs::read(path.join(format!("{stem}.json"))).unwrap()).unwrap();
                                assert_eq!(meta["map_id"],100);assert_eq!(meta["map_name"],"Synthetic Valley");assert_eq!(meta["tiles"]["min_x"],3);assert_eq!(meta["tiles"]["min_y"],2);assert_eq!(meta["image"]["width"],1024);assert!((meta["corners"]["top_left"]["world_x"].as_f64().unwrap()-16000.).abs()<0.001);
                                view.map_selected.clear();println!("MINIMAP SMOKE PASS: automatic MAID and original named path, individual and stitched 512px tiles, original MD5 and world coordinates");
                            }
                            minimap_step+=1;return false;
                        }
                        if view.installation.as_ref().is_some_and(|p|p.join("raw-map.fixture").is_file())&&raw_map_step<2{
                            if raw_map_step==0{
                                let (wdt,_)=asset.map.as_ref().unwrap();
                                assert_eq!(wdt.auxiliary[0],52);
                                assert_eq!((wdt.tiles[0].obj1_adt,wdt.tiles[0].lod_adt),(50,51));
                                assert_eq!((wdt.tiles[1].root_adt,wdt.tiles[1].obj1_adt,wdt.tiles[1].lod_adt),(44,53,54));
                                let ids=wdt.tiles.iter().map(|t|t.root_adt).collect::<Vec<_>>();
                                for id in ids{view.toggle_map_tile(id,_cx);}
                                view.export_map(MapExport::Raw,Some(path.clone()),_cx);
                            }else{
                                let cancel=std::sync::atomic::AtomicBool::new(false);
                                let build=view.active_build.as_ref().unwrap();
                                for (name,id) in [("asset.wdt",42),("asset_lgt.wdt",52),("asset_2_3.adt",43),("asset_2_4.adt",44),("asset_2_3_tex0.adt",45),("asset_2_4_tex0.adt",45),("asset_2_3_obj0.adt",47),("asset_2_4_obj0.adt",47),("asset_2_3_obj1.adt",50),("asset_2_3_lod.adt",51),("asset_2_4_obj1.adt",53),("asset_2_4_lod.adt",54)]{
                                    assert_eq!(std::fs::read(path.join(name)).unwrap(),build.read_file(id,view.locale,&cancel).unwrap());
                                }
                                assert!(view.export_status.as_ref().unwrap().render(i18n::Language::English).contains("Unavailable or skipped files: 0"));
                                view.map_selected.clear();
                                println!("ADT RAW SMOKE PASS: MAID and named fallback, both split tiles, OBJ1/LOD, WDT auxiliary, byte-exact 12 files");
                            }
                            raw_map_step+=1;return false;
                        }
                        if view.installation.as_ref().is_some_and(|p|p.join("quality.fixture").is_file())&&quality_step<5{
                            use map_export::{TextureQuality,TerrainOptions};
                            match quality_step{
                                0=>{let ids=asset.map.as_ref().unwrap().0.tiles.iter().map(|t|t.root_adt).collect::<Vec<_>>();for id in ids{view.toggle_map_tile(id,_cx);}view.prefs.remember_terrain(TerrainOptions{texture:TextureQuality::Diffuse1k,height_resolution:128});let output=path.join("quality-height");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Height(HeightFormat::Gray16),Some(output),_cx);}
                                1=>{let left=image::open(path.join("quality-height/adt_2_3_height16.png")).unwrap().to_luma16();let right=image::open(path.join("quality-height/adt_2_4_height16.png")).unwrap().to_luma16();assert_eq!(left.dimensions(),(128,128));for y in 0..128{assert_eq!(left.get_pixel(127,y),right.get_pixel(0,y));}view.map_selected.clear();view.toggle_map_tile(43,_cx);view.prefs.remember_terrain(TerrainOptions{texture:TextureQuality::None,height_resolution:128});let output=path.join("quality-none");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Scene,Some(output),_cx);}
                                2=>{assert!(path.join("quality-none/adt_2_3/adt_2_3.obj").is_file());assert!(!path.join("quality-none/adt_2_3/tex_adt_2_3.png").exists());view.prefs.remember_terrain(TerrainOptions{texture:TextureQuality::Minimap,height_resolution:128});let output=path.join("quality-minimap");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Scene,Some(output),_cx);}
                                3=>{let image=image::open(path.join("quality-minimap/adt_2_3/tex_adt_2_3.png")).unwrap().into_rgba8();assert_eq!(image.dimensions(),(512,512));assert!(image.pixels().all(|p|p.0==[230,20,10,255]));view.prefs.remember_terrain(TerrainOptions{texture:TextureQuality::Diffuse4k,height_resolution:128});let output=path.join("quality-medium");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Scene,Some(output),_cx);}
                                _=>{let image=image::open(path.join("quality-medium/adt_2_3/tex_adt_2_3.png")).unwrap().into_rgba8();assert_eq!(image.dimensions(),(4096,4096));assert_eq!(image.get_pixel(256,1).0,[230,20,10,255]);view.prefs.remember_terrain(TerrainOptions::default());view.map_selected.clear();println!("TERRAIN QUALITY SMOKE PASS: 128 height seam, geometry-only, original minimap 512 and 4K CPU atlas");}
                            }
                            quality_step+=1;return false;
                        }
                        if view.installation.as_ref().is_some_and(|p|p.join("alpha-map.fixture").is_file())&&alpha_map_step<3{
                            if alpha_map_step==0{
                                view.toggle_map_tile(43,_cx);
                                view.prefs.remember_terrain(map_export::TerrainOptions{texture:map_export::TextureQuality::AlphaMaps,height_resolution:1024});
                                let output=path.join("alpha");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Scene,Some(output),_cx);
                            }else if alpha_map_step==1{
                                let dir=path.join("alpha/adt_2_3");
                                let png=image::open(dir.join("tex_2_3_0.png")).unwrap().into_rgba8();
                                assert_eq!(png.dimensions(),(64,64));assert_eq!(png.get_pixel(0,0).0,[32,0,0,255]);assert_eq!(png.get_pixel(63,0).0,[77,0,0,255]);assert_eq!(png.get_pixel(63,63).0,[99,0,0,255]);
                                let meta:serde_json::Value=serde_json::from_slice(&std::fs::read(dir.join("tex_2_3_0.json")).unwrap()).unwrap();
                                assert_eq!(meta["layers"][1]["scale"],4.);assert_eq!(meta["layers"][1]["heightScale"],0.25);assert_eq!(meta["layers"][1]["heightOffset"],0.75);assert_eq!(meta["layers"][1]["heightFileDataID"],51);assert_eq!(meta["layers"][1]["channelIndex"],0);assert_eq!(meta["vertexColors"][0],16909060);
                                assert!(dir.join("textures/file_46.png").is_file());assert!(dir.join("textures/file_50.png").is_file());assert!(dir.join("textures/file_51.png").is_file());
                                assert!(std::fs::read_to_string(dir.join("adt_2_3.obj")).unwrap().contains("usemtl tex_2_3_0"));
                                assert!(std::fs::read_to_string(dir.join("adt_2_3.mtl")).unwrap().contains("map_Kd tex_2_3_0.png"));
                                assert!(dir.join("tex_2_3_255.json").is_file());
                                view.prefs.remember_terrain(map_export::TerrainOptions{texture:map_export::TextureQuality::CombinedAlphaMaps,height_resolution:1024});
                                let output=path.join("combined-alpha");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Scene,Some(output),_cx);
                            }else{
                                let dir=path.join("combined-alpha/adt_2_3");
                                let png=image::open(dir.join("tex_2_3.png")).unwrap().into_rgba8();
                                assert_eq!(png.dimensions(),(1024,1024));assert_eq!(png.get_pixel(0,0).0,[32,0,0,255]);assert_eq!(png.get_pixel(63,0).0,[77,0,0,255]);assert_eq!(png.get_pixel(63,63).0,[99,0,0,255]);assert_eq!(png.get_pixel(64,0).0,[0,0,0,255]);
                                let meta:serde_json::Value=serde_json::from_slice(&std::fs::read(dir.join("tex_2_3.json")).unwrap()).unwrap();
                                assert_eq!(meta["layers"][1]["chunkIndex"],0);assert_eq!(meta["layers"][1]["heightFileDataID"],51);assert_eq!(meta["layers"][2]["chunkIndex"],1);assert_eq!(meta["layers"].as_array().unwrap().last().unwrap()["chunkIndex"],255);
                                assert_eq!(meta["vertexColors"][0]["chunkIndex"],0);assert_eq!(meta["vertexColors"][0]["shading"][0],16909060);
                                let mtl=std::fs::read_to_string(dir.join("adt_2_3.mtl")).unwrap();assert_eq!(mtl.matches("newmtl ").count(),1);assert!(mtl.contains("map_Kd tex_2_3.png"));
                                assert!(std::fs::read_to_string(dir.join("adt_2_3.obj")).unwrap().contains("usemtl tex_2_3\n"));assert!(!dir.join("tex_2_3_0.png").exists());
                                view.prefs.remember_terrain(map_export::TerrainOptions::default());view.map_selected.clear();
                                println!("ALPHA MAP SMOKE PASS: actual MCAL/MTXP/MCCV, split and combined RGBA, exact edges, layer and shading metadata");
                            }
                            alpha_map_step+=1;return false;
                        }
                        if view.installation.as_ref().is_some_and(|p|p.join("shaded-map.fixture").is_file())&&shaded_step<2{
                            if shaded_step==0{
                                view.toggle_map_tile(43,_cx);
                                view.prefs.remember_terrain(map_export::TerrainOptions{texture:map_export::TextureQuality::Shaded1k,height_resolution:1024});
                                let output=path.join("shaded");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Scene,Some(output),_cx);
                            }else{
                                let image=image::open(path.join("shaded/adt_2_3/tex_adt_2_3.png")).unwrap().into_rgba8();
                                assert_eq!(image.dimensions(),(1024,1024));assert_eq!(image.get_pixel(5,5).0,[23,4,208,255]);assert_eq!(image.get_pixel(66,1).0,[230,20,10,255]);
                                view.prefs.remember_terrain(map_export::TerrainOptions::default());view.map_selected.clear();
                                println!("TERRAIN SHADER SMOKE PASS: actual height alpha, MTXP height scale and MCCV BGRA shading with original competitive weights");
                            }
                            shaded_step+=1;return false;
                        }
                        if view.installation.as_ref().is_some_and(|p|p.join("split-map.fixture").is_file())&&split_step<3{
                            use map_export::{TerrainOptions,TextureQuality};
                            if split_step==0{
                                view.toggle_map_tile(43,_cx);
                                view.prefs.remember_terrain(TerrainOptions{texture:TextureQuality::Shaded8k,height_resolution:1024});
                                let output=path.join("split8");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Scene,Some(output),_cx);
                            }else{
                                let (name,res)=if split_step==1{("split8",512)}else{("split16",1024)};
                                let dir=path.join(name).join("adt_2_3");
                                let first=image::open(dir.join("tex_2_3_0.png")).unwrap().into_rgba8();
                                let second=image::open(dir.join("tex_2_3_1.png")).unwrap().into_rgba8();
                                assert_eq!(first.dimensions(),(res,res));assert_eq!(second.dimensions(),(res,res));
                                assert_eq!(first.get_pixel(res*5/64,res*5/64).0,[23,4,208,255]);
                                assert_eq!(second.get_pixel(1,1).0,[230,20,10,255]);
                                assert!(!dir.join("tex_adt_2_3.png").exists());assert!(!dir.join("tex_2_3_2.png").exists());
                                let mtl=std::fs::read_to_string(dir.join("adt_2_3.mtl")).unwrap();
                                assert!(mtl.contains("map_Kd tex_2_3_0.png"));assert!(mtl.contains("map_Kd tex_2_3_1.png"));assert!(!mtl.contains("map_Kd tex_2_3_2.png"));
                                assert!(std::fs::read_to_string(dir.join("adt_2_3.obj")).unwrap().contains("usemtl tex_2_3_0"));
                                if split_step==1{
                                    view.prefs.remember_terrain(TerrainOptions{texture:TextureQuality::Shaded16k,height_resolution:1024});
                                    let output=path.join("split16");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Scene,Some(output),_cx);
                                }else{
                                    view.prefs.remember_terrain(TerrainOptions::default());view.map_selected.clear();
                                    println!("SPLIT TERRAIN SMOKE PASS: 8K/16K 512/1024 chunk PNGs, exact shading, local materials, missing chunk and no full atlas");
                                }
                            }
                            split_step+=1;return false;
                        }
                        if view.installation.as_ref().is_some_and(|p|p.join("gameobjects.fixture").is_file())&&game_object_step<2{
                            if game_object_step==0{
                                view.map_include_m2=false;view.map_include_wmo=false;view.map_include_game_objects=true;
                                let ids=asset.map.as_ref().unwrap().0.tiles.iter().map(|t|t.root_adt).collect::<Vec<_>>();
                                for id in ids{view.toggle_map_tile(id,_cx);}
                                let dir=path.join("game-objects");std::fs::create_dir(&dir).unwrap();view.export_map(MapExport::Scene,Some(dir),_cx);
                            }else{
                                let d=path.join("game-objects");
                                let a=std::fs::read_to_string(d.join("adt_2_3/adt_2_3_ModelPlacementInformation.csv")).unwrap();
                                let b=std::fs::read_to_string(d.join("adt_2_4/adt_2_4_ModelPlacementInformation.csv")).unwrap();
                                assert_eq!(a.lines().count(),2);assert_eq!(b.lines().count(),2);
                                assert!(a.contains("models/file_48.obj;15200;15600;10;0.7;0.1;0.2;0.3;1.25;9001;gobj;48;0;"));
                                assert!(b.contains("models/file_48.obj;14600;15600;12;0;0;0;1;2;9002;gobj;48;0;"));
                                assert!(d.join("adt_2_3/models/file_48.obj").is_file());assert!(!a.contains("9003")&&!a.contains("9004"));
                                view.map_include_m2=true;view.map_include_wmo=true;view.map_include_game_objects=false;view.map_selected.clear();
                                println!("MAP GAME OBJECTS SMOKE PASS: actual DB2 OwnerID/DisplayID/Pos/Rot/Scale, two tile bounds, model OBJ and gobj quaternion CSV, ordinary ADT options");
                            }
                            game_object_step+=1;return false;
                        }
                        if view.installation.as_ref().is_some_and(|p|p.join("map-options.fixture").is_file())&&map_options_step<3 {
                            match map_options_step {
                                0=>{view.toggle_map_tile(43,_cx);view.model_export_collision=true;let output=path.join("scene-full");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Scene,Some(output),_cx);}
                                1=>{let d=path.join("scene-full/adt_2_3");assert_eq!(std::fs::read_to_string(d.join("adt_2_3.obj")).unwrap().lines().filter(|line|line.starts_with("f ")).count(),65520);assert!(d.join("liquid_2_3.json").is_file());assert!(d.join("models/file_48.phys.obj").is_file());view.map_include_holes=false;view.map_include_liquid=false;view.model_export_collision=false;let output=path.join("scene-flat");std::fs::create_dir(&output).unwrap();view.export_map(MapExport::Scene,Some(output),_cx);}
                                _=>{let d=path.join("scene-flat/adt_2_3");assert_eq!(std::fs::read_to_string(d.join("adt_2_3.obj")).unwrap().lines().filter(|line|line.starts_with("f ")).count(),65536);assert!(!d.join("liquid_2_3.json").exists());assert!(!d.join("models/file_48.phys.obj").exists());assert!(d.join("models/file_48.obj").is_file());view.map_include_holes=true;view.map_include_liquid=true;view.map_selected.clear();println!("MAP SCENE OPTIONS SMOKE PASS: real ADT hole, filled mesh, liquid sidecar toggle and optional child collision OBJ");}
                            }
                            map_options_step+=1;return false;
                        }
                        match map_step {
                            0 => {
                                let (wdt,_)=asset.map.as_ref().expect("WDT preview");
                                assert_eq!(wdt.tiles.len(),2);
                                let ids=wdt.tiles.iter().map(|t|t.root_adt).collect::<Vec<_>>();
                                view.set_map_zoom(2,_cx);for id in ids{view.toggle_map_tile(id,_cx);}
                                assert_eq!(view.map_selected.len(),2);assert_eq!(view.map_zoom,2);
                                view.export_map(MapExport::Height(HeightFormat::Gray16),Some(path.clone()),_cx);
                            }
                            1 => {
                                let left=image::open(path.join("adt_2_3_height16.png")).unwrap().to_luma16();
                                let right=image::open(path.join("adt_2_4_height16.png")).unwrap().to_luma16();
                                assert_eq!(left.dimensions(),(1024,1024));
                                for y in 0..1024 {assert_eq!(left.get_pixel(1023,y),right.get_pixel(0,y));}
                                let (wdt,_)=asset.map.as_ref().unwrap();
                                let entry=MapTile{map_id:asset.id,tile:wdt.tiles[0],flags:wdt.flags};
                                view.inspect_map_tile(entry.tile.root_adt,Some(entry),_cx);
                            }
                            2 => {
                                assert_eq!(asset.terrain.as_ref().unwrap().chunk_count(),256);
                                assert_eq!(view.map_selected.len(),2);
                                assert!(asset.model.is_some());
                                view.change_model(45,1.25,_cx);
                            }
                            3 => {view.model_export_collision=view.installation.as_ref().is_some_and(|p|p.join("collision.fixture").is_file());if view.installation.as_ref().is_some_and(|p|p.join("child-model-options.fixture").is_file()){view.prefs.remember_model_options(model_export::ModelExportOptions{textures:false,..Default::default()});}view.export_map(MapExport::Scene,Some(path.clone()),_cx);},
                            4 => {
                                let dir=path.join("adt_2_3");
                                assert!(dir.join("adt_2_3.obj").is_file());
                                assert!(dir.join("liquid_2_3.json").is_file());
                                assert!(dir.join("adt_2_3_ModelPlacementInformation.csv").is_file());
                                assert!(dir.join("models/file_48.obj").is_file());
                                if view.installation.as_ref().is_some_and(|p|p.join("scene-wmo.fixture").is_file()){
                                    let csv=std::fs::read_to_string(dir.join("adt_2_3_ModelPlacementInformation.csv")).unwrap();
                                    let lines:Vec<_>=csv.lines().collect();
                                    assert_eq!(lines.len(),4);
                                    assert!(lines[1].contains("models/file_48.obj") && lines[1].contains(";m2;48;"));
                                    assert!(lines[2].starts_with("models/wmo_50_sets_0/file_50.obj;")&&lines[2].ends_with(";wmo;50;0;First"));
                                    assert!(lines[3].starts_with("models/wmo_50_sets_1/file_50.obj;")&&lines[3].ends_with(";wmo;50;1;Second"));
                                    for (set,count) in [(0,2),(1,3)]{
                                        let base=dir.join(format!("models/wmo_50_sets_{set}"));
                                        assert!(base.join("file_50.obj").is_file());
                                        assert!(base.join("models/file_48.obj").is_file());assert_eq!(base.join("models/file_48.phys.obj").is_file(),view.model_export_collision);assert_eq!(base.join("models/texture_46.png").is_file(),view.prefs.model_options.textures);
                                        let child_csv=std::fs::read_to_string(base.join("file_50_ModelPlacementInformation.csv")).unwrap();
                                        assert_eq!(child_csv.lines().count(),count);
                                    }
                                    if view.model_export_collision {assert!(dir.join("models/file_48.phys.obj").is_file());println!("NESTED WMO CHILD COLLISION SMOKE PASS");}view.model_export_collision=false;if !view.prefs.model_options.textures{assert!(!dir.join("models/texture_46.png").is_file());println!("ADT CHILD MODEL OPTIONS SMOKE PASS: nested model textures omitted, terrain atlas retained");view.prefs.remember_model_options(model_export::ModelExportOptions::default());}println!("ADT WMO SCENE SMOKE PASS: named M2/WMO, original set names, distinct nested child layouts and default set");
                                }
                                let atlas=image::open(dir.join("tex_adt_2_3.png")).unwrap().to_rgba8();
                                assert_eq!(atlas.dimensions(),(1024,1024));
                                assert_eq!(atlas.get_pixel(66,1).0,[230,20,10,255]);
                                assert!(view.export_status.as_ref().unwrap().render(i18n::Language::English).contains("Missing textures/placements: 0"));
                                println!("MAP SMOKE PASS: WDT overview, adjacent heightmap seams, ADT preview, OBJ, atlas, CSV and liquid JSON");
                                view.inspect_resource(asset.map_tile.unwrap().map_id,_cx);
                            }
                            _=>{assert!(asset.map.is_some());assert_eq!(view.map_selected.len(),2);assert_eq!(view.map_zoom,2);println!("MAP WORKSPACE SMOKE PASS: actual tile toggle, zoom and retained selection on return");}
                        }
                        map_step+=1;
                        if map_step<=5 {return false;}
                    }
                    if is_mpq && let Some(path)=model_output.as_ref(){
                        let asset=view.inspected.as_ref().unwrap();
                        if view.installation.as_ref().is_some_and(|p|p.join("legacy-raw-mpq.fixture").is_file()){
                            match mpq_step{
                                0=>view.inspect_resource(4,_cx),
                                1=>{assert!(asset.bytes.starts_with(b"MD20"));view.prefs.remember_model_options(model_export::ModelExportOptions::default());view.prefs.remember_raw_model_options(Default::default());view.export_model_raw(Some(path.join("legacy.m2")),_cx);}
                                2=>{let build=view.active_build.as_ref().unwrap();let token=AtomicBool::new(false);assert_eq!(std::fs::read(path.join("legacy.m2")).unwrap(),build.read_file(4,view.locale,&token).unwrap());assert_eq!(std::fs::read(path.join("file_6.blp")).unwrap(),build.read_file(6,view.locale,&token).unwrap());let doc:serde_json::Value=serde_json::from_slice(&std::fs::read(path.join("legacy.manifest.json")).unwrap()).unwrap();assert!(doc["filePath"].as_str().unwrap().ends_with(".m2"));assert_eq!(doc["missing"],0);view.inspect_resource(7,_cx);}
                                3=>{assert!(asset.bytes.starts_with(b"REVM"));view.prefs.remember_raw_model_options(model_export::RawModelOptions{wmo_groups:true,..Default::default()});view.export_model_raw(Some(path.join("legacy_wmo.wmo")),_cx);}
                                _=>{let build=view.active_build.as_ref().unwrap();let token=AtomicBool::new(false);assert_eq!(std::fs::read(path.join("legacy_wmo.wmo")).unwrap(),build.read_file(7,view.locale,&token).unwrap());assert_eq!(std::fs::read(path.join("file_8.wmo")).unwrap(),build.read_file(8,view.locale,&token).unwrap());assert_eq!(std::fs::read(path.join("file_6.blp")).unwrap(),build.read_file(6,view.locale,&token).unwrap());let doc:serde_json::Value=serde_json::from_slice(&std::fs::read(path.join("legacy_wmo.manifest.json")).unwrap()).unwrap();assert!(doc["filePath"].as_str().unwrap().ends_with(".wmo"));assert_eq!(doc["groups"][0]["index"],0);assert_eq!(doc["missing"],0);println!("LEGACY MPQ RAW SMOKE PASS: original M2/WMO, BLP, named group and source path manifests");}
                            }
                            mpq_step+=1;
                            if mpq_step<=4{return false;}
                        }else{
                        match mpq_step {
                            0=>{
                                assert_eq!(asset.bytes.as_slice(),b"synthetic patch text");
                                assert!(asset.data.as_ref().unwrap().text);
                                view.export_asset(ExportFormat::Raw,Some(path.join("asset.txt")),_cx);
                            }
                            1=>{
                                assert_eq!(std::fs::read(path.join("asset.txt")).unwrap(),b"synthetic patch text");
                                view.inspect_resource(2,_cx);
                            }
                            2=>{
                                assert!(asset.data.as_ref().unwrap().csv);
                                view.export_asset(ExportFormat::Csv,Some(path.join("data.csv")),_cx);
                            }
                            3=>{
                                assert_eq!(std::fs::read_to_string(path.join("data.csv")).unwrap(),"Raw_0;Raw_1\n1;2\n");
                                let dbd=view.installation.as_ref().unwrap().join("data.dbd");
                                view.import_dbd(Some(dbd),_cx);
                            }
                            4=>{
                                assert!(asset.schema.is_some());
                                view.export_asset(ExportFormat::Csv,Some(path.join("typed.csv")),_cx);
                            }
                            5=>{
                                assert_eq!(std::fs::read_to_string(path.join("typed.csv")).unwrap(),"First;Second\n1;2\n");
                                view.inspect_resource(3,_cx);
                            }
                            6=>{
                                assert!(asset.data.as_ref().unwrap().csv);
                                view.export_asset(ExportFormat::Csv,Some(path.join("install.csv")),_cx);
                            }
                            7=>{
                                assert!(std::fs::read_to_string(path.join("install.csv")).unwrap().contains("synthetic/file"));
                                view.inspect_resource(4,_cx);
                            }
                            8=>{
                                let model=asset.model.as_ref().expect("legacy M2 preview");
                                assert_eq!(model.mesh.triangle_count(),1);
                                view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);
                            }
                            9=>{
                                assert!(path.join("file_4.obj").is_file());
                                assert_eq!(image::open(path.join("texture_6.png")).unwrap().to_rgba8().as_raw(), &[230,20,10,255]);
                                view.inspect_resource(7,_cx);
                            }
                            10=>{
                                let model=asset.model.as_ref().expect("legacy WMO preview");
                                assert_eq!(model.mesh.triangle_count(),1);
                                view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);
                            }
                            11=>{
                                assert_eq!(&std::fs::read(path.join("file_7.glb")).unwrap()[..4],b"glTF");
                                view.inspect_resource(9,_cx);
                            }
                            12=>{
                                assert_eq!(asset.model.as_ref().expect("M3 preview").mesh.triangle_count(),1);
                                view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);
                            }
                            13=>{
                                assert_eq!(&std::fs::read(path.join("file_9.glb")).unwrap()[..4],b"glTF");
                                view.inspect_resource(10,_cx);
                            }
                            14=>{
                                assert_eq!(asset.model.as_ref().expect("MDX preview").mesh.triangle_count(),1);
                                view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);
                            }
                            15=>{
                                assert!(path.join("file_10.obj").is_file());
                                view.inspect_resource(11,_cx);
                            }
                            16=>{
                                assert!(asset.data.as_ref().unwrap().csv);
                                view.export_asset(ExportFormat::Csv,Some(path.join("wdc_raw.csv")),_cx);
                            }
                            17=>{
                                assert!(std::fs::read_to_string(path.join("wdc_raw.csv")).unwrap().starts_with("ID;Raw_0;Raw_1;Raw_2"));
                                let dbd=view.installation.as_ref().unwrap().join("wdc.dbd");
                                view.import_dbd(Some(dbd),_cx);
                            }
                            18=>{
                                assert!(asset.schema.is_some());
                                view.export_asset(ExportFormat::Csv,Some(path.join("wdc_typed.csv")),_cx);
                            }
                            19=>{
                                assert_eq!(std::fs::read_to_string(path.join("wdc_typed.csv")).unwrap(),"ID;Name;Value;Count;Parent\n42;\"a;b\";2.5;-3;77\n");
                                assert!(path.join("file_10.obj").is_file());
                                assert_eq!(&std::fs::read(path.join("file_7.glb")).unwrap()[..4],b"glTF");
                                assert!(std::fs::read_to_string(path.join("install.csv")).unwrap().contains("synthetic/file"));
                                view.inspect_resource(12,_cx);
                            }
                            20=>{
                                assert!(!asset.data.as_ref().unwrap().csv);
                                assert!(asset.data.as_ref().unwrap().content.contains("Sparse"));
                                let dbd=view.installation.as_ref().unwrap().join("sparse.dbd");
                                view.import_dbd(Some(dbd),_cx);
                            }
                            21=>{
                                assert!(asset.schema.is_some());
                                view.export_asset(ExportFormat::Csv,Some(path.join("sparse.csv")),_cx);
                            }
                            _=>{
                                assert_eq!(std::fs::read_to_string(path.join("sparse.csv")).unwrap(),"ID;Name;Number\n7;short;-7\n9;\"longer;name\";99\n");
                                println!("MPQ SMOKE PASS: named catalog, DBC/DBD/IN, sparse WDC and legacy model previews/exports");
                            }
                        }
                        mpq_step+=1;
                        if mpq_step<=22{return false;}
                        }
                    }
                    if !is_mpq && let Some(path) = model_output.as_ref() {
                        let asset = view.inspected.as_ref().expect("inspected model");
                        let model = asset.model.as_ref().expect("decoded model preview");
                        if ribbon_step<4{
                            match ribbon_step{
                                0=>{assert_eq!(asset.ribbon.iter().map(|(id,_)|*id).collect::<Vec<_>>(),[44]);view.preview_ribbon_texture(44,_cx);},
                                1=>{let (id,texture)=asset.ribbon_texture.as_ref().unwrap();assert_eq!((*id,texture.width,texture.height),(44,1,1));view.export_ribbon_texture(Some(path.join("ribbon.png")),_cx);},
                                2=>{assert_eq!(image::open(path.join("ribbon.png")).unwrap().to_rgba8().as_raw(),&[230,20,10,255]);view.close_ribbon_texture(_cx);},
                                _=>{assert!(asset.ribbon_texture.is_none());assert_eq!(asset.id,42);println!("MODEL RIBBON SMOKE PASS: actual texture, full-resolution PNG and retained model");}
                            }
                            ribbon_step+=1;return false;
                        }
                        if style_step<3{
                            match style_step{0=>{assert_eq!(model.options,model_preview::PreviewOptions::default());view.set_model_options(model_preview::PreviewOptions{grid:false,wireframe:true,textures:false,background:true,bones:false},_cx);},1=>{assert!(model.options.wireframe&&!model.options.textures&&model.options.background&&!model.options.grid);assert!(!model.textures.is_empty());view.set_model_options(model_preview::PreviewOptions::default(),_cx);},_=>{assert_eq!(model.options,model_preview::PreviewOptions::default());println!("MODEL DISPLAY SMOKE PASS: real render flags without changing geometry or texture data");}}
                            style_step+=1;return false;
                        }
                        match model_step {
                            0 => {
                                assert_eq!((model.mesh.vertices.len(),model.mesh.triangle_count()),(3,1));
                                assert!(!model.textures.is_empty());
                                view.change_model(45,1.25,_cx);
                            }
                            1 => {
                                assert_eq!((model.yaw,model.zoom),(45,1.25));
                                view.export_model(ModelFormat::Obj,Some(path.clone()),_cx);
                            }
                            2 => {
                                assert!(std::fs::read_to_string(path.join("file_42.obj")).unwrap().contains("f 1/1/1 2/2/2 3/3/3"));
                                assert!(std::fs::read_to_string(path.join("file_42.mtl")).unwrap().contains("texture_44.png"));
                                assert_eq!(image::open(path.join("texture_44.png")).unwrap().to_rgba8().as_raw(),&[230,20,10,255]);
                                view.export_model(ModelFormat::Gltf,Some(path.clone()),_cx);
                            }
                            3 => {
                                assert!(path.join("file_42.gltf").is_file() && path.join("file_42.bin").is_file());
                                view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);
                            }
                            4 => {
                                assert_eq!(&std::fs::read(path.join("file_42.glb")).unwrap()[..4],b"glTF");
                                view.export_model(ModelFormat::Stl,Some(path.clone()),_cx);
                            }
                            5 => {
                                assert_eq!(std::fs::read(path.join("file_42.stl")).unwrap().len(),134);
                                view.inspect_resource(45,_cx);
                            }
                            6 => {
                                assert_eq!(asset.id,45);
                                assert_eq!((model.mesh.vertices.len(),model.mesh.triangle_count()),(6,2));
                                view.export_model(ModelFormat::Glb,Some(path.clone()),_cx);
                            }
                            7 => {
                                assert_eq!(&std::fs::read(path.join("file_45.glb")).unwrap()[..4],b"glTF");
                                assert!(view.export_status.as_ref().unwrap().render(i18n::Language::English).contains("Missing textures: 0"));
                                assert_eq!(model.mesh.primitives.len(),2);
                                view.toggle_group(1,_cx);
                            }
                            8 => {
                                assert!(model.hidden.contains(&1));
                                view.change_model(45,1.25,_cx);
                            }
                            9 => {
                                assert!(model.hidden.contains(&1));
                                view.export_model(ModelFormat::Stl,Some(path.clone()),_cx);
                            }
                            10 => {
                                assert_eq!(std::fs::read(path.join("file_45.stl")).unwrap().len(),134);
                                view.toggle_group(1,_cx);
                            }
                            _ => {
                                assert!(model.hidden.is_empty());
                                println!("MODEL SMOKE PASS: M2/WMO textured preview, group visibility, selected STL, OBJ, glTF and GLB");
                            }
                        }
                        model_step += 1;
                        if model_step <= 11 { return false; }
                    }

                    if verify_animation {
                        eprintln!("ANIMATION SMOKE step {animation_step}");
                        let asset=view.inspected.as_ref().expect("animation asset");
                        let model=asset.model.as_ref().expect("animation model");
                        match animation_step {
                            0 => {
                                if model.mesh.rig.pending_count()>0 {view.load_preview_tracks(_cx);}
                            }
                            1 => {
                                if view.installation.as_ref().is_some_and(|p|p.join("global-animation.fixture").is_file()){
                                    assert_eq!(model.mesh.rig.clips.len(),2);
                                    assert_eq!(model.mesh.rig.pending_count(),0);
                                    assert_eq!(model.mesh.rig.unsupported_tracks,0);
                                    for clip in &model.mesh.rig.clips {
                                        let channel=&clip.channels[0];
                                        assert_eq!(channel.times,[0,250,499,500,750,999,1000]);
                                        assert_eq!(channel.sample(750),[2.,0.,0.,0.]);
                                        assert_eq!(channel.sample(500),[0.,0.,0.,0.]);
                                    }
                                    println!("M2 GLOBAL LOOP SMOKE PASS: two 500ms cycles inside each 1000ms clip");
                                }else if view.installation.as_ref().is_some_and(|p|p.join("alias-animation.fixture").is_file()){
                                    assert_eq!(model.mesh.rig.clips.len(),5);
                                    assert_eq!(model.mesh.rig.pending_count(),0);
                                    assert_eq!(model.mesh.rig.clips[2].channels[0].values[1],[4.,6.,-5.,0.]);
                                    assert_eq!(model.mesh.rig.clips[3].channels[0].values[1],[1.,3.,-2.,0.]);
                                    assert!(model.mesh.rig.clips[4].channels.is_empty());
                                    assert_eq!(model.mesh.rig.unsupported_tracks,1);
                                    println!("M2 ALIAS SMOKE PASS: external/embedded target, invalid alias skipped");
                                }else if view.installation.as_ref().is_some_and(|p|p.join("legacy-animation.fixture").is_file()){
                                    assert_eq!(model.mesh.rig.bones.len(),1);
                                    assert_eq!(model.mesh.rig.clips.len(),2);
                                    assert_eq!(model.mesh.rig.pending_count(),0);
                                    assert_eq!(model.mesh.rig.clips[0].channels[0].values[1],[1.,3.,-2.,0.]);
                                    assert_eq!(model.mesh.rig.clips[1].channels[0].values[1],[4.,6.,-5.,0.]);
                                    assert_eq!(model.mesh.rig.unsupported_tracks,0);
                                    println!("LEGACY M2 ANIMATION SMOKE PASS: two resolved clips with exact converted keys");
                                }
                                let clip=model.mesh.rig.clips.iter().position(|clip|!clip.channels.is_empty()).expect("animation clip");
                                if let Some(model)=view.inspected.as_mut().and_then(|a|a.model.as_mut()){model.options.bones=true;}
                                let time=if view.installation.as_ref().is_some_and(|p|p.join("global-animation.fixture").is_file()){750}else{500};view.preview_pose(Some((clip,time)),_cx);
                            }
                            2 => {
                                let expected=if view.installation.as_ref().is_some_and(|p|p.join("global-animation.fixture").is_file()){750}else{500};assert_eq!(model.pose.map(|(_,time)|time),Some(expected));
                                assert!(!model.limited);
                                assert!(model.options.bones);
                                view.toggle_animation(_cx);
                            }
                            3 => {
                                assert!(view.animation_playing);
                                assert!(model.pose.is_some()&&model.options.bones);
                                view.stop_animation();
                                view.preview_pose(None,_cx);
                            }
                            _ => {
                                assert!(model.pose.is_none() && !view.animation_playing);
                                println!("ANIMATION SMOKE PASS: real rig keys, pose, play/pause, bind pose");
                            }
                        }
                        animation_step+=1;
                        if animation_step<=4{return false;}
                    }

                    println!(
                        "BUILD SMOKE PASS: {} resources, inspected {:?}, listfile filter {:?}",
                        view.resource_ids.len(),
                        view.inspected
                            .as_ref()
                            .map(|asset| (asset.id, asset.bytes.len())),
                        view.filtered_ids
                    );
                } else {
                    assert!(source_roundtrip); println!("SOURCE SMOKE PASS: source cards, return and {} builds loaded", view.builds.len());
                }
                window.remove_window();
                true
            }) {
                Ok(true) => return,
                Ok(false) => continue,
                Err(error) => {
                    eprintln!("SOURCE SMOKE FAIL: {error}");
                    std::process::exit(1);
                }
            }
        }
        eprintln!("SOURCE SMOKE FAIL: timed out");
        std::process::exit(1);
    })
    .detach();
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let font_smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-font"));
    let text_smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-text"));
    let texture_smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-texture"));
    let model_smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-model"));
    let animation_smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-animation"));
    let mpq_smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-mpq"));
    let install_smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-install"));
    let catalog_smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-catalog"));
    let zone_smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-zone"));
    let map_smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-map"));
    let build_smoke = install_smoke
        || catalog_smoke
        || mpq_smoke
        || map_smoke
        || zone_smoke
        || animation_smoke
        || model_smoke
        || texture_smoke
        || text_smoke
        || font_smoke
        || first.as_deref() == Some(std::ffi::OsStr::new("--smoke-build"));
    let smoke = build_smoke || first.as_deref() == Some(std::ffi::OsStr::new("--smoke-source"));
    let installation = if smoke { args.next() } else { first }.map(PathBuf::from);
    let mode = if zone_smoke {
        Some(SmokeOutput::Zone)
    } else if install_smoke {
        Some(SmokeOutput::Install)
    } else if catalog_smoke {
        Some(SmokeOutput::Catalog)
    } else if map_smoke {
        Some(SmokeOutput::Map)
    } else if model_smoke || mpq_smoke {
        Some(SmokeOutput::Model)
    } else {
        None
    };
    let output_mode = mode.map(|mode| {
        let path = args
            .next()
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .unwrap_or_else(|| {
                eprintln!("Smoke requires an existing empty output directory");
                std::process::exit(2)
            });
        (mode, path)
    });
    if smoke && installation.is_none() {
        eprintln!("Usage: wow-export-app --smoke-source <installation>");
        std::process::exit(2);
    }
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            cx.bind_keys([
                KeyBinding::new("ctrl-o", OpenInstallation, None),
                KeyBinding::new("escape", CancelLoad, None),
            ]);
            let bounds = Bounds::centered(None, size(px(1040.), px(680.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("wow.export (Rust)".into()),
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(660.), px(420.))),
                    ..Default::default()
                },
                move |window, cx| {
                    cx.new(|cx| {
                        let mut view = SourceView::new(window, cx, smoke);
                        if let Some(path) = installation {
                            view.load_installation(Some(path), cx);
                        }
                        if smoke {
                            verify_source(
                                window,
                                cx,
                                build_smoke,
                                texture_smoke,
                                if text_smoke {
                                    Some(ui_nav::Category::Text)
                                } else if font_smoke {
                                    Some(ui_nav::Category::Fonts)
                                } else {
                                    None
                                },
                                animation_smoke,
                                output_mode,
                            );
                        }
                        view
                    })
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
