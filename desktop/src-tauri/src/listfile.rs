use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::Path,
    sync::{Arc, Mutex},
};

const MAX_FILE: u64 = 256 * 1024 * 1024;
const MAX_LINE: u64 = 16 * 1024;
const MAX_PATH_BYTES: usize = 128 * 1024 * 1024;
const MAX_ASSETS: usize = 1_500_000;
const PAGE_SIZE: usize = 50;

type ListResult<T> = Result<T, &'static str>;
pub type Store = Mutex<Option<Arc<AssetList>>>;

pub struct AssetList {
    file_name: String,
    entries: Vec<Entry>,
}

struct Entry {
    item: AssetEntry,
    folded_path: Option<String>,
    kind: AssetKind,
}

impl Entry {
    fn search_path(&self) -> &str {
        self.folded_path.as_deref().unwrap_or(&self.item.path)
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum AssetKind {
    Model,
    Texture,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetEntry {
    file_data_id: u32,
    path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListSummary {
    file_name: String,
    model_count: usize,
    texture_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    assets: Vec<AssetEntry>,
    has_more: bool,
}

fn normalize(s: &str) -> String {
    s.replace('\\', "/").to_lowercase()
}

impl AssetList {
    pub fn open(path: &Path) -> ListResult<Self> {
        let metadata = fs::metadata(path).map_err(|_| "listfile_read")?;
        if !metadata.is_file() {
            return Err("listfile_read");
        }
        if metadata.len() > MAX_FILE {
            return Err("listfile_limit");
        }
        let file = File::open(path).map_err(|_| "listfile_read")?;
        let entries = parse(BufReader::new(file.take(MAX_FILE + 1)))?;
        let file_name = path
            .file_name()
            .ok_or("listfile_read")?
            .to_string_lossy()
            .into_owned();
        Ok(Self { file_name, entries })
    }

    pub fn summary(&self) -> ListSummary {
        let model_count = self
            .entries
            .iter()
            .filter(|entry| entry.kind == AssetKind::Model)
            .count();
        ListSummary {
            file_name: self.file_name.clone(),
            model_count,
            texture_count: self.entries.len() - model_count,
        }
    }

    pub fn search(&self, query: &str, kind: AssetKind) -> ListResult<SearchPage> {
        let query = query.trim();
        if query.chars().count() > 160 {
            return Err("listfile_query");
        }
        let id = query
            .parse::<u32>()
            .ok()
            .filter(|id| *id != 0 && query.bytes().all(|b| b.is_ascii_digit()));
        if id.is_none() && query.chars().count() < 2 {
            return Err("listfile_query");
        }
        let query = normalize(query);
        let mut assets: Vec<_> = self
            .entries
            .iter()
            .filter(|row| row.kind == kind)
            .filter(|row| match id {
                Some(id) => row.item.file_data_id == id,
                None => row.search_path().contains(&query),
            })
            .take(PAGE_SIZE + 1)
            .map(|row| row.item.clone())
            .collect();
        let has_more = assets.len() > PAGE_SIZE;
        assets.truncate(PAGE_SIZE);
        Ok(SearchPage { assets, has_more })
    }
}

fn parse(mut input: impl BufRead) -> ListResult<Vec<Entry>> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut line = Vec::new();
    let mut consumed = 0;
    let mut stored_bytes = 0;

    loop {
        line.clear();
        let length = (&mut input)
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| "listfile_read")? as u64;
        if length == 0 {
            break;
        }
        consumed += length;
        if length > MAX_LINE || consumed > MAX_FILE {
            return Err("listfile_limit");
        }
        let text = std::str::from_utf8(&line).map_err(|_| "listfile_format")?;
        let text = (if consumed == length {
            text.trim_start_matches('\u{feff}')
        } else {
            text
        })
        .trim();
        if text.starts_with('#') {
            continue;
        }
        let Some((id, path)) = text.split_once(';') else {
            continue;
        };
        let Ok(id) = id.trim().parse::<u32>() else {
            continue;
        };
        if id == 0 {
            continue;
        }
        let path = path.trim().trim_matches('"');
        let kind = match path.rsplit_once('.') {
            Some((_, ext)) if ext.eq_ignore_ascii_case("m2") => AssetKind::Model,
            Some((_, ext)) if ext.eq_ignore_ascii_case("blp") => AssetKind::Texture,
            _ => continue,
        };
        if path.chars().any(char::is_control) || !seen.insert(id) {
            continue;
        }
        let path = path.replace('\\', "/");
        let lowercase = path.to_lowercase();
        let folded_path = (lowercase != path).then_some(lowercase);
        stored_bytes += path.len() + folded_path.as_ref().map_or(0, String::len);
        if entries.len() == MAX_ASSETS || stored_bytes > MAX_PATH_BYTES {
            return Err("listfile_limit");
        }
        entries.push(Entry {
            item: AssetEntry {
                file_data_id: id,
                path,
            },
            folded_path,
            kind,
        });
    }
    if entries.is_empty() {
        return Err("listfile_empty");
    }
    entries.sort_unstable_by(|a, b| {
        a.search_path()
            .cmp(b.search_path())
            .then(a.item.file_data_id.cmp(&b.item.file_data_id))
    });
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use AssetKind::{Model, Texture};

    fn from_sample(sample: &str) -> AssetList {
        AssetList {
            file_name: "fixture.csv".into(),
            entries: parse(sample.as_bytes()).unwrap(),
        }
    }

    #[test]
    fn searches_models_and_textures_separately_and_deduplicates_ids() {
        let list = from_sample("\u{feff}FileDataID;Filename\r\n# comment\r\n502;Creature\\龙\\Amber.M2\r\n502;Alias.m2\n11;World/Item.BLP\n8;\"World/Blue.m2\"\n0;zero.m2\n111;World/Item-Variation.blp\n12;irrelevant.wmo\ninvalid;bad.m2");
        assert_eq!(list.summary().model_count, 2);
        assert_eq!(
            list.search("CREATURE\\龙\\AMBER", Model).unwrap().assets[0].file_data_id,
            502
        );
        assert_eq!(
            list.search("502", Model).unwrap().assets[0].path,
            "Creature/龙/Amber.M2"
        );
        assert_eq!(
            list.search("blue", Model).unwrap().assets[0].file_data_id,
            8
        );
        assert!(list.search("alias", Model).unwrap().assets.is_empty());
        assert_eq!(list.summary().texture_count, 2);
        assert!(list.search("item.blp", Model).unwrap().assets.is_empty());
        assert_eq!(
            list.search("WORLD\\item.blp", Texture).unwrap().assets[0].file_data_id,
            11
        );
        assert_eq!(list.search("11", Texture).unwrap().assets.len(), 1);
        assert!(list.search("11", Model).unwrap().assets.is_empty());
        assert!(list.search("502", Texture).unwrap().assets.is_empty());
    }

    #[test]
    fn limits_results_and_uses_file_ids_as_exact_matches() {
        let text: String = (1..=51)
            .map(|id| format!("{id};Creature/Model-{id:02}.m2\n"))
            .collect();
        let list = from_sample(&text);
        let page = list.search("model", Model).unwrap();
        assert_eq!(page.assets.len(), 50);
        assert_eq!(page.assets[0].file_data_id, 1);
        assert!(page.has_more);
        assert_eq!(list.search("1", Model).unwrap().assets.len(), 1);
        assert!(matches!(list.search("x", Model), Err("listfile_query")));
    }

    #[test]
    fn rejects_missing_assets_invalid_utf8_and_unbounded_lines() {
        assert!(matches!(parse(&b"1;only.wmo\n"[..]), Err("listfile_empty")));
        assert_eq!(from_sample("1;only.blp\n").summary().texture_count, 1);
        assert!(matches!(parse(&b"1;\xff.m2"[..]), Err("listfile_format")));
        assert!(matches!(
            parse(&vec![b'a'; MAX_LINE as usize + 1][..]),
            Err("listfile_limit")
        ));
    }
}
