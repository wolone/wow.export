//! Shared application access to the two implemented CASC sources.

use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_storage::{
    build::LocalBuild,
    mpq::MpqInstall,
    remote::{CdnCache, RemoteBuild, RemoteSelection},
    tact::TactKeys,
};

pub const REGIONS: [&str; 5] = ["us", "eu", "cn", "kr", "tw"];
pub const PRODUCTS: [(&str, &str); 12] = [
    ("wow", "Retail"),
    ("wowt", "PTR"),
    ("wowxptr", "PTR 2"),
    ("wow_beta", "Beta"),
    ("wow_classic", "Classic"),
    ("wow_classic_beta", "Classic Beta"),
    ("wow_classic_ptr", "Classic PTR"),
    ("wow_classic_era", "Classic Era"),
    ("wow_classic_era_ptr", "Era PTR"),
    ("wow_classic_titan", "Titan"),
    ("wow_anniversary", "Anniversary"),
    ("wowf", "Forever"),
];

#[derive(Clone)]
pub enum ActiveBuild {
    Local(Arc<LocalBuild>),
    Mpq(Arc<Mutex<MpqInstall>>),
    Remote(Arc<Mutex<RemoteBuild>>),
}

impl ActiveBuild {
    pub fn remote(
        product: &str,
        region: &str,
        cancel: &AtomicBool,
        keys: Option<Arc<TactKeys>>,
    ) -> io::Result<(Self, String)> {
        let selection = RemoteSelection::discover(product, region)?;
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "CDN task cancelled",
            ));
        }
        let summary = format!(
            "{} / {} / {}",
            selection.product, selection.region, selection.version
        );
        let cache = std::env::var_os("LOCALAPPDATA").and_then(|path| {
            let dir = std::path::PathBuf::from(path)
                .join("wow.export-rust")
                .join("casc");
            CdnCache::open(&dir, 2 * 1024 * 1024 * 1024).ok()
        });
        let build = RemoteBuild::open_with_keys(
            selection,
            cache,
            4_000_000,
            256 * 1024 * 1024,
            cancel,
            keys,
        )?;
        Ok((Self::Remote(Arc::new(Mutex::new(build))), summary))
    }

    pub fn install_manifest(&self, cancel: &AtomicBool) -> io::Result<Vec<u8>> {
        let limit = 128 * 1024 * 1024;
        match self {
            Self::Local(build) => build.read_install_manifest(limit),
            Self::Remote(build) => build
                .lock()
                .map_err(|_| io::Error::other("CDN session lock failed"))?
                .read_install_manifest(limit, cancel),
            Self::Mpq(_) => Err(io::Error::other("Install manifests require CASC")),
        }
    }

    pub fn install_file(
        &self,
        key: [u8; 16],
        size: u32,
        cancel: &AtomicBool,
    ) -> io::Result<Vec<u8>> {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Install read cancelled",
            ));
        }
        let limit = 128 * 1024 * 1024;
        if size as usize > limit {
            return Err(io::Error::other("Install file exceeds resource size limit"));
        }
        let bytes = match self {
            Self::Local(build) => build.read_content_key(key, limit),
            Self::Remote(build) => build
                .lock()
                .map_err(|_| io::Error::other("CDN session lock failed"))?
                .read_content_key(key, limit, cancel),
            Self::Mpq(_) => Err(io::Error::other("Install manifests require CASC")),
        }?;
        if bytes.len() != size as usize {
            return Err(io::Error::other("Install file size mismatch"));
        }
        Ok(bytes)
    }

    pub fn file_ids(&self, locale: u32) -> io::Result<Vec<u32>> {
        match self {
            Self::Local(build) => Ok(build.file_ids(locale)),
            Self::Mpq(build) => Ok(build
                .lock()
                .map_err(|_| io::Error::other("MPQ session lock failed"))?
                .names()
                .map(|(id, _)| id)
                .collect()),
            Self::Remote(build) => Ok(build
                .lock()
                .map_err(|_| io::Error::other("CDN session lock failed"))?
                .file_ids(locale)),
        }
    }

    pub fn resolve_name(
        &self,
        name: &str,
        listfile: Option<&wow_export_storage::listfile::Listfile>,
    ) -> Option<u32> {
        match self {
            Self::Mpq(build) => build.lock().ok()?.id_for_name(name),
            _ => listfile?.id_for_name(name),
        }
    }

    pub fn read_file(&self, id: u32, locale: u32, cancel: &AtomicBool) -> io::Result<Vec<u8>> {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "resource task cancelled",
            ));
        }
        let limit = 128 * 1024 * 1024;
        match self {
            Self::Local(build) => build.read_file(id, locale, limit, limit),
            Self::Mpq(build) => build
                .lock()
                .map_err(|_| io::Error::other("MPQ session lock failed"))?
                .read(id, limit),
            Self::Remote(build) => build
                .lock()
                .map_err(|_| io::Error::other("CDN session lock failed"))?
                .read_file(id, locale, limit, limit, cancel),
        }
    }
}
