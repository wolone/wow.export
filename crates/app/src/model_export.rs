//! Export selected static meshes and their available diffuse textures.
use crate::assets::write_atomic;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use wow_export_core::{
    blp::{Blp, write_png},
    mesh_export::{Gltf, write_mtl, write_obj, write_stl},
    model::Mesh,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelFormat {
    Obj,
    Gltf,
    Glb,
    Stl,
}

impl ModelFormat {
    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Obj => "obj",
            Self::Gltf => "gltf",
            Self::Glb => "glb",
            Self::Stl => "stl",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelExportOptions {
    pub textures: bool,
    pub alpha: bool,
    pub animations: bool,
    pub apply_pose: bool,
}
impl Default for ModelExportOptions {
    fn default() -> Self {
        Self {
            textures: true,
            alpha: true,
            animations: true,
            apply_pose: true,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawModelOptions {
    pub skins: bool,
    pub skeleton: bool,
    pub bones: bool,
    pub animations: bool,
}
impl RawModelOptions {
    pub fn enabled(self) -> bool {
        self.skins || self.skeleton || self.bones || self.animations
    }
    fn includes(self, extension: &str, textures: bool) -> bool {
        match extension {
            "skin" => self.skins,
            "blp" => self.skins && textures,
            "skel" => self.skeleton,
            "bone" => self.bones,
            "anim" => self.animations,
            _ => false,
        }
    }
}

/// Save original bytes and selected modern M2/SKEL dependencies using safe ID filenames.
/// The manifest preserves source relationships, including repeated animation references.
#[allow(clippy::too_many_arguments)]
pub fn export_raw_model(
    path: &Path,
    id: u32,
    bytes: &[u8],
    options: RawModelOptions,
    textures: bool,
    overwrite: bool,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<(usize, usize)> {
    use serde_json::json;
    use std::collections::VecDeque;
    let refs = wow_export_core::model::raw_references(bytes, false)?;
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    let manifest = path.with_extension("manifest.json");
    if manifest == path || (!overwrite && manifest.exists()) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "raw model manifest already exists or conflicts with root",
        ));
    }
    write_atomic(path, overwrite, cancel, |file| file.write_all(bytes))?;
    let mut pending: VecDeque<_> = refs.into_iter().map(|reference| (id, reference)).collect();
    let mut saved = BTreeMap::new();
    let mut records = Vec::new();
    let mut skeletons = 0;
    let mut processed = 0;
    while let Some((parent, reference)) = pending.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "raw model export cancelled",
            ));
        }
        if !options.includes(reference.extension, textures) {
            continue;
        }
        processed += 1;
        if processed > 8192 {
            return Err(io::Error::other("raw model dependency budget exceeded"));
        }
        let key = (reference.id, reference.extension);
        let filename = format!("file_{}.{}", reference.id, reference.extension);
        let destination = directory.join(&filename);
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(&filename))
        {
            return Err(io::Error::other(
                "raw dependency conflicts with root filename",
            ));
        }
        let available = if let Some(&available) = saved.get(&key) {
            available
        } else {
            let available = match read(reference.id) {
                Ok(data) => {
                    sidecar(&destination, &data, overwrite, cancel)?;
                    if reference.extension == "skel" {
                        skeletons += 1;
                        if skeletons > 16 {
                            return Err(io::Error::other(
                                "raw skeleton dependency budget exceeded",
                            ));
                        }
                        let children = wow_export_core::model::raw_references(&data, true)?;
                        pending.extend(children.into_iter().map(|child| (reference.id, child)));
                    }
                    true
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
                Err(_) => false,
            };
            saved.insert(key, available);
            available
        };
        let mut record = json!({"fileDataID":reference.id,"parentFileDataID":parent,"kind":reference.group,"file":available.then_some(&filename)});
        if let Some((animation, variation)) = reference.animation {
            record["animID"] = json!(animation);
            record["subAnimID"] = json!(variation);
        }
        records.push(record);
    }
    let missing = saved.values().filter(|&&available| !available).count();
    let mut document = json!({"fileDataID":id,"missing":missing});
    let root_skeleton = records
        .iter()
        .find(|r| r["kind"] == "skeleton" && r["parentFileDataID"] == id)
        .and_then(|r| r["fileDataID"].as_u64());
    let parent_skeleton = records
        .iter()
        .find(|r| r["kind"] == "parentSkeleton" && r["parentFileDataID"].as_u64() == root_skeleton)
        .and_then(|r| r["fileDataID"].as_u64());
    for record in &records {
        let kind = record["kind"].as_str().unwrap_or_default();
        let parent = record["parentFileDataID"].as_u64();
        if record["file"].is_null() {
            continue;
        }
        let mut entry = json!({"fileDataID":record["fileDataID"],"file":record["file"]});
        if kind == "anims" {
            entry["animID"] = record["animID"].clone();
            entry["subAnimID"] = record["subAnimID"].clone();
        }
        let field = match (kind, parent) {
            ("skeleton", Some(p)) if p == u64::from(id) => {
                document["skeleton"] = entry;
                continue;
            }
            ("parentSkeleton", p) if p == root_skeleton => {
                document["parentSkeleton"] = entry;
                continue;
            }
            ("bones", p) if p == root_skeleton => "skelBones",
            ("anims", p) if p == root_skeleton => "skelAnims",
            ("bones", p) if p == parent_skeleton => "parentSkelBones",
            ("anims", p) if p == parent_skeleton => "parentSkelAnims",
            (kind, Some(p)) if p == u64::from(id) => kind,
            _ => continue,
        };
        if document[field].is_null() {
            document[field] = json!([]);
        }
        if let Some(entries) = document[field].as_array_mut() {
            entries.push(entry);
        }
    }
    document["dependencies"] = json!(records);
    write_atomic(&manifest, overwrite, cancel, |file| {
        serde_json::to_writer_pretty(file, &document).map_err(io::Error::other)
    })?;
    Ok((saved.len() - missing, missing))
}

pub struct ModelReport {
    pub path: PathBuf,
    pub missing_textures: usize,
    pub missing_animation_tracks: usize,
}

fn sidecar(path: &Path, bytes: &[u8], overwrite: bool, cancel: &AtomicBool) -> io::Result<()> {
    if !overwrite
        && path
            .metadata()
            .is_ok_and(|metadata| metadata.len() == bytes.len() as u64)
        && std::fs::read(path).is_ok_and(|existing| existing == bytes)
    {
        return Ok(());
    }
    write_atomic(path, overwrite, cancel, |file| file.write_all(bytes))
}

/// Optional physics OBJ, kept separate from visual mesh/material export.
pub fn export_collision(
    directory: &Path,
    id: u32,
    mesh: &Mesh,
    overwrite: bool,
    cancel: &AtomicBool,
) -> io::Result<PathBuf> {
    let path = directory.join(format!("file_{id}.phys.obj"));
    write_atomic(&path, overwrite, cancel, |file| {
        write_obj(mesh, None, std::io::BufWriter::new(file))
    })?;
    Ok(path)
}
pub fn export_optional_collision(
    directory: &Path,
    id: u32,
    data: &[u8],
    overwrite: bool,
    cancel: &AtomicBool,
) -> io::Result<()> {
    if let Some(mesh) = wow_export_core::model::m2_collision_mesh(data)? {
        export_collision(directory, id, &mesh, overwrite, cancel)?;
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub fn export_model(
    directory: &Path,
    id: u32,
    mesh: &Mesh,
    format: ModelFormat,
    options: ModelExportOptions,
    overwrite: bool,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<ModelReport> {
    let stem = format!("file_{id}");
    let path = directory.join(format!("{stem}.{}", format.extension()));
    if !overwrite && path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "model file already exists",
        ));
    }
    let mut textures = BTreeMap::new();
    let mut missing_textures = 0;
    if options.textures && format != ModelFormat::Stl {
        let ids: BTreeSet<_> = mesh
            .primitives
            .iter()
            .flat_map(|primitive| &primitive.materials)
            .flat_map(|layer| &layer.texture_ids)
            .copied()
            .filter(|&id| id != 0)
            .collect();
        let mut total = 0usize;
        for (index, id) in ids.into_iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "model export cancelled",
                ));
            }
            if index >= 512 || total >= 128 * 1024 * 1024 {
                missing_textures += 1;
                continue;
            }
            let result = read(id).and_then(|bytes| {
                let image = Blp::parse(&bytes)?.decode(0, if options.alpha { 15 } else { 7 })?;
                let mut png = Vec::new();
                write_png(&image, &mut png).map_err(io::Error::other)?;
                Ok(png)
            });
            match result {
                Ok(png) if total + png.len() <= 128 * 1024 * 1024 => {
                    total += png.len();
                    textures.insert(id, png);
                }
                _ => missing_textures += 1,
            }
        }
    }
    if matches!(format, ModelFormat::Obj | ModelFormat::Gltf) {
        for (&id, png) in &textures {
            sidecar(
                &directory.join(format!("texture_{id}.png")),
                png,
                overwrite,
                cancel,
            )?;
        }
    }
    let mut missing_animation_tracks = 0;
    let rig = if matches!(format, ModelFormat::Gltf | ModelFormat::Glb) {
        let mut rig = mesh.rig.clone();
        if options.animations {
            missing_animation_tracks = rig.unsupported_tracks + rig.resolve_external(&mut read);
        } else {
            // Keep the bind skeleton and weights; intentionally omit animation clips.
            rig.clips.clear();
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "model export cancelled",
            ));
        }
        Some(rig)
    } else {
        None
    };
    match format {
        ModelFormat::Obj => {
            let mtl = format!("{stem}.mtl");
            let mut bytes = Vec::new();
            write_mtl(mesh, &textures, &mut bytes)?;
            sidecar(&directory.join(&mtl), &bytes, overwrite, cancel)?;
            write_atomic(&path, overwrite, cancel, |file| {
                write_obj(mesh, Some(&mtl), file)
            })?;
        }
        ModelFormat::Gltf => {
            let bin = format!("{stem}.bin");
            let gltf = Gltf::build_with_rig(mesh, rig.as_ref().unwrap(), &textures, Some(&bin))?;
            sidecar(&directory.join(bin), &gltf.binary, overwrite, cancel)?;
            write_atomic(&path, overwrite, cancel, |file| file.write_all(&gltf.json))?;
        }
        ModelFormat::Glb => {
            let gltf = Gltf::build_with_rig(mesh, rig.as_ref().unwrap(), &textures, None)?;
            write_atomic(&path, overwrite, cancel, |file| gltf.write_glb(file))?;
        }
        ModelFormat::Stl => write_atomic(&path, overwrite, cancel, |file| write_stl(mesh, file))?,
    }
    Ok(ModelReport {
        path,
        missing_textures,
        missing_animation_tracks,
    })
}

#[cfg(test)]
mod raw_tests {
    use super::*;

    fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
        out.extend(tag);
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
    }
    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn raw_model_preserves_bytes_and_dependency_relationships() {
        let mut body = vec![0; 72];
        body[..4].copy_from_slice(b"MD20");
        body[68] = 1;
        let mut root = Vec::new();
        chunk(&mut root, b"MD21", &body);
        chunk(&mut root, b"SFID", &words(&[2, 3]));
        chunk(&mut root, b"TXID", &words(&[4, 0]));
        chunk(&mut root, b"SKID", &words(&[5]));
        chunk(&mut root, b"BFID", &words(&[6, 7]));
        chunk(&mut root, b"AFID", &words(&[0x00020001, 8, 0x00030001, 8]));
        let mut skeleton = Vec::new();
        chunk(&mut skeleton, b"SKB1", &[]);
        chunk(&mut skeleton, b"SKS1", &[]);
        let mut parent = skeleton.clone();
        chunk(&mut parent, b"SKPD", &words(&[0, 0, 5])); // bounded cycle
        chunk(&mut skeleton, b"SKPD", &words(&[0, 0, 9]));
        chunk(&mut skeleton, b"AFID", &words(&[0x00040001, 8]));
        let resources = BTreeMap::from([
            (2, b"skin".to_vec()),
            (3, b"lod".to_vec()),
            (4, b"blp".to_vec()),
            (5, skeleton),
            (6, b"bone".to_vec()),
            (8, b"anim".to_vec()),
            (9, parent),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original.m2");
        let token = AtomicBool::new(false);
        let opts = RawModelOptions {
            skins: true,
            skeleton: true,
            bones: true,
            animations: true,
        };
        let mut reads = BTreeMap::new();
        let result = export_raw_model(&path, 1, &root, opts, true, false, &token, |id| {
            *reads.entry(id).or_insert(0) += 1;
            resources
                .get(&id)
                .cloned()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing"))
        })
        .unwrap();
        assert_eq!(result, (7, 1));
        assert_eq!(std::fs::read(&path).unwrap(), root);
        assert!(reads.values().all(|&n| n == 1));
        for (id, ext) in [
            (2, "skin"),
            (3, "skin"),
            (4, "blp"),
            (5, "skel"),
            (6, "bone"),
            (8, "anim"),
            (9, "skel"),
        ] {
            assert_eq!(
                &std::fs::read(dir.path().join(format!("file_{id}.{ext}"))).unwrap(),
                &resources[&id]
            );
        }
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path.with_extension("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(doc["missing"], 1);
        assert_eq!(doc["skins"][0]["fileDataID"], 2);
        assert_eq!(doc["lodSkins"][0]["fileDataID"], 3);
        assert_eq!(doc["skeleton"]["fileDataID"], 5);
        assert_eq!(doc["parentSkeleton"]["fileDataID"], 9);
        assert_eq!(doc["anims"][1]["subAnimID"], 3);
        assert_eq!(doc["skelAnims"][0]["subAnimID"], 4);
        assert!(
            doc["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["fileDataID"] == 7 && r["file"].is_null())
        );
        assert_eq!(
            export_raw_model(&path, 1, &root, opts, true, false, &token, |_| panic!())
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        let other = dir.path().join("cancel.m2");
        token.store(true, Ordering::Relaxed);
        assert_eq!(
            export_raw_model(&other, 1, &root, opts, true, false, &token, |_| panic!())
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
        assert!(!other.exists());
        let other = dir.path().join("skins-only.m2");
        token.store(false, Ordering::Relaxed);
        assert_eq!(
            export_raw_model(
                &other,
                1,
                &root,
                RawModelOptions {
                    skins: true,
                    ..Default::default()
                },
                false,
                false,
                &token,
                |id| resources
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| io::Error::other("unexpected"))
            )
            .unwrap(),
            (2, 0)
        );
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(other.with_extension("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(doc["dependencies"].as_array().unwrap().len(), 2);
        assert!(doc["textures"].is_null());
        assert!(doc["skeleton"].is_null());
    }
}
