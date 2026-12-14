// Format behavior ported from wow.export (MIT); see the repository LICENSE.
mod blp;
mod blte;
mod material;
mod mesh;
mod tables;
#[cfg(test)]
mod tests;

use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

type Key = [u8; 16];
type CascResult<T> = Result<T, &'static str>;
const MAX_CONFIG: u64 = 256 * 1024;
const MAX_INDEX: u64 = 32 * 1024 * 1024;
const MAX_ENCODED: usize = 128 * 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetSummary {
    file_data_id: u32,
    byte_length: usize,
    md5: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSummary {
    model: AssetSummary,
    texture: Option<AssetSummary>,
    texture_file_data_id: Option<u32>,
    texture_error: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum AvailabilityStatus {
    Indexed,
    NotLocal,
    NotInRoot,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAvailability {
    file_data_id: u32,
    status: AvailabilityStatus,
}

type LocalKey = [u8; 9];

struct Local {
    directory: PathBuf,
    indexes: Vec<String>,
}

impl Local {
    fn open(directory: &Path) -> CascResult<Self> {
        if !directory.is_absolute() {
            return Err("missing_manifest");
        }
        let directory = directory.canonicalize().map_err(casc_io)?;
        let storage = safe_path(&directory, Path::new("Data/data"))?;
        let mut indexes = Vec::new();
        for entry in fs::read_dir(storage).map_err(casc_io)? {
            let entry = entry.map_err(casc_io)?;
            if !entry.file_type().map_err(casc_io)?.is_file() {
                continue;
            }
            let Some(name) = entry.file_name().into_string().ok() else {
                continue;
            };
            if name.strip_suffix(".idx").is_some_and(|name| {
                name.len() == 10 && name.bytes().all(|byte| byte.is_ascii_hexdigit())
            }) {
                indexes.push(name);
                if indexes.len() > 4096 {
                    return Err("casc_limit");
                }
            }
        }
        // Each two-character bucket has successive index generations.
        indexes.sort_unstable_by(|a, b| b.to_ascii_lowercase().cmp(&a.to_ascii_lowercase()));
        indexes.dedup_by(|a, b| a[..2].eq_ignore_ascii_case(&b[..2]));
        if indexes.is_empty() {
            return Err("casc_missing");
        }
        Ok(Self { directory, indexes })
    }

    fn read(&self, encoded: Key, content: Key) -> CascResult<Vec<u8>> {
        let storage = Path::new("Data/data");
        for index in &self.indexes {
            let index = read_small(&self.directory, &storage.join(index), MAX_INDEX)?;
            let Some(entry) = find_index(&index, encoded)? else {
                continue;
            };
            let size = entry
                .size
                .checked_sub(30)
                .filter(|&size| size >= 9)
                .ok_or("casc_corrupt")?;
            if size > MAX_ENCODED {
                return Err("casc_limit");
            }
            let path = storage.join(format!("data.{:03}", entry.archive));
            let mut archive = open_file(&self.directory, &path)?;
            let offset = entry.offset + 30;
            if offset + size as u64 > archive.metadata().map_err(casc_io)?.len() {
                return Err("casc_corrupt");
            }
            let mut raw = vec![0; size];
            archive.seek(SeekFrom::Start(offset)).map_err(casc_io)?;
            archive.read_exact(&mut raw).map_err(casc_io)?;
            let output = blte::decode(&raw, encoded)?;
            if md5::compute(&output).0 != content {
                return Err("casc_corrupt");
            }
            return Ok(output);
        }
        Err("casc_missing")
    }
    fn available_keys(&self, mut pending: HashSet<LocalKey>) -> CascResult<HashSet<LocalKey>> {
        let storage = Path::new("Data/data");
        let mut available = HashSet::new();
        let mut archives = HashMap::new();
        for index in &self.indexes {
            if pending.is_empty() {
                break;
            }
            let index = read_small(&self.directory, &storage.join(index), MAX_INDEX)?;
            for row in index_rows(&index)? {
                let key = local_key(row);
                if !pending.remove(&key) {
                    continue;
                }
                let entry = parse_index_entry(row)?;
                let length = match archives.entry(entry.archive) {
                    std::collections::hash_map::Entry::Occupied(saved) => *saved.get(),
                    std::collections::hash_map::Entry::Vacant(empty) => {
                        let path = storage.join(format!("data.{:03}", entry.archive));
                        let len = match open_file(&self.directory, &path) {
                            Ok(archive) => Some(archive.metadata().map_err(casc_io)?.len()),
                            Err("casc_missing") => None,
                            Err(error) => return Err(error),
                        };
                        *empty.insert(len)
                    }
                };
                if entry.size >= 39
                    && length.is_some_and(|len| entry.offset + entry.size as u64 <= len)
                {
                    available.insert(key);
                }
                if pending.is_empty() {
                    break;
                }
            }
        }
        Ok(available)
    }
}

struct Entry {
    archive: u32,
    offset: u64,
    size: usize,
}

fn index_rows(index: &[u8]) -> CascResult<impl Iterator<Item = &[u8]>> {
    let head_len = le32(index, 0)? as usize;
    let pos = head_len.checked_add(23).ok_or("casc_corrupt")? & !15;
    let size = le32(index, pos)? as usize;
    let rows = bytes(index, pos + 8, size)?;
    if size % 18 != 0 {
        return Err("casc_corrupt");
    }
    Ok(rows.chunks_exact(18))
}

// Local index records carry the first nine bytes of a full encoding key.
fn local_key(key: &[u8]) -> LocalKey {
    key[..9].try_into().unwrap()
}

fn parse_index_entry(row: &[u8]) -> CascResult<Entry> {
    let packed = be32(row, 10)?;
    Ok(Entry {
        archive: u32::from(row[9]) << 2 | packed >> 30,
        offset: u64::from(packed & 0x3fffffff),
        size: le32(row, 14)? as usize,
    })
}

fn find_index(index: &[u8], key: Key) -> CascResult<Option<Entry>> {
    let prefix = local_key(&key);
    index_rows(index)?
        .find(|row| local_key(row) == prefix)
        .map(parse_index_entry)
        .transpose()
}

fn safe_path(root: &Path, relative: &Path) -> CascResult<PathBuf> {
    let path = root.join(relative).canonicalize().map_err(casc_io)?;
    if !path.starts_with(root) {
        return Err("casc_unsafe_path");
    }
    Ok(path)
}

fn open_file(root: &Path, relative: &Path) -> CascResult<File> {
    let path = safe_path(root, relative)?;
    if !fs::metadata(&path).map_err(casc_io)?.is_file() {
        return Err("casc_corrupt");
    }
    File::open(path).map_err(casc_io)
}

fn read_small(root: &Path, relative: &Path, limit: u64) -> CascResult<Vec<u8>> {
    let mut out = Vec::new();
    open_file(root, relative)?
        .take(limit + 1)
        .read_to_end(&mut out)
        .map_err(casc_io)?;
    if out.len() as u64 > limit {
        return Err("casc_limit");
    }
    Ok(out)
}

fn casc_io(error: io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::NotFound => "casc_missing",
        io::ErrorKind::UnexpectedEof => "casc_corrupt",
        _ => "unreadable",
    }
}

fn hex_key(hex: &str) -> CascResult<Key> {
    if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("casc_corrupt");
    }
    let mut key = [0; 16];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| "casc_corrupt")?;
    }
    Ok(key)
}

fn build_key(manifest: &str) -> CascResult<Key> {
    let mut lines = manifest.trim_start_matches('\u{feff}').lines();
    let header: Vec<_> = lines
        .next()
        .ok_or("invalid_manifest")?
        .split('|')
        .map(|field| field.split('!').next().unwrap_or_default().trim())
        .collect();
    let column = |name| {
        header
            .iter()
            .position(|field| *field == name)
            .ok_or("invalid_manifest")
    };
    let (product, active, build) = (column("Product")?, column("Active")?, column("Build Key")?);
    let mut selected = None;
    for line in lines
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let row: Vec<_> = line.split('|').map(str::trim).collect();
        if row.len() != header.len() {
            return Err("invalid_manifest");
        }
        if row[product] == "wow" && row[active] == "1" {
            let key = hex_key(row[build]).map_err(|_| "invalid_manifest")?;
            if selected.is_some_and(|other| other != key) {
                return Err("casc_unsupported");
            }
            selected = Some(key);
        }
    }
    selected.ok_or("unsupported_product")
}

fn config_key(config: &str, field: &str, pos: usize) -> CascResult<Key> {
    for (key, value) in config.lines().filter_map(|line| line.split_once('=')) {
        if key.trim() == field {
            let raw = value
                .split_ascii_whitespace()
                .nth(pos)
                .ok_or("casc_corrupt")?;
            return hex_key(raw);
        }
    }
    Err("casc_corrupt")
}

struct ModelSource {
    local: Local,
    encoding: Vec<u8>,
    root: Vec<u8>,
    locale: u32,
}

impl ModelSource {
    fn open(directory: &Path, locale: &str) -> CascResult<Self> {
        let locale = match locale {
            "enUS" => 0x2,
            "zhCN" => 0x40,
            _ => return Err("casc_unsupported"),
        };
        let local = Local::open(directory)?;
        let manifest = read_small(&local.directory, Path::new(".build.info"), MAX_CONFIG)?;
        let build = build_key(std::str::from_utf8(&manifest).map_err(|_| "invalid_manifest")?)?;
        let build_hex = format!("{:x}", md5::Digest(build));
        let config_path = Path::new("Data/config")
            .join(&build_hex[..2])
            .join(&build_hex[2..4])
            .join(&build_hex);
        let config = read_small(&local.directory, &config_path, MAX_CONFIG)?;
        if md5::compute(&config).0 != build {
            return Err("casc_corrupt");
        }
        let config = std::str::from_utf8(&config).map_err(|_| "casc_corrupt")?;
        let encoding = local.read(
            config_key(config, "encoding", 1)?,
            config_key(config, "encoding", 0)?,
        )?;
        let root_ckey = config_key(config, "root", 0)?;
        let root = local.read(tables::encoding_key(&encoding, root_ckey)?, root_ckey)?;
        Ok(Self {
            local,
            encoding,
            root,
            locale,
        })
    }

    fn read_file(&self, file_data_id: u32) -> CascResult<(AssetSummary, Vec<u8>)> {
        let content = tables::root_key(&self.root, file_data_id, self.locale)?;
        let data = self
            .local
            .read(tables::encoding_key(&self.encoding, content)?, content)?;
        let summary = AssetSummary {
            file_data_id,
            byte_length: data.len(),
            md5: format!("{:x}", md5::Digest(content)),
        };
        Ok((summary, data))
    }
}

pub fn preview_model(directory: &Path, file_id: u32, locale: &str) -> CascResult<Vec<u8>> {
    if file_id == 0 {
        return Err("casc_invalid_id");
    }
    let source = ModelSource::open(directory, locale)?;
    let (_, model) = source.read_file(file_id)?;
    let skin_id = mesh::skin_file_id(&model)?;
    let (_, skin) = source.read_file(skin_id).map_err(|error| {
        if error == "casc_missing" {
            "preview_skin_missing"
        } else {
            error
        }
    })?;
    mesh::encode(&model, &skin, |id| {
        source.read_file(id).map(|(_, data)| data)
    })
}

pub fn preview_texture(directory: &Path, file_id: u32, locale: &str) -> CascResult<Vec<u8>> {
    if file_id == 0 {
        return Err("casc_invalid_id");
    }
    let (_, data) = ModelSource::open(directory, locale)?.read_file(file_id)?;
    if !data.starts_with(b"BLP2") {
        return Err("casc_not_texture");
    }
    let texture = blp::decode(&data)?;
    // Little-endian dimensions followed by tightly packed, straight-alpha RGBA.
    let mut packet = Vec::with_capacity(8 + texture.rgba.len());
    packet.extend_from_slice(&texture.width.to_le_bytes());
    packet.extend_from_slice(&texture.height.to_le_bytes());
    packet.extend_from_slice(&texture.rgba);
    Ok(packet)
}

pub fn check_model_availability(
    directory: &Path,
    file_ids: &[u32],
    locale: &str,
) -> CascResult<Vec<ModelAvailability>> {
    if file_ids.len() > 50 {
        return Err("casc_limit");
    }
    if file_ids.contains(&0) {
        return Err("casc_invalid_id");
    }
    if file_ids.is_empty() {
        return Ok(Vec::new());
    }
    let source = ModelSource::open(directory, locale)?;
    let content_keys = tables::root_keys(
        &source.root,
        file_ids.iter().copied().collect(),
        source.locale,
    )?;
    let encoded =
        tables::encoding_keys(&source.encoding, content_keys.values().copied().collect())?;
    let hits = source
        .local
        .available_keys(encoded.values().map(|key| local_key(key)).collect())?;
    Ok(file_ids
        .iter()
        .map(|&file_data_id| {
            let status = match content_keys.get(&file_data_id) {
                None => AvailabilityStatus::NotInRoot,
                Some(content)
                    if encoded
                        .get(content)
                        .is_some_and(|key| hits.contains(&local_key(key))) =>
                {
                    AvailabilityStatus::Indexed
                }
                Some(_) => AvailabilityStatus::NotLocal,
            };
            ModelAvailability {
                file_data_id,
                status,
            }
        })
        .collect())
}

pub fn inspect_model(directory: &Path, file_id: u32, locale: &str) -> CascResult<ModelSummary> {
    if file_id == 0 {
        return Err("casc_invalid_id");
    }
    let source = ModelSource::open(directory, locale)?;
    let (model, data) = source.read_file(file_id)?;
    let texture_file_data_id = tables::first_texture(&data)?;
    drop(data);
    let (texture, texture_error) = match texture_file_data_id.map(|id| source.read_file(id)) {
        Some(Ok((summary, data))) if data.starts_with(b"BLP2") => (Some(summary), None),
        Some(Ok(_)) => (None, Some("casc_not_texture")),
        Some(Err(error)) => (None, Some(error)),
        None => (None, None),
    };
    Ok(ModelSummary {
        model,
        texture,
        texture_file_data_id,
        texture_error,
    })
}

fn bytes(data: &[u8], offset: usize, len: usize) -> CascResult<&[u8]> {
    data.get(offset..offset.checked_add(len).ok_or("casc_corrupt")?)
        .ok_or("casc_corrupt")
}

fn le32(data: &[u8], offset: usize) -> CascResult<u32> {
    Ok(u32::from_le_bytes(
        bytes(data, offset, 4)?.try_into().unwrap(),
    ))
}

fn be32(data: &[u8], offset: usize) -> CascResult<u32> {
    Ok(u32::from_be_bytes(
        bytes(data, offset, 4)?.try_into().unwrap(),
    ))
}
