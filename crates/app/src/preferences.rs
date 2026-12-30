use crate::i18n::Language;
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Preferences {
    file: Option<PathBuf>,
    pub recent: Option<PathBuf>,
    pub schema_dir: Option<PathBuf>,
    pub language: Language,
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
        let pair = (|| -> io::Result<(Option<PathBuf>, Option<PathBuf>, Language)> {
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
            Ok((
                path("recent"),
                path("schema_dir"),
                Language::from_code(data["ui_language"].as_str().unwrap_or_default()),
            ))
        })()
        .unwrap_or_default();
        Self {
            file: Some(file),
            recent: pair.0,
            schema_dir: pair.1,
            language: pair.2,
        }
    }
    pub fn remember_installation(&mut self, path: &Path) {
        self.recent = path.canonicalize().ok();
        self.save();
    }
    pub fn remember_schema(&mut self, path: &Path) {
        self.schema_dir = path.canonicalize().ok();
        self.save();
    }
    pub fn remember_language(&mut self, language: Language) {
        self.language = language;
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
        let document = json!({"version":1,"recent":self.recent,"schema_dir":self.schema_dir,"ui_language":self.language.code()});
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
        prefs.remember_schema(dir.path());
        assert_eq!(prefs.language, Language::English);
        prefs.remember_language(Language::Chinese);
        let loaded = Preferences::read(file.clone());
        assert_eq!(loaded.recent, prefs.recent);
        assert_eq!(loaded.schema_dir, prefs.schema_dir);
        assert_eq!(loaded.language, Language::Chinese);
        let doc = std::fs::read_to_string(&file).unwrap();
        assert!(!doc.contains("overwrite") && !doc.contains("key"));
        std::fs::write(&file, b"corrupt").unwrap();
        let reset = Preferences::read(file);
        assert!(reset.recent.is_none());
        assert_eq!(reset.language, Language::English);
        assert!(Preferences::load(false).file.is_none());
    }
}
