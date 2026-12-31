use crate::{
    assets::ExportFormat,
    i18n::Language,
    map_export::{HEIGHT_RESOLUTIONS, TerrainOptions, TextureQuality},
    model_export::{ModelExportOptions, ModelFormat, RawModelOptions},
};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(super) struct Preferences {
    file: Option<PathBuf>,
    pub recent: Option<PathBuf>,
    pub schema_dir: Option<PathBuf>,
    pub language: Language,
    pub terrain: TerrainOptions,
    pub listfile_path: Option<PathBuf>,
    pub tact_keys_path: Option<PathBuf>,
    pub export_dir: Option<PathBuf>,
    pub locale: u32,
    pub texture_format: ExportFormat,
    pub model_format: Option<ModelFormat>,
    pub model_options: ModelExportOptions,
    pub raw_model_options: RawModelOptions,
    pub split_wmo_groups: bool,
    pub regex_filters: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            file: None,
            recent: None,
            schema_dir: None,
            language: Language::default(),
            terrain: TerrainOptions::default(),
            listfile_path: None,
            tact_keys_path: None,
            export_dir: None,
            locale: 2,
            texture_format: ExportFormat::Png,
            model_format: Some(ModelFormat::Obj),
            model_options: ModelExportOptions::default(),
            raw_model_options: RawModelOptions::default(),
            split_wmo_groups: false,
            regex_filters: false,
        }
    }
}
impl Preferences {
    pub fn load(enabled: bool) -> Self {
        let file = enabled
            .then(|| std::env::var_os("LOCALAPPDATA"))
            .flatten()
            .map(|p| {
                PathBuf::from(p)
                    .join("wow.export-rust")
                    .join("preferences.json")
            });
        file.map_or_else(Self::default, Self::read)
    }
    fn read(file: PathBuf) -> Self {
        (|| -> io::Result<Self> {
            let mut bytes = Vec::new();
            std::fs::File::open(&file)?
                .take(65537)
                .read_to_end(&mut bytes)?;
            if bytes.len() > 65536 {
                return Err(io::Error::other("Preferences exceed size limit"));
            }
            let data: Value = serde_json::from_slice(&bytes)?;
            if data["version"] != 1 {
                return Err(io::Error::other("Unknown preferences version"));
            }
            let path = |key: &str| {
                data[key]
                    .as_str()
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute() && p.is_dir())
            };
            Ok(Self {
                file: Some(file.clone()),
                recent: path("recent"),
                schema_dir: path("schema_dir"),
                export_dir: path("export_dir"),
                regex_filters: data["regex_filters"]
                    .as_bool()
                    .or_else(|| data["data_regex"].as_bool())
                    .unwrap_or(false),
                locale: data["game_locale"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| crate::LOCALES.iter().any(|(mask, _)| mask == n))
                    .unwrap_or(2),
                texture_format: match data["texture_format"].as_str() {
                    Some("webp") => ExportFormat::Webp,
                    Some("raw") => ExportFormat::Raw,
                    _ => ExportFormat::Png,
                },
                model_format: match data["model_format"].as_str() {
                    Some("glb") => Some(ModelFormat::Glb),
                    Some("gltf") => Some(ModelFormat::Gltf),
                    Some("stl") => Some(ModelFormat::Stl),
                    Some("raw") => None,
                    _ => Some(ModelFormat::Obj),
                },
                model_options: ModelExportOptions {
                    textures: data["model_textures"].as_bool().unwrap_or(true),
                    alpha: data["model_alpha"].as_bool().unwrap_or(true),
                    animations: data["model_animations"].as_bool().unwrap_or(true),
                    apply_pose: data["model_apply_pose"].as_bool().unwrap_or(true),
                },
                split_wmo_groups: data["model_split_wmo_groups"].as_bool().unwrap_or(false),
                raw_model_options: RawModelOptions {
                    skins: data["model_raw_skins"].as_bool().unwrap_or(false),
                    skeleton: data["model_raw_skeleton"].as_bool().unwrap_or(false),
                    bones: data["model_raw_bones"].as_bool().unwrap_or(false),
                    animations: data["model_raw_animations"].as_bool().unwrap_or(false),
                    wmo_groups: data["model_raw_wmo_groups"].as_bool().unwrap_or(false),
                    wmo_doodads: data["model_raw_wmo_doodads"].as_bool().unwrap_or(false),
                },
                language: Language::from_code(data["ui_language"].as_str().unwrap_or_default()),
                terrain: TerrainOptions {
                    texture: TextureQuality::from_code(
                        data["terrain_quality"].as_i64().unwrap_or(-2),
                    ),
                    height_resolution: data["height_resolution"]
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .filter(|n| HEIGHT_RESOLUTIONS.contains(n))
                        .unwrap_or(1024),
                },
                tact_keys_path: data["tact_keys_path"]
                    .as_str()
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute() && p.is_file()),
                listfile_path: data["listfile_path"]
                    .as_str()
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute() && (p.is_file() || p.is_dir())),
            })
        })()
        .unwrap_or_else(|_| Self {
            file: Some(file),
            ..Self::default()
        })
    }

    pub fn remember_export_directory(&mut self, path: &Path) -> io::Result<()> {
        let path = path.canonicalize()?;
        if !path.is_dir() {
            return Err(io::Error::other("Export path is not a directory"));
        }
        self.export_dir = Some(path);
        self.save();
        Ok(())
    }
    pub fn reset_export_directory(&mut self) {
        self.export_dir = None;
        self.save();
    }
    pub fn configured_export_directory(&self) -> Option<PathBuf> {
        self.export_dir.as_ref().filter(|p| p.is_dir()).cloned()
    }
    pub fn export_directory(&self) -> PathBuf {
        self.configured_export_directory()
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(PathBuf::from)
                    .map(|p| p.join("Documents"))
                    .filter(|p| p.is_dir())
            })
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }
    pub fn remember_regex_filters(&mut self, regex: bool) {
        self.regex_filters = regex;
        self.save();
    }
    pub fn remember_locale(&mut self, locale: u32) {
        self.locale = locale;
        self.save();
    }
    pub fn remember_texture_format(&mut self, format: ExportFormat) {
        self.texture_format = format;
        self.save();
    }
    pub fn remember_model_options(&mut self, options: ModelExportOptions) {
        self.model_options = options;
        self.save();
    }
    pub fn remember_split_wmo_groups(&mut self, split: bool) {
        self.split_wmo_groups = split;
        self.save();
    }
    pub fn remember_raw_model_options(&mut self, options: RawModelOptions) {
        self.raw_model_options = options;
        self.save();
    }
    pub fn remember_model_format(&mut self, format: Option<ModelFormat>) {
        self.model_format = format;
        self.save();
    }
    pub fn remember_installation(&mut self, path: &Path) {
        self.recent = path.canonicalize().ok();
        self.save();
    }
    pub fn remember_schema(&mut self, path: &Path) {
        self.schema_dir = path.canonicalize().ok();
        self.save();
    }
    pub fn tact_cache(&self) -> Option<PathBuf> {
        Some(self.file.as_ref()?.parent()?.join("casc/tact"))
    }
    pub fn remember_tact_keys(&mut self, path: &Path) {
        self.tact_keys_path = path.canonicalize().ok();
        self.save();
    }
    pub fn reset_tact_keys(&mut self) {
        self.tact_keys_path = None;
        self.save();
    }
    pub fn schema_cache(&self) -> Option<PathBuf> {
        Some(self.file.as_ref()?.parent()?.join("casc/dbd"))
    }
    pub fn listfile_cache(&self) -> Option<PathBuf> {
        Some(self.file.as_ref()?.parent()?.join("casc/listfile"))
    }
    pub fn remember_listfile(&mut self, path: &Path) {
        self.listfile_path = path.canonicalize().ok();
        self.save();
    }
    pub fn remember_language(&mut self, language: Language) {
        self.language = language;
        self.save();
    }
    pub fn remember_terrain(&mut self, options: TerrainOptions) {
        self.terrain = options;
        self.save();
    }
    fn save(&self) {
        if let Err(e) = self.write() {
            eprintln!("Unable to save local preferences: {e}");
        }
    }
    fn write(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let dir = file
            .parent()
            .ok_or_else(|| io::Error::other("Missing preference parent"))?;
        std::fs::create_dir_all(dir)?;
        let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
        let document = json!({"version":1,"recent":self.recent,"schema_dir":self.schema_dir,"ui_language":self.language.code(),"terrain_quality":self.terrain.texture.code(),"height_resolution":self.terrain.height_resolution,"listfile_path":self.listfile_path,"tact_keys_path":self.tact_keys_path,"export_dir":self.export_dir,"game_locale":self.locale,"regex_filters":self.regex_filters,"texture_format":match self.texture_format{ExportFormat::Webp=>"webp",ExportFormat::Raw=>"raw",_=>"png"},"model_format":self.model_format.map_or("raw",|format|format.extension()),"model_textures":self.model_options.textures,"model_alpha":self.model_options.alpha,"model_animations":self.model_options.animations,"model_apply_pose":self.model_options.apply_pose,"model_raw_skins":self.raw_model_options.skins,"model_raw_skeleton":self.raw_model_options.skeleton,"model_raw_bones":self.raw_model_options.bones,"model_raw_animations":self.raw_model_options.animations,"model_raw_wmo_groups":self.raw_model_options.wmo_groups,"model_raw_wmo_doodads":self.raw_model_options.wmo_doodads,"model_split_wmo_groups":self.split_wmo_groups});
        serde_json::to_writer_pretty(&mut temporary, &document)?;
        temporary.flush()?;
        temporary.as_file().sync_all()?;
        temporary.persist(file).map_err(io::Error::other)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persists_only_local_paths_and_ignores_invalid_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("prefs.json");
        let mut prefs = Preferences::read(file.clone());
        prefs.remember_installation(dir.path());
        prefs.remember_export_directory(dir.path()).unwrap();
        prefs.remember_locale(0x40);
        prefs.remember_regex_filters(true);
        prefs.remember_texture_format(ExportFormat::Webp);
        prefs.remember_model_format(Some(ModelFormat::Glb));
        prefs.remember_model_options(ModelExportOptions {
            textures: false,
            alpha: false,
            animations: false,
            apply_pose: false,
        });
        prefs.remember_raw_model_options(RawModelOptions {
            skins: true,
            skeleton: true,
            bones: true,
            animations: true,
            wmo_groups: true,
            wmo_doodads: true,
        });
        prefs.remember_split_wmo_groups(true);
        prefs.remember_schema(dir.path());
        assert_eq!(prefs.language, Language::English);
        prefs.remember_language(Language::Chinese);
        prefs.remember_terrain(TerrainOptions {
            texture: TextureQuality::Diffuse4k,
            height_resolution: 128,
        });
        prefs.remember_listfile(dir.path());
        let keys = dir.path().join("keys.txt");
        std::fs::write(&keys, "synthetic").unwrap();
        prefs.remember_tact_keys(&keys);
        let loaded = Preferences::read(file.clone());
        assert_eq!(loaded.recent, prefs.recent);
        assert_eq!(loaded.export_dir, prefs.export_dir);
        assert_eq!(
            loaded.export_directory(),
            dir.path().canonicalize().unwrap()
        );
        assert_eq!(loaded.locale, 0x40);
        assert!(loaded.regex_filters);
        assert_eq!(loaded.texture_format, ExportFormat::Webp);
        assert_eq!(loaded.model_format, Some(ModelFormat::Glb));
        assert_eq!(
            loaded.model_options,
            ModelExportOptions {
                textures: false,
                alpha: false,
                animations: false,
                apply_pose: false,
            }
        );
        assert_eq!(loaded.raw_model_options, prefs.raw_model_options);
        assert!(loaded.split_wmo_groups);
        assert_eq!(loaded.schema_dir, prefs.schema_dir);
        assert_eq!(loaded.language, Language::Chinese);
        assert_eq!(
            loaded.terrain,
            TerrainOptions {
                texture: TextureQuality::Diffuse4k,
                height_resolution: 128
            }
        );
        assert_eq!(loaded.tact_keys_path, prefs.tact_keys_path);
        assert!(
            !std::fs::read_to_string(&file)
                .unwrap()
                .contains("synthetic")
        );
        prefs.reset_export_directory();
        assert!(
            Preferences::read(file.clone())
                .configured_export_directory()
                .is_none()
        );
        prefs.remember_model_format(None);
        assert_eq!(Preferences::read(file.clone()).model_format, None);
        prefs.reset_tact_keys();
        assert!(Preferences::read(file.clone()).tact_keys_path.is_none());
        assert_eq!(loaded.listfile_path, prefs.listfile_path);
        let doc = std::fs::read_to_string(&file).unwrap();
        assert!(!doc.contains("overwrite") && !doc.contains("synthetic"));
        std::fs::write(&file, b"corrupt").unwrap();
        let reset = Preferences::read(file);
        assert!(reset.recent.is_none());
        assert_eq!(reset.language, Language::English);
        assert!(Preferences::load(false).file.is_none());
    }
}
