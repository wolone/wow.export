//! End-to-end content resolution for a selected CASC build.

use crate::{
    invalid,
    local::{Key, LocalCasc, parse_key},
    tables::{EncodingEntry, RootTable, parse_encoding, parse_root},
    tact::TactKeys,
    verify_md5,
};
use std::{collections::HashMap, io, path::Path, sync::Arc};

pub(crate) type EncodingTable = HashMap<Key, EncodingEntry>;
pub(crate) type InstallKeys = (Key, Option<Key>);
pub(crate) fn install_keys(config: &HashMap<String, String>) -> io::Result<Option<InstallKeys>> {
    let Some(raw) = config.get("install") else {
        return Ok(None);
    };
    let mut keys = raw.split_ascii_whitespace();
    let content = parse_key(
        keys.next()
            .ok_or_else(|| invalid("missing install content key"))?,
    )?;
    let encoded = keys.next().map(parse_key).transpose()?;
    if keys.next().is_some() {
        return Err(invalid("too many install keys"));
    }
    Ok(Some((content, encoded)))
}

pub(crate) fn read_install_data(
    encoding: &EncodingTable,
    keys: Option<InstallKeys>,
    max_size: usize,
    mut read_encoded: impl FnMut(Key, usize, usize) -> io::Result<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    let (content, direct) = keys
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "build has no install manifest"))?;
    if let Some(key) = direct
        && let Ok(bytes) = read_encoded(key, max_size, max_size)
        && verify_md5(&bytes, content).is_ok()
    {
        return Ok(bytes);
    }
    read_content(encoding, content, max_size, max_size, read_encoded)
}

/// Loaded local build: archive indexes, encoding and root tables.
pub struct LocalBuild {
    storage: LocalCasc,
    encoding: EncodingTable,
    root: RootTable,
    install: Option<InstallKeys>,
}

impl LocalBuild {
    /// Load and validate build configuration, encoding and root metadata.
    /// The caller bounds record counts and each metadata file's size.
    pub fn open(
        installation: &Path,
        build_key: Key,
        max_entries: usize,
        max_metadata_size: usize,
    ) -> io::Result<Self> {
        Self::open_with_keys(
            installation,
            build_key,
            max_entries,
            max_metadata_size,
            None,
        )
    }

    /// Load a local build using explicitly imported TACT keys when needed.
    pub fn open_with_keys(
        installation: &Path,
        build_key: Key,
        max_entries: usize,
        max_metadata_size: usize,
        keys: Option<Arc<TactKeys>>,
    ) -> io::Result<Self> {
        let storage = LocalCasc::open(installation, max_entries)?.with_keys(keys);
        let config = storage.read_config(build_key)?;
        let (encoding, root) = load_tables(
            &config,
            max_entries,
            max_metadata_size,
            |key, encoded, decoded| storage.read(key, encoded, decoded),
        )?;
        Ok(Self {
            storage,
            encoding,
            root,
            install: install_keys(&config)?,
        })
    }

    pub fn read_install_manifest(&self, max_size: usize) -> io::Result<Vec<u8>> {
        read_install_data(
            &self.encoding,
            self.install,
            max_size,
            |key, encoded, decoded| self.storage.read(key, encoded, decoded),
        )
    }
    pub fn read_content_key(&self, content: Key, max_size: usize) -> io::Result<Vec<u8>> {
        read_content(
            &self.encoding,
            content,
            max_size,
            max_size,
            |key, encoded, decoded| self.storage.read(key, encoded, decoded),
        )
    }

    /// FileDataIDs with a root entry matching the requested locale mask.
    pub fn file_ids(&self, locale: u32) -> Vec<u32> {
        self.root.file_ids(locale)
    }

    /// Follow FileDataID to verified content bytes.
    pub fn read_file(
        &self,
        file_data_id: u32,
        locale: u32,
        max_encoded_size: usize,
        max_decoded_size: usize,
    ) -> io::Result<Vec<u8>> {
        let content = content_for_locale(&self.root, file_data_id, locale)?;
        read_content(
            &self.encoding,
            content,
            max_encoded_size,
            max_decoded_size,
            |key, encoded, decoded| self.storage.read(key, encoded, decoded),
        )
    }
}

pub(crate) fn load_tables(
    config: &HashMap<String, String>,
    max_entries: usize,
    max_metadata_size: usize,
    mut read_encoded: impl FnMut(Key, usize, usize) -> io::Result<Vec<u8>>,
) -> io::Result<(EncodingTable, RootTable)> {
    let mut keys = config
        .get("encoding")
        .ok_or_else(|| invalid("build config missing encoding field"))?
        .split_ascii_whitespace();
    let encoding_content = parse_key(
        keys.next()
            .ok_or_else(|| invalid("missing encoding content key"))?,
    )?;
    let encoding_key = parse_key(
        keys.next()
            .ok_or_else(|| invalid("missing encoding storage key"))?,
    )?;
    let encoding_data = read_encoded(encoding_key, max_metadata_size, max_metadata_size)?;
    verify_md5(&encoding_data, encoding_content)?;
    let encoding = parse_encoding(&encoding_data, max_entries)?;

    let root_content = parse_key(
        config
            .get("root")
            .ok_or_else(|| invalid("build config missing root field"))?,
    )?;
    let root_data = read_content(
        &encoding,
        root_content,
        max_metadata_size,
        max_metadata_size,
        read_encoded,
    )?;
    let root = parse_root(&root_data, max_entries)?;
    Ok((encoding, root))
}

pub(crate) fn content_for_locale(root: &RootTable, id: u32, locale: u32) -> io::Result<Key> {
    root.content_key(id, locale).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "FileDataID has no root entry for locale",
        )
    })
}

pub(crate) fn read_content(
    encoding: &EncodingTable,
    content: Key,
    max_encoded_size: usize,
    max_decoded_size: usize,
    mut read_encoded: impl FnMut(Key, usize, usize) -> io::Result<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    let entry = encoding.get(&content).ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "content key has no encoding entry")
    })?;
    let size = usize::try_from(entry.decoded_size)
        .map_err(|_| invalid("content exceeds addressable size"))?;
    if size > max_decoded_size {
        return Err(invalid("content decoded size exceeds caller limit"));
    }
    let mut last_error = None;
    for &key in &entry.encoding_keys {
        match read_encoded(key, max_encoded_size, size).and_then(|bytes| {
            if bytes.len() != size {
                return Err(invalid("decoded content size differs from encoding table"));
            }
            verify_md5(&bytes, content)?;
            Ok(bytes)
        }) {
            Ok(bytes) => return Ok(bytes),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| invalid("no encoding alternatives available")))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::local::format_key;
    use std::fs;

    fn encode(bytes: &[u8]) -> (Key, Vec<u8>) {
        let container = [b"BLTE\0\0\0\0N".as_slice(), bytes].concat();
        (md5::compute(&container).0, container)
    }

    pub(crate) struct SyntheticFixture {
        pub(crate) build_key: Key,
        pub(crate) config: String,
        pub(crate) objects: [(Key, Vec<u8>); 3],
        pub(crate) payload: &'static [u8],
    }

    pub(crate) fn synthetic_fixture() -> SyntheticFixture {
        let payload = b"synthetic asset bytes";
        let payload_content = md5::compute(payload).0;
        let (payload_key, payload_encoded) = encode(payload);
        let mut root = 1u32.to_le_bytes().to_vec();
        root.extend(0u32.to_le_bytes()); // content flags
        root.extend(2u32.to_le_bytes()); // enUS
        root.extend(42i32.to_le_bytes()); // FileDataID delta
        root.extend(payload_content);
        root.extend([0; 8]); // name hash
        let root_content = md5::compute(&root).0;
        let (root_key, root_encoded) = encode(&root);

        let mut encoding = vec![b'E', b'N', 1, 16, 16, 0, 1, 0, 1];
        encoding.extend(1u32.to_be_bytes());
        encoding.extend(0u32.to_be_bytes());
        encoding.push(0);
        encoding.extend(0u32.to_be_bytes());
        encoding.extend([0; 32]);
        let page_start = encoding.len();
        for (content, size, key) in [
            (payload_content, payload.len(), payload_key),
            (root_content, root.len(), root_key),
        ] {
            encoding.push(1);
            encoding.extend((size as u64).to_be_bytes()[3..].iter());
            encoding.extend(content);
            encoding.extend(key);
        }
        encoding.resize(page_start + 1024, 0);
        let encoding_content = md5::compute(&encoding).0;
        let (encoding_key, encoding_encoded) = encode(&encoding);
        let config = format!(
            "# Build Configuration\nencoding = {} {}\nroot = {}\ninstall = {} {}\n",
            format_key(&encoding_content),
            format_key(&encoding_key),
            format_key(&root_content),
            format_key(&payload_content),
            format_key(&payload_key)
        );
        let build_key = md5::compute(config.as_bytes()).0;
        SyntheticFixture {
            build_key,
            config,
            objects: [
                (payload_key, payload_encoded),
                (root_key, root_encoded),
                (encoding_key, encoding_encoded),
            ],
            payload,
        }
    }

    #[test]
    fn synthetic_build_resolves_file_data_id_to_verified_content() -> io::Result<()> {
        let root_dir =
            std::env::temp_dir().join(format!("wow-export-build-{}", std::process::id()));
        fs::create_dir(&root_dir)?;
        let result = (|| -> io::Result<()> {
            let archive_dir = root_dir.join("Data/data");
            fs::create_dir_all(&archive_dir)?;
            let SyntheticFixture {
                build_key,
                config,
                objects,
                payload,
            } = synthetic_fixture();
            let build_hex = format_key(&build_key);
            let config_dir = root_dir
                .join("Data/config")
                .join(&build_hex[..2])
                .join(&build_hex[2..4]);
            fs::create_dir_all(&config_dir)?;
            fs::write(config_dir.join(&build_hex), config)?;

            let mut index = vec![0; 24];
            index[16..20].copy_from_slice(&(3 * 18u32).to_le_bytes());
            let mut archive = Vec::new();
            for (key, container) in objects {
                index.extend(&key[..9]);
                index.push(0); // data.000
                index.extend((archive.len() as u32).to_be_bytes());
                index.extend((30 + container.len() as u32).to_le_bytes());
                archive.extend([0; 30]);
                archive.extend(container);
            }
            fs::write(archive_dir.join("0000000001.idx"), index)?;
            fs::write(archive_dir.join("data.000"), archive)?;

            let build = LocalBuild::open(&root_dir, build_key, 10, 4096)?;
            assert_eq!(build.file_ids(2), vec![42]);
            assert_eq!(build.read_file(42, 2, 1024, 1024)?, payload);
            assert_eq!(build.read_install_manifest(1024)?, payload);
            assert_eq!(
                build.read_content_key(md5::compute(payload).0, 1024)?,
                payload
            );
            assert!(build.read_file(42, 0x40, 1024, 1024).is_err());
            assert!(build.read_file(42, 2, 1024, 1).is_err());
            Ok(())
        })();
        fs::remove_dir_all(root_dir)?;
        result
    }
}
