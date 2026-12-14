use serde::Serialize;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::Path,
    sync::{Arc, Mutex},
};

const MAX_FILE: u64 = 256 * 1024 * 1024;
const MAX_LINE: u64 = 16 * 1024;
const MAX_MODEL_PATH_BYTES: usize = 32 * 1024 * 1024;
const MAX_MODELS: usize = 500_000;
const PAGE_SIZE: usize = 50;

type ListResult<T> = Result<T, &'static str>;
pub type Store = Mutex<Option<Arc<ModelList>>>;

pub struct ModelList {
    file_name: String,
    entries: Vec<Entry>,
}

struct Entry {
    item: ModelEntry,
    key: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelEntry {
    file_data_id: u32,
    path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListSummary {
    file_name: String,
    model_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    models: Vec<ModelEntry>,
    has_more: bool,
}

fn normalize(s: &str) -> String {
    s.replace('\\', "/").to_lowercase()
}

impl ModelList {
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
        ListSummary {
            file_name: self.file_name.clone(),
            model_count: self.entries.len(),
        }
    }

    pub fn search(&self, query: &str) -> ListResult<SearchPage> {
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
        let mut models: Vec<_> = self
            .entries
            .iter()
            .filter(|row| match id {
                Some(id) => row.item.file_data_id == id,
                None => row.key.contains(&query),
            })
            .take(PAGE_SIZE + 1)
            .map(|row| row.item.clone())
            .collect();
        let has_more = models.len() > PAGE_SIZE;
        models.truncate(PAGE_SIZE);
        Ok(SearchPage { models, has_more })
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
        if !path
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("m2"))
            || path.chars().any(char::is_control)
            || seen.contains(&id)
        {
            continue;
        }
        let path = path.replace('\\', "/");
        let key = path.to_lowercase();
        stored_bytes += key.len() + path.len();
        if entries.len() == MAX_MODELS || stored_bytes > MAX_MODEL_PATH_BYTES {
            return Err("listfile_limit");
        }
        seen.insert(id);
        entries.push(Entry {
            item: ModelEntry {
                file_data_id: id,
                path,
            },
            key,
        });
    }
    if entries.is_empty() {
        return Err("listfile_empty");
    }
    entries.sort_unstable_by(|a, b| {
        a.key
            .cmp(&b.key)
            .then(a.item.file_data_id.cmp(&b.item.file_data_id))
    });
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_sample(sample: &str) -> ModelList {
        ModelList {
            file_name: "fixture.csv".into(),
            entries: parse(sample.as_bytes()).unwrap(),
        }
    }

    #[test]
    fn parses_community_rows_and_ignores_non_models_and_duplicate_ids() {
        let list = from_sample("\u{feff}FileDataID;Filename\r\n# comment\r\n502;Creature\\龙\\Amber.M2\r\n502;Alias.m2\n11;World/item.blp\n8;\"World/Blue.m2\"\n0;zero.m2\ninvalid;bad.m2");
        assert_eq!(list.summary().model_count, 2);
        assert_eq!(
            list.search("CREATURE\\龙\\AMBER").unwrap().models[0].file_data_id,
            502
        );
        assert_eq!(
            list.search("502").unwrap().models[0].path,
            "Creature/龙/Amber.M2"
        );
        assert_eq!(list.search("blue").unwrap().models[0].file_data_id, 8);
        assert!(list.search("alias").unwrap().models.is_empty());
        assert!(list.search("item.blp").unwrap().models.is_empty());
    }

    #[test]
    fn limits_results_and_uses_file_ids_as_exact_matches() {
        let text: String = (1..=51)
            .map(|id| format!("{id};Creature/Model-{id:02}.m2\n"))
            .collect();
        let list = from_sample(&text);
        let page = list.search("model").unwrap();
        assert_eq!(page.models.len(), 50);
        assert_eq!(page.models[0].file_data_id, 1);
        assert!(page.has_more);
        assert_eq!(list.search("1").unwrap().models.len(), 1);
        assert!(matches!(list.search("x"), Err("listfile_query")));
    }

    #[test]
    fn rejects_missing_models_invalid_utf8_and_unbounded_lines() {
        assert!(matches!(parse(&b"1;only.blp\n"[..]), Err("listfile_empty")));
        assert!(matches!(parse(&b"1;\xff.m2"[..]), Err("listfile_format")));
        assert!(matches!(
            parse(&vec![b'a'; MAX_LINE as usize + 1][..]),
            Err("listfile_limit")
        ));
    }
}
