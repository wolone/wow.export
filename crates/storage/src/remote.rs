//! CDN discovery, bounded HTTP transfers and remote archive indexes.

use crate::{
    build::{EncodingTable, content_for_locale, load_tables, read_content},
    decode_blte_internal, invalid,
    local::{Key, format_key, parse_config, parse_key, read_limited},
    tables::RootTable,
    tact::TactKeys,
    verify_md5,
};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

const MAX_DESCRIPTOR_BYTES: usize = 1024 * 1024;

/// Selected Blizzard CDN build metadata and ordered HTTPS content bases.
#[derive(Debug)]
pub struct RemoteSelection {
    pub product: String,
    pub region: String,
    pub version: String,
    pub build_key: Key,
    pub cdn_key: Key,
    pub bases: Vec<String>,
}

impl RemoteSelection {
    /// Read version and CDN metadata, not game archive content.
    pub fn discover(product: &str, region: &str) -> io::Result<Self> {
        let patch = patch_base(product, region)?;
        let agent = https_agent();
        let versions = get_bytes(
            &agent,
            &format!("{patch}/versions"),
            None,
            MAX_DESCRIPTOR_BYTES,
        )?;
        let cdns = get_bytes(&agent, &format!("{patch}/cdns"), None, MAX_DESCRIPTOR_BYTES)?;
        let text =
            |bytes| std::str::from_utf8(bytes).map_err(|_| invalid("invalid UTF-8 CDN descriptor"));
        parse_selection(product, region, text(&versions)?, text(&cdns)?)
    }
}

/// Offset and encoded byte length of a key within a CDN archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveRange {
    pub offset: u32,
    pub size: u32,
}

fn https_agent() -> Agent {
    Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(45)))
        .timeout_per_read(Some(Duration::from_secs(10)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent()
}

fn patch_base(product: &str, region: &str) -> io::Result<String> {
    if product.is_empty()
        || !product
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(invalid("invalid CDN product"));
    }
    let host = match region {
        "cn" => "cn.version.battlenet.com.cn".to_owned(),
        "us" | "eu" | "kr" | "tw" => format!("{region}.version.battle.net"),
        _ => return Err(invalid("unsupported CDN region")),
    };
    Ok(format!("https://{host}/{product}"))
}

fn parse_selection(
    product: &str,
    region: &str,
    versions: &str,
    cdns: &str,
) -> io::Result<RemoteSelection> {
    patch_base(product, region)?;
    let version = matching_record(versions, "Region", region)?;
    let cdn = matching_record(cdns, "Name", region)?;
    let path = field(&cdn, "Path")?;
    if path.split('/').any(|component| {
        component.is_empty()
            || !component
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    }) {
        return Err(invalid("invalid CDN content path"));
    }
    let mut bases = Vec::new();
    for host in field(&cdn, "Hosts")?.split_ascii_whitespace() {
        if !host.contains('.')
            || host.split('.').any(|component| {
                component.is_empty()
                    || !component
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            })
            || host.parse::<std::net::IpAddr>().is_ok()
        {
            continue;
        }
        let base = format!("https://{host}/{path}/");
        if !bases.contains(&base) {
            bases.push(base);
        }
    }
    if bases.is_empty() {
        return Err(invalid("no valid CDN HTTPS hosts"));
    }
    Ok(RemoteSelection {
        product: product.to_owned(),
        region: region.to_owned(),
        version: field(&version, "VersionsName")?.to_owned(),
        build_key: parse_key(field(&version, "BuildConfig")?)?,
        cdn_key: parse_key(field(&version, "CDNConfig")?)?,
        bases,
    })
}

fn matching_record<'a>(
    text: &'a str,
    column: &str,
    expected: &str,
) -> io::Result<HashMap<&'a str, &'a str>> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let header = lines
        .next()
        .ok_or_else(|| invalid("empty CDN descriptor"))?;
    let headers: Vec<_> = header
        .split('|')
        .map(|value| value.split('!').next().unwrap_or("").trim())
        .collect();
    let selected = headers
        .iter()
        .position(|value| *value == column)
        .ok_or_else(|| invalid("missing region column in CDN descriptor"))?;
    for line in lines
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let values: Vec<_> = line.split('|').collect();
        if values.len() != headers.len() {
            continue;
        }
        if values[selected] == expected {
            return Ok(headers.iter().copied().zip(values).collect());
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "region not present in CDN descriptor",
    ))
}

fn field<'a>(record: &HashMap<&str, &'a str>, field: &str) -> io::Result<&'a str> {
    record
        .get(field)
        .copied()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("CDN descriptor missing required field"))
}

/// Read complete CDN index records with checked offsets and a count ceiling.
/// 16 zero bytes may pad a page boundary; the encoded content is later
/// authenticated against its full BLTE key.
pub fn parse_archive_index(
    data: &[u8],
    max_entries: usize,
) -> io::Result<HashMap<Key, ArchiveRange>> {
    let footer = data
        .len()
        .checked_sub(12)
        .ok_or_else(|| invalid("truncated CDN archive index"))?;
    let count = u32::from_le_bytes(
        data[footer..footer + 4]
            .try_into()
            .map_err(|_| invalid("invalid CDN archive count"))?,
    ) as usize;
    if count > max_entries || count.checked_mul(24).is_none_or(|length| length > footer) {
        return Err(invalid("CDN archive index exceeds size or entry limit"));
    }
    let mut remaining = &data[..footer];
    let mut entries = HashMap::new();
    for _ in 0..count {
        let key = loop {
            let (key, tail) = remaining
                .split_at_checked(16)
                .ok_or_else(|| invalid("truncated CDN archive key"))?;
            remaining = tail;
            let key: Key = key
                .try_into()
                .map_err(|_| invalid("invalid CDN archive key"))?;
            if key != [0; 16] {
                break key;
            }
        };
        let (range, tail) = remaining
            .split_at_checked(8)
            .ok_or_else(|| invalid("truncated CDN archive range"))?;
        remaining = tail;
        let size = u32::from_be_bytes(
            range[..4]
                .try_into()
                .map_err(|_| invalid("invalid CDN archive size"))?,
        );
        let offset = u32::from_be_bytes(
            range[4..]
                .try_into()
                .map_err(|_| invalid("invalid CDN archive offset"))?,
        );
        if size == 0 {
            return Err(invalid("empty CDN archive item"));
        }
        entries.insert(key, ArchiveRange { offset, size });
    }
    Ok(entries)
}

fn get_bytes(
    agent: &Agent,
    url: &str,
    range: Option<ArchiveRange>,
    limit: usize,
) -> io::Result<Vec<u8>> {
    let request = agent.get(url);
    let (request, expected_range) = if let Some(range) = range {
        if range.size == 0 || range.size as usize > limit {
            return Err(invalid("CDN range exceeds encoded size limit"));
        }
        let end = u64::from(range.offset) + u64::from(range.size) - 1;
        let range_value = format!("{}-{end}", range.offset);
        (
            request.header("Range", format!("bytes={range_value}")),
            Some((format!("bytes {range_value}/"), range.size as usize)),
        )
    } else {
        (request, None)
    };
    let mut response = request.call().map_err(io::Error::other)?;
    let status = response.status().as_u16();
    if status == 404 {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "CDN object not found",
        ));
    }
    if let Some((prefix, _)) = &expected_range {
        if status != 206
            || !response
                .headers()
                .get("content-range")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with(prefix))
        {
            return Err(invalid("CDN did not honor the exact archive range"));
        }
    } else if status != 200 {
        return Err(io::Error::other(format!("CDN HTTP {status}")));
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit || expected_range.is_some_and(|(_, expected)| bytes.len() != expected) {
        return Err(invalid("CDN body exceeds limit or range is truncated"));
    }
    Ok(bytes)
}

/// Download public community filename metadata using the original defaults.
/// No archive or game-resource payload is fetched by this helper.
pub fn download_community_listfile(cancel: &AtomicBool, max_bytes: usize) -> io::Result<Vec<u8>> {
    const SOURCES: [&str; 2] = [
        "https://github.com/wowdev/wow-listfile/releases/latest/download/community-listfile.csv",
        "https://www.kruithne.net/wow.export/data/listfile/master",
    ];
    let agent = https_agent();
    let mut last = io::Error::other("Listfile unavailable");
    for url in SOURCES {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "listfile loading cancelled",
            ));
        }
        match get_bytes(&agent, url, None, max_bytes) {
            Ok(bytes) => {
                if cancel.load(Ordering::Relaxed) {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "listfile loading cancelled",
                    ));
                }
                return Ok(bytes);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Download a named public WoWDBDefs table definition, using original defaults.
/// The caller matches the requested build/layout before storing the metadata.
pub fn download_dbd(table: &str, cancel: &AtomicBool, max_bytes: usize) -> io::Result<Vec<u8>> {
    if table.is_empty()
        || table.len() > 128
        || !table
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(invalid("invalid DBD table name"));
    }
    let sources = [
        format!(
            "https://raw.githubusercontent.com/wowdev/WoWDBDefs/refs/heads/master/definitions/{table}.dbd"
        ),
        format!("https://www.kruithne.net/wow.export/data/dbd/?def={table}"),
    ];
    download_public_metadata(sources, cancel, max_bytes)
}

/// Public mapping of DB2 FileDataIDs to their canonical definition names.
pub fn download_dbd_manifest(cancel: &AtomicBool, max_bytes: usize) -> io::Result<Vec<u8>> {
    download_public_metadata(
        [
            String::from(
                "https://raw.githubusercontent.com/wowdev/WoWDBDefs/refs/heads/master/manifest.json",
            ),
            String::from("https://www.kruithne.net/wow.export/data/dbd"),
        ],
        cancel,
        max_bytes,
    )
}

/// Public community TACT metadata, not game content.
pub fn download_tact_keys(cancel: &AtomicBool, max_bytes: usize) -> io::Result<Vec<u8>> {
    download_public_metadata(
        [
            String::from("https://raw.githubusercontent.com/wowdev/TACTKeys/master/WoW.txt"),
            String::from("https://www.kruithne.net/wow.export/data/tact/wow"),
        ],
        cancel,
        max_bytes,
    )
}

fn download_public_metadata(
    sources: [String; 2],
    cancel: &AtomicBool,
    max_bytes: usize,
) -> io::Result<Vec<u8>> {
    let agent = https_agent();
    let mut last = io::Error::other("Public metadata unavailable");
    for url in sources {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Metadata loading cancelled",
            ));
        }
        match get_bytes(&agent, &url, None, max_bytes) {
            Ok(bytes) => return Ok(bytes),
            Err(error) => last = error,
        }
    }
    Err(last)
}

const MAX_ARCHIVE_INDEX_BYTES: usize = 64 * 1024 * 1024;

/// Content-addressed, bounded, best-effort disk cache.
pub struct CdnCache {
    directory: PathBuf,
    max_bytes: u64,
}

impl CdnCache {
    /// Create or open a dedicated cache directory with a storage quota.
    pub fn open(directory: &Path, max_bytes: u64) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        Ok(Self {
            directory: directory.to_owned(),
            max_bytes,
        })
    }

    fn path(&self, kind: &str, key: Key) -> PathBuf {
        self.directory.join(format!("{kind}-{}", format_key(&key)))
    }

    fn get(&self, kind: &str, key: Key, limit: usize) -> Option<Vec<u8>> {
        let mut file = read_limited(&self.path(kind, key), limit.checked_add(16)?).ok()?;
        let digest: Key = file.get(..16)?.try_into().ok()?;
        verify_md5(file.get(16..)?, digest).ok()?;
        file.drain(..16);
        Some(file)
    }

    fn put(&self, kind: &str, key: Key, bytes: &[u8]) -> io::Result<()> {
        let path = self.path(kind, key);
        if path.exists() {
            return Ok(());
        }
        // ponytail: quota checked on insertion, with no eviction of user files.
        // Add indexed LRU accounting only if real-world profiling justifies it.
        let used = fs::read_dir(&self.directory)?.try_fold(0u64, |sum, entry| {
            let meta = entry?.metadata()?;
            Ok::<_, io::Error>(sum.saturating_add(if meta.is_file() { meta.len() } else { 0 }))
        })?;
        if used.saturating_add(bytes.len() as u64).saturating_add(16) > self.max_bytes {
            return Ok(());
        }
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(()),
            Err(error) => return Err(error),
        };
        // A partially written cache entry is rejected by its stored checksum.
        file.write_all(&md5::compute(bytes).0)?;
        file.write_all(bytes)?;
        Ok(())
    }
}

struct RemoteStore {
    agent: Agent,
    bases: Vec<String>,
    archives: Vec<Key>,
    next_archive: usize,
    locations: HashMap<Key, (Key, ArchiveRange)>,
    max_entries: usize,
    cache: Option<CdnCache>,
    keys: Option<Arc<TactKeys>>,
}

impl RemoteStore {
    fn fetch(
        &self,
        relative: &str,
        range: Option<ArchiveRange>,
        limit: usize,
        cancel: &AtomicBool,
    ) -> io::Result<Vec<u8>> {
        let mut last_error = None;
        let mut not_found = false;
        for base in &self.bases {
            check_cancel(cancel)?;
            match get_bytes(&self.agent, &format!("{base}{relative}"), range, limit) {
                Ok(bytes) => {
                    check_cancel(cancel)?;
                    return Ok(bytes);
                }
                Err(error) => {
                    not_found |= error.kind() == io::ErrorKind::NotFound;
                    last_error = Some(error);
                }
            }
        }
        if not_found {
            Err(io::Error::new(
                io::ErrorKind::NotFound,
                "CDN object not found at available hosts",
            ))
        } else {
            Err(last_error.unwrap_or_else(|| invalid("no CDN hosts configured")))
        }
    }

    fn cached(&self, kind: &str, key: Key, limit: usize) -> Option<Vec<u8>> {
        self.cache.as_ref()?.get(kind, key, limit)
    }

    fn remember(&self, kind: &str, key: Key, bytes: &[u8]) {
        if let Some(cache) = &self.cache
            && let Err(error) = cache.put(kind, key, bytes)
        {
            eprintln!("CDN cache write skipped: {error}");
        }
    }

    fn config(&self, key: Key, cancel: &AtomicBool) -> io::Result<HashMap<String, String>> {
        check_cancel(cancel)?;
        if let Some(bytes) = self.cached("config", key, MAX_DESCRIPTOR_BYTES)
            && let Ok(config) = parse_config(&bytes, key)
        {
            return Ok(config);
        }
        let bytes = self.fetch(&key_path("config", key), None, MAX_DESCRIPTOR_BYTES, cancel)?;
        let config = parse_config(&bytes, key)?;
        self.remember("config", key, &bytes);
        Ok(config)
    }

    fn locate(&mut self, key: Key, cancel: &AtomicBool) -> io::Result<(Key, ArchiveRange)> {
        if let Some(location) = self.locations.get(&key) {
            return Ok(*location);
        }
        // ponytail: lazily scan archive indexes in order while caching them.
        // Introduce concurrent prefetch only when measured latency warrants it.
        while let Some(&archive) = self.archives.get(self.next_archive) {
            check_cancel(cancel)?;
            let remaining = self.max_entries.saturating_sub(self.locations.len());
            let parsed = self
                .cached("index", archive, MAX_ARCHIVE_INDEX_BYTES)
                .and_then(|bytes| parse_archive_index(&bytes, remaining).ok());
            let index = match parsed {
                Some(index) => index,
                None => {
                    let bytes = self.fetch(
                        &format!("{}.index", key_path("data", archive)),
                        None,
                        MAX_ARCHIVE_INDEX_BYTES,
                        cancel,
                    )?;
                    let index = parse_archive_index(&bytes, remaining)?;
                    self.remember("index", archive, &bytes);
                    index
                }
            };
            self.next_archive += 1;
            for (entry_key, range) in index {
                self.locations.entry(entry_key).or_insert((archive, range));
            }
            if let Some(location) = self.locations.get(&key) {
                return Ok(*location);
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "encoding key not found in CDN archives",
        ))
    }

    fn read(
        &mut self,
        key: Key,
        max_encoded: usize,
        max_decoded: usize,
        cancel: &AtomicBool,
    ) -> io::Result<Vec<u8>> {
        check_cancel(cancel)?;
        if let Some(bytes) = self.cached("data", key, max_encoded) {
            match decode_blte_internal(&bytes, key, max_decoded, self.keys.as_deref()) {
                Ok(decoded) => return Ok(decoded),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Unsupported | io::ErrorKind::NotFound
                    ) =>
                {
                    return Err(error);
                }
                Err(_) => {}
            }
        }
        let bytes = if let Some(&(archive, range)) = self.locations.get(&key) {
            self.fetch(&key_path("data", archive), Some(range), max_encoded, cancel)?
        } else {
            match self.fetch(&key_path("data", key), None, max_encoded, cancel) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    let (archive, range) = self.locate(key, cancel)?;
                    self.fetch(&key_path("data", archive), Some(range), max_encoded, cancel)?
                }
                Err(error) => return Err(error),
            }
        };
        let decoded = decode_blte_internal(&bytes, key, max_decoded, self.keys.as_deref())?;
        self.remember("data", key, &bytes);
        Ok(decoded)
    }
}

fn key_path(kind: &str, key: Key) -> String {
    let hex = format_key(&key);
    format!("{kind}/{}/{}/{hex}", &hex[..2], &hex[2..4])
}

fn check_cancel(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "CDN task cancelled",
        ));
    }
    Ok(())
}

/// Remote CASC build loaded through its validated HTTPS CDN selection.
pub struct RemoteBuild {
    storage: RemoteStore,
    encoding: EncodingTable,
    root: RootTable,
    install: Option<crate::build::InstallKeys>,
}

impl RemoteBuild {
    /// Load build tables without fetching unrelated game resources.
    /// The cancellation flag is checked between bounded requests and indexes.
    pub fn open(
        selection: RemoteSelection,
        cache: Option<CdnCache>,
        max_entries: usize,
        max_metadata_size: usize,
        cancel: &AtomicBool,
    ) -> io::Result<Self> {
        Self::open_with_keys(
            selection,
            cache,
            max_entries,
            max_metadata_size,
            cancel,
            None,
        )
    }

    /// Load remote metadata with an explicitly imported local TACT keyring.
    pub fn open_with_keys(
        selection: RemoteSelection,
        cache: Option<CdnCache>,
        max_entries: usize,
        max_metadata_size: usize,
        cancel: &AtomicBool,
        keys: Option<Arc<TactKeys>>,
    ) -> io::Result<Self> {
        Self::open_with_agent(
            https_agent(),
            selection,
            cache,
            max_entries,
            max_metadata_size,
            cancel,
            keys,
        )
    }

    fn open_with_agent(
        agent: Agent,
        selection: RemoteSelection,
        cache: Option<CdnCache>,
        max_entries: usize,
        max_metadata_size: usize,
        cancel: &AtomicBool,
        keys: Option<Arc<TactKeys>>,
    ) -> io::Result<Self> {
        let mut storage = RemoteStore {
            agent,
            bases: selection.bases,
            archives: Vec::new(),
            next_archive: 0,
            locations: HashMap::new(),
            max_entries,
            cache,
            keys,
        };
        let config = storage.config(selection.build_key, cancel)?;
        let cdn = storage.config(selection.cdn_key, cancel)?;
        if let Some(archives) = cdn.get("archives") {
            for hex in archives.split_ascii_whitespace() {
                if storage.archives.len() >= 16_384 {
                    return Err(invalid("CDN archive list exceeds limit"));
                }
                storage.archives.push(parse_key(hex)?);
            }
        }
        let (encoding, root) = load_tables(
            &config,
            max_entries,
            max_metadata_size,
            |key, encoded, decoded| storage.read(key, encoded, decoded, cancel),
        )?;
        Ok(Self {
            storage,
            encoding,
            root,
            install: crate::build::install_keys(&config)?,
        })
    }

    pub fn read_install_manifest(
        &mut self,
        max_size: usize,
        cancel: &AtomicBool,
    ) -> io::Result<Vec<u8>> {
        check_cancel(cancel)?;
        crate::build::read_install_data(
            &self.encoding,
            self.install,
            max_size,
            |key, encoded, decoded| self.storage.read(key, encoded, decoded, cancel),
        )
    }
    pub fn read_content_key(
        &mut self,
        content: Key,
        max_size: usize,
        cancel: &AtomicBool,
    ) -> io::Result<Vec<u8>> {
        check_cancel(cancel)?;
        read_content(
            &self.encoding,
            content,
            max_size,
            max_size,
            |key, encoded, decoded| self.storage.read(key, encoded, decoded, cancel),
        )
    }

    /// IDs available in the requested locale, independent of download state.
    pub fn file_ids(&self, locale: u32) -> Vec<u32> {
        self.root.file_ids(locale)
    }

    /// Resolve and verify one requested asset, fetching a precise range when archived.
    pub fn read_file(
        &mut self,
        id: u32,
        locale: u32,
        max_encoded: usize,
        max_decoded: usize,
        cancel: &AtomicBool,
    ) -> io::Result<Vec<u8>> {
        check_cancel(cancel)?;
        let content = content_for_locale(&self.root, id, locale)?;
        read_content(
            &self.encoding,
            content,
            max_encoded,
            max_decoded,
            |key, encoded, decoded| self.storage.read(key, encoded, decoded, cancel),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn remote_build_reads_verified_content_from_synthetic_cdn() -> io::Result<()> {
        let fixture = crate::build::tests::synthetic_fixture();
        let cdn_config = b"# CDN Configuration\narchives = \n";
        let cdn_key = md5::compute(cdn_config).0;
        let mut responses = HashMap::new();
        responses.insert(
            format!("/{}", key_path("config", fixture.build_key)),
            fixture.config.into_bytes(),
        );
        responses.insert(
            format!("/{}", key_path("config", cdn_key)),
            cdn_config.to_vec(),
        );
        for (key, bytes) in fixture.objects {
            responses.insert(format!("/{}", key_path("data", key)), bytes);
        }
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let base = format!("http://{}/", listener.local_addr()?);
        let server = std::thread::spawn(move || -> io::Result<()> {
            for _ in 0..5 {
                let (mut stream, _) = listener.accept()?;
                stream.set_read_timeout(Some(Duration::from_secs(2)))?;
                let mut request = [0; 4096];
                let size = stream.read(&mut request)?;
                let text = String::from_utf8_lossy(&request[..size]);
                let path = text
                    .lines()
                    .next()
                    .and_then(|line| line.split_ascii_whitespace().nth(1))
                    .ok_or_else(|| invalid("missing synthetic HTTP request path"))?;
                let body = responses
                    .get(path)
                    .ok_or_else(|| invalid("unexpected synthetic CDN resource"))?;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )?;
                stream.write_all(body)?;
            }
            Ok(())
        });
        let agent = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(3)))
            .http_status_as_error(false)
            .proxy(None)
            .build()
            .new_agent();
        let cancel = AtomicBool::new(false);
        let selection = RemoteSelection {
            product: "wow".into(),
            region: "us".into(),
            version: "synthetic".into(),
            build_key: fixture.build_key,
            cdn_key,
            bases: vec![base],
        };
        let mut build =
            RemoteBuild::open_with_agent(agent, selection, None, 10, 4096, &cancel, None)?;
        assert_eq!(build.file_ids(2), [42]);
        assert_eq!(
            build.read_file(42, 2, 1024, 1024, &cancel)?,
            fixture.payload
        );
        server.join().expect("synthetic CDN")?;
        Ok(())
    }

    #[test]
    fn archived_download_and_cache_are_verified() -> io::Result<()> {
        let path = std::env::temp_dir().join(format!("wow-export-cdn-{}", std::process::id()));
        fs::create_dir(&path)?;
        let result = (|| -> io::Result<()> {
            let encoded = b"BLTE\0\0\0\0Nsynthetic remote";
            let key = md5::compute(encoded).0;
            let archive = [7; 16];
            let mut index = key.to_vec();
            index.extend((encoded.len() as u32).to_be_bytes());
            index.extend(5u32.to_be_bytes());
            index.extend(1u32.to_le_bytes());
            index.extend([0; 8]);
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
            let base = format!("http://{}/", listener.local_addr()?);
            let index_response = [
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    index.len()
                )
                .into_bytes(),
                index,
            ]
            .concat();
            let range_response = [format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 5-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", encoded.len()+4, encoded.len()+5, encoded.len()).into_bytes(), encoded.to_vec()].concat();
            let server = std::thread::spawn(move || -> io::Result<()> {
                for response in [
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_vec(),
                    index_response,
                    range_response,
                ] {
                    let (mut stream, _) = listener.accept()?;
                    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
                    let mut request = [0; 4096];
                    let _ = stream.read(&mut request)?;
                    stream.write_all(&response)?;
                }
                Ok(())
            });
            let mut store = RemoteStore {
                agent: Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(3)))
                    .http_status_as_error(false)
                    .proxy(None)
                    .build()
                    .new_agent(),
                bases: vec![base],
                archives: vec![archive],
                next_archive: 0,
                locations: HashMap::new(),
                max_entries: 2,
                cache: Some(CdnCache::open(&path, 4096)?),
                keys: None,
            };
            let cancel = AtomicBool::new(false);
            assert_eq!(store.read(key, 1024, 1024, &cancel)?, b"synthetic remote");
            server.join().expect("synthetic CDN server")?;
            // The server has closed. A second read can only succeed from cache.
            assert_eq!(store.read(key, 1024, 1024, &cancel)?, b"synthetic remote");
            cancel.store(true, Ordering::Relaxed);
            assert_eq!(
                store.read(key, 1024, 1024, &cancel).unwrap_err().kind(),
                io::ErrorKind::Interrupted
            );
            Ok(())
        })();
        fs::remove_dir_all(path)?;
        result
    }

    #[test]
    fn metadata_and_padded_archive_indexes_are_bounded() {
        let versions = format!(
            "Region!STRING:0|BuildConfig!HEX:16|CDNConfig!HEX:16|VersionsName!STRING:0\nus|{}|{}|11.2.0",
            "01".repeat(16),
            "02".repeat(16)
        );
        let cdns = "Name!STRING:0|Path!STRING:0|Hosts!STRING:0\nus|tpr/wow|cdn.example.org cdn2.example.org cdn.example.org";
        let selection = parse_selection("wow", "us", &versions, cdns).unwrap();
        assert_eq!(selection.build_key, [1; 16]);
        assert_eq!(
            selection.bases,
            [
                "https://cdn.example.org/tpr/wow/",
                "https://cdn2.example.org/tpr/wow/"
            ]
        );
        assert!(parse_selection("../bad", "us", &versions, cdns).is_err());
        assert!(
            parse_selection(
                "wow",
                "us",
                &versions,
                "Name|Path|Hosts\nus|../root|abc.org"
            )
            .is_err()
        );

        let mut archive = Vec::new();
        archive.extend([1; 16]);
        archive.extend(5u32.to_be_bytes());
        archive.extend(10u32.to_be_bytes());
        archive.extend([0; 16]); // page-boundary padding
        archive.extend([2; 16]);
        archive.extend(7u32.to_be_bytes());
        archive.extend(15u32.to_be_bytes());
        archive.extend(2u32.to_le_bytes());
        archive.extend([0; 8]);
        let index = parse_archive_index(&archive, 2).unwrap();
        assert_eq!(
            index[&[2; 16]],
            ArchiveRange {
                offset: 15,
                size: 7
            }
        );
        assert!(parse_archive_index(&archive, 1).is_err());
        assert!(parse_archive_index(&archive[..20], 2).is_err());
    }

    #[test]
    fn http_range_requires_exact_partial_response_and_bounded_body() -> io::Result<()> {
        fn serve(response: &'static [u8]) -> io::Result<String> {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
            let url = format!("http://{}/test", listener.local_addr()?);
            std::thread::spawn(move || {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut request = [0; 4096];
                    let _ = stream.read(&mut request);
                    let _ = stream.write_all(response);
                }
            });
            Ok(url)
        }
        let agent = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(3)))
            .http_status_as_error(false)
            .proxy(None)
            .build()
            .new_agent();
        let range = Some(ArchiveRange { offset: 3, size: 4 });
        let ok = serve(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-6/10\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest")?;
        assert_eq!(get_bytes(&agent, &ok, range, 4)?, b"test");
        let wrong =
            serve(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest")?;
        assert!(get_bytes(&agent, &wrong, range, 4).is_err());
        let oversized =
            serve(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest")?;
        assert!(get_bytes(&agent, &oversized, None, 3).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires public Blizzard metadata network access"]
    fn live_patch_metadata() -> io::Result<()> {
        let region = std::env::var("WOW_EXPORT_CDN_REGION").unwrap_or_else(|_| "us".to_owned());
        let selection = RemoteSelection::discover("wow", &region)?;
        println!(
            "CDN metadata: {} {} {}, {} HTTPS hosts",
            selection.product,
            selection.region,
            selection.version,
            selection.bases.len()
        );
        assert!(!selection.bases.is_empty());
        Ok(())
    }
}
