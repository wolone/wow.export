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
    mesh_export::{Gltf, write_mtl, write_obj, write_obj_named, write_stl},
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
    pub wmo_groups: bool,
    pub wmo_doodads: bool,
}
impl RawModelOptions {
    pub fn enabled(self) -> bool {
        self.skins || self.skeleton || self.bones || self.animations
    }
    pub fn wmo_enabled(self, textures: bool) -> bool {
        self.wmo_groups || self.wmo_doodads || textures
    }
    fn includes(self, extension: &str, textures: bool, wmo_root: bool) -> bool {
        match extension {
            "skin" => self.skins,
            "blp" => (self.skins || wmo_root) && textures,
            "wmo" => self.wmo_groups,
            "m2" => self.wmo_doodads,
            "skel" => self.skeleton,
            "bone" => self.bones,
            "anim" => self.animations,
            _ => false,
        }
    }
}

/// Save original bytes and selected modern M2/SKEL/WMO dependencies using safe ID filenames.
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
    mut resolve_name: impl FnMut(&str) -> Option<u32>,
    root_name: Option<&str>,
    mut name_of: impl FnMut(u32) -> Option<String>,
) -> io::Result<(usize, usize)> {
    use serde_json::json;
    use std::collections::VecDeque;
    use wow_export_core::model::{
        RawReference, Wmo,
        doodads::{Doodads, Reference},
    };
    let wmo = bytes.starts_with(b"REVM");
    let legacy = bytes.starts_with(b"MD20") || (wmo && Wmo::parse(bytes).is_err());
    let mut refs = if legacy {
        wow_export_core::model::legacy_raw_references(
            bytes,
            root_name
                .ok_or_else(|| io::Error::other("Legacy model archive filename unavailable"))?,
            options.animations,
        )?
    } else if wmo {
        Wmo::raw_references(bytes)?
    } else {
        wow_export_core::model::raw_references(bytes, false)?
    };
    let mut unresolved = BTreeSet::new();
    if wmo
        && options.wmo_doodads
        && let Some(doodads) = Doodads::parse(bytes)?
    {
        let mut instances = BTreeSet::new();
        for set in &doodads.sets {
            instances.extend(set.instances.clone());
        }
        let mut children = BTreeMap::new();
        for index in instances {
            match &doodads.placements[index].model {
                Some(Reference::File(id)) => {
                    children.entry(*id).or_insert(None);
                }
                Some(Reference::Name(name)) => {
                    if let Some(id) = resolve_name(name) {
                        children.insert(id, Some(name.clone()));
                    } else {
                        unresolved.insert(name.clone());
                    }
                }
                None => {
                    unresolved.insert(format!("placement_{index}"));
                }
            }
        }
        refs.extend(children.into_iter().map(|(id, source_path)| RawReference {
            id,
            group: "doodads",
            extension: "m2",
            animation: None,
            source_path,
        }));
    }
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    let manifest = path.with_extension("manifest.json");
    if manifest == path || (!overwrite && manifest.exists()) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "raw model manifest already exists or conflicts with root",
        ));
    }
    let mut pending: VecDeque<_> = refs
        .into_iter()
        .filter(|r| options.includes(r.extension, textures, wmo || legacy))
        .map(|reference| (id, reference))
        .collect();
    if pending.len() > 8192 {
        return Err(io::Error::other("raw model dependency budget exceeded"));
    }
    write_atomic(path, overwrite, cancel, |file| file.write_all(bytes))?;
    let mut saved = BTreeMap::new();
    let mut records = Vec::new();
    let mut skeletons = 0;
    let mut processed = 0;
    let mut unresolved_paths = BTreeSet::new();
    while let Some((parent, mut reference)) = pending.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "raw model export cancelled",
            ));
        }
        if !options.includes(
            reference.extension,
            textures,
            ((wmo || legacy) && parent == id) || reference.source_path.is_some(),
        ) {
            continue;
        }
        processed += 1;
        if processed > 8192 {
            return Err(io::Error::other("raw model dependency budget exceeded"));
        }
        if reference.id == 0
            && let Some(name) = &reference.source_path
        {
            if let Some(id) = resolve_name(name).filter(|&id| id != 0) {
                reference.id = id;
            } else {
                unresolved_paths.insert(name.clone());
                let mut record = json!({"fileDataID":null,"parentFileDataID":parent,"kind":reference.group,"path":name,"file":null});
                if let Some((animation, variation)) = reference.animation {
                    record["animID"] = json!(animation);
                    record["subAnimID"] = json!(variation);
                }
                records.push(record);
                continue;
            }
        }
        let key = (reference.id, reference.extension);
        let file = if let Some(file) = saved.get(&key) {
            Option::<String>::clone(file)
        } else {
            let file = match read(reference.id) {
                Ok(data)
                    if reference.extension == "m2"
                        && !matches!(
                            data.get(..4),
                            Some(b"MD21" | b"MD20" | b"M3DT" | b"MES3" | b"MDLX")
                        ) =>
                {
                    None
                }
                Ok(data) => {
                    let extension = if reference.extension == "m2"
                        && matches!(data.get(..4), Some(b"M3DT" | b"MES3"))
                    {
                        "m3"
                    } else if reference.extension == "m2" && data.starts_with(b"MDLX") {
                        "mdx"
                    } else {
                        reference.extension
                    };
                    let filename = format!("file_{}.{}", reference.id, extension);
                    if path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.eq_ignore_ascii_case(&filename))
                    {
                        return Err(io::Error::other(
                            "raw dependency conflicts with root filename",
                        ));
                    }
                    sidecar(&directory.join(&filename), &data, overwrite, cancel)?;
                    let children = if reference.extension == "m2"
                        && data.starts_with(b"MD21")
                        && options.enabled()
                    {
                        wow_export_core::model::raw_references(&data, false)?
                    } else if reference.extension == "m2"
                        && data.starts_with(b"MD20")
                        && (textures || options.enabled())
                    {
                        if let Some(name) = reference
                            .source_path
                            .clone()
                            .or_else(|| name_of(reference.id))
                        {
                            wow_export_core::model::legacy_raw_references(
                                &data,
                                &name,
                                options.animations,
                            )?
                        } else {
                            unresolved_paths.insert(format!("model_{}_source_name", reference.id));
                            Vec::new()
                        }
                    } else if reference.extension == "skel" {
                        skeletons += 1;
                        if !wmo && skeletons > 16 {
                            return Err(io::Error::other(
                                "raw skeleton dependency budget exceeded",
                            ));
                        }
                        wow_export_core::model::raw_references(&data, true)?
                    } else {
                        Vec::new()
                    };
                    for child in children.into_iter().filter(|child| {
                        options.includes(child.extension, textures, child.source_path.is_some())
                    }) {
                        if pending.len() + processed >= 8192 {
                            return Err(io::Error::other("raw model dependency budget exceeded"));
                        }
                        pending.push_back((reference.id, child));
                    }
                    Some(filename)
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
                Err(_) => None,
            };
            saved.insert(key, file.clone());
            file
        };
        let mut record = json!({"fileDataID":reference.id,"parentFileDataID":parent,"kind":reference.group,"file":file});
        if let Some(name) = reference.source_path {
            record["path"] = json!(name);
        }
        if let Some((animation, variation)) = reference.animation {
            record["animID"] = json!(animation);
            record["subAnimID"] = json!(variation);
        }
        records.push(record);
    }
    let missing_files = saved.values().filter(|file| file.is_none()).count();
    let missing = missing_files + unresolved.len() + unresolved_paths.len();
    let mut document = json!({"fileDataID":id,"missing":missing});
    if legacy {
        document["filePath"] = json!(root_name);
        document["idKind"] = json!("sourceCatalog");
    }
    if !unresolved_paths.is_empty() {
        document["unresolvedPaths"] = json!(unresolved_paths);
    }
    let root_skeleton = records
        .iter()
        .find(|r| r["kind"] == "skeleton" && r["parentFileDataID"] == id)
        .and_then(|r| r["fileDataID"].as_u64());
    let parent_skeleton = records
        .iter()
        .find(|r| r["kind"] == "parentSkeleton" && r["parentFileDataID"].as_u64() == root_skeleton)
        .and_then(|r| r["fileDataID"].as_u64());
    let mut legacy_group_index = 0;
    for record in &records {
        let kind = record["kind"].as_str().unwrap_or_default();
        let parent = record["parentFileDataID"].as_u64();
        let group_index = if legacy && kind == "groups" && parent == Some(u64::from(id)) {
            let index = legacy_group_index;
            legacy_group_index += 1;
            Some(index)
        } else {
            None
        };
        if record["file"].is_null() {
            continue;
        }
        let mut entry = json!({"fileDataID":record["fileDataID"],"file":record["file"]});
        if let Some(name) = record["path"].as_str() {
            entry["path"] = json!(name);
        }
        if let Some(index) = group_index {
            entry["index"] = json!(index);
        }
        if legacy && !wmo && kind == "textures" {
            entry["type"] = json!("embedded");
        }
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
    if !unresolved.is_empty() {
        document["unresolvedDoodads"] = json!(unresolved);
    }
    document["dependencies"] = json!(records);
    write_atomic(&manifest, overwrite, cancel, |file| {
        serde_json::to_writer_pretty(file, &document).map_err(io::Error::other)
    })?;
    Ok((saved.len() - missing_files, missing))
}

pub struct ModelReport {
    pub path: PathBuf,
    pub missing_textures: usize,
    pub missing_animation_tracks: usize,
    pub split_groups: usize,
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
    read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<ModelReport> {
    export_model_impl(
        directory, id, mesh, format, options, false, overwrite, cancel, read,
    )
}

/// Export each visible WMO group as a compact OBJ with one shared material library.
#[allow(clippy::too_many_arguments)]
pub fn export_wmo_groups(
    directory: &Path,
    id: u32,
    mesh: &Mesh,
    options: ModelExportOptions,
    overwrite: bool,
    cancel: &AtomicBool,
    read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<ModelReport> {
    export_model_impl(
        directory,
        id,
        mesh,
        ModelFormat::Obj,
        options,
        true,
        overwrite,
        cancel,
        read,
    )
}
fn wmo_groups(mesh: &Mesh) -> io::Result<BTreeMap<usize, Vec<usize>>> {
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for (index, primitive) in mesh.primitives.iter().enumerate() {
        let group = primitive
            .name
            .strip_prefix("group_")
            .and_then(|s| s.split_once("_batch_"))
            .and_then(|(i, _)| i.parse::<usize>().ok())
            .ok_or_else(|| io::Error::other("Invalid WMO group name"))?;
        groups.entry(group).or_default().push(index);
    }
    if groups.is_empty() {
        return Err(io::Error::other("No visible WMO groups"));
    }
    Ok(groups)
}
fn compact_group(mesh: &Mesh, indices: &[usize]) -> io::Result<Mesh> {
    let mut compact = Mesh {
        vertices: Vec::new(),
        primitives: Vec::new(),
        rig: Default::default(),
    };
    let mut remap = BTreeMap::new();
    for &index in indices {
        let mut primitive = mesh.primitives[index].clone();
        for vertex in &mut primitive.indices {
            if let Some(&local) = remap.get(vertex) {
                *vertex = local;
            } else {
                let local = compact.vertices.len() as u32;
                compact.vertices.push(
                    mesh.vertices
                        .get(*vertex as usize)
                        .ok_or_else(|| io::Error::other("WMO group vertex outside mesh"))?
                        .clone(),
                );
                remap.insert(*vertex, local);
                *vertex = local;
            }
        }
        compact.primitives.push(primitive);
    }
    Ok(compact)
}
#[allow(clippy::too_many_arguments)]
fn export_model_impl(
    directory: &Path,
    id: u32,
    mesh: &Mesh,
    format: ModelFormat,
    options: ModelExportOptions,
    split: bool,
    overwrite: bool,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<ModelReport> {
    let stem = format!("file_{id}");
    let groups = if split {
        wmo_groups(mesh)?
    } else {
        BTreeMap::new()
    };
    let group_path = |group| directory.join(format!("{stem}_group_{group:03}.obj"));
    let path = groups.keys().next().map_or_else(
        || directory.join(format!("{stem}.{}", format.extension())),
        |&group| group_path(group),
    );
    if !overwrite && (path.exists() || groups.keys().any(|&group| group_path(group).exists())) {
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
            let mtl = if split {
                format!("{stem}_groups.mtl")
            } else {
                format!("{stem}.mtl")
            };
            let mut bytes = Vec::new();
            write_mtl(mesh, &textures, &mut bytes)?;
            sidecar(&directory.join(&mtl), &bytes, overwrite, cancel)?;
            if split {
                for (&group, indices) in &groups {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "WMO group export cancelled",
                        ));
                    }
                    let compact = compact_group(mesh, indices)?;
                    write_atomic(&group_path(group), overwrite, cancel, |file| {
                        write_obj_named(
                            &compact,
                            Some(&mtl),
                            |local| format!("material_{}", indices[local]),
                            file,
                        )
                    })?;
                }
            } else {
                write_atomic(&path, overwrite, cancel, |file| {
                    write_obj(mesh, Some(&mtl), file)
                })?;
            }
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
        split_groups: groups.len(),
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
    fn split_wmo_compacts_indices_and_shares_material_library() {
        use wow_export_core::model::{Primitive, Vertex};
        let vertices = (0..6)
            .map(|i| Vertex {
                position: [i as f32, 0., 0.],
                normal: [0., 0., 1.],
                uv: [0.; 2],
                uv2: [0.; 2],
                weights: [0; 4],
                joints: [0; 4],
            })
            .collect();
        let mesh = Mesh {
            vertices,
            primitives: vec![
                Primitive {
                    name: "group_2_batch_0".into(),
                    indices: vec![0, 1, 2],
                    materials: Vec::new(),
                },
                Primitive {
                    name: "group_2_batch_1".into(),
                    indices: vec![0, 2, 1],
                    materials: Vec::new(),
                },
                Primitive {
                    name: "group_4_batch_0".into(),
                    indices: vec![3, 4, 5],
                    materials: Vec::new(),
                },
            ],
            rig: Default::default(),
        };
        let dir = tempfile::tempdir().unwrap();
        let token = AtomicBool::new(false);
        let options = ModelExportOptions {
            textures: false,
            ..Default::default()
        };
        let report =
            export_wmo_groups(dir.path(), 42, &mesh, options, false, &token, |_| panic!()).unwrap();
        assert_eq!(report.split_groups, 2);
        assert_eq!(report.path, dir.path().join("file_42_group_002.obj"));
        let first = std::fs::read_to_string(&report.path).unwrap();
        let second = std::fs::read_to_string(dir.path().join("file_42_group_004.obj")).unwrap();
        for obj in [&first, &second] {
            assert_eq!(obj.lines().filter(|l| l.starts_with("v ")).count(), 3);
            assert!(obj.contains("mtllib file_42_groups.mtl"));
            assert!(obj.contains("f 1/1/1 2/2/2 3/3/3"));
        }
        assert!(first.contains("usemtl material_0") && first.contains("usemtl material_1"));
        assert!(second.contains("usemtl material_2") && second.contains("v 3 0 0"));
        let mtl = std::fs::read_to_string(dir.path().join("file_42_groups.mtl")).unwrap();
        assert_eq!(mtl.lines().filter(|l| l.starts_with("newmtl ")).count(), 3);
        assert!(!dir.path().join("file_42.obj").exists());
        assert_eq!(
            export_wmo_groups(dir.path(), 42, &mesh, options, false, &token, |_| panic!())
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
    }

    #[test]
    fn legacy_wmo_raw_keeps_archive_paths_and_missing_group_indices() {
        let mut root = Vec::new();
        chunk(&mut root, b"REVM", &words(&[17]));
        let mut header = vec![0; 64];
        header[4..8].copy_from_slice(&2u32.to_le_bytes());
        chunk(&mut root, b"DHOM", &header);
        chunk(&mut root, b"XTOM", b"art\\test.blp\0ART\\TEST.BLP\0");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.wmo");
        let token = AtomicBool::new(false);
        let result = export_raw_model(
            &path,
            1,
            &root,
            RawModelOptions {
                wmo_groups: true,
                ..Default::default()
            },
            true,
            false,
            &token,
            |id| Ok(vec![id as u8]),
            |name| match name {
                "world/asset_001.wmo" => Some(2),
                "art\\test.blp" => Some(3),
                _ => None,
            },
            Some("world/asset.wmo"),
            |_| None,
        )
        .unwrap();
        assert_eq!(result, (2, 1));
        assert_eq!(std::fs::read(&path).unwrap(), root);
        assert_eq!(std::fs::read(dir.path().join("file_2.wmo")).unwrap(), [2]);
        assert_eq!(std::fs::read(dir.path().join("file_3.blp")).unwrap(), [3]);
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path.with_extension("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(doc["filePath"], "world/asset.wmo");
        assert_eq!(doc["groups"][0]["index"], 1);
        assert_eq!(doc["groups"][0]["path"], "world/asset_001.wmo");
        assert_eq!(doc["textures"].as_array().unwrap().len(), 1);
        assert_eq!(doc["unresolvedPaths"][0], "world/asset_000.wmo");
        assert_eq!(doc["missing"], 1);
    }

    #[test]
    fn raw_wmo_keeps_lods_and_nested_child_dependencies() {
        let mut root = Vec::new();
        chunk(&mut root, b"REVM", &words(&[17]));
        let mut header = vec![0; 64];
        header[..8].copy_from_slice(&words(&[1, 1]));
        chunk(&mut root, b"DHOM", &header);
        let mut material = vec![0; 64];
        material[12..16].copy_from_slice(&4u32.to_le_bytes());
        chunk(&mut root, b"TMOM", &material);
        chunk(&mut root, b"DIFG", &words(&[2, 5, 0]));
        let mut set = vec![0; 32];
        set[24..28].copy_from_slice(&2u32.to_le_bytes());
        chunk(&mut root, b"SDOM", &set);
        let mut placement = vec![0; 40];
        placement[28..32].copy_from_slice(&1f32.to_le_bytes());
        placement[32..36].copy_from_slice(&1f32.to_le_bytes());
        chunk(&mut root, b"DDOM", &[placement.clone(), placement].concat());
        chunk(&mut root, b"IDOM", &words(&[6]));
        let mut child = Vec::new();
        let mut body = vec![0; 72];
        body[..4].copy_from_slice(b"MD20");
        body[68] = 1;
        chunk(&mut child, b"MD21", &body);
        chunk(&mut child, b"SFID", &words(&[3]));
        chunk(&mut child, b"TXID", &words(&[4]));
        let resources = BTreeMap::from([
            (2, b"group".to_vec()),
            (3, b"skin".to_vec()),
            (4, b"shared blp".to_vec()),
            (5, b"lod group".to_vec()),
            (6, child),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("root.wmo");
        let token = AtomicBool::new(false);
        let mut reads = BTreeMap::new();
        let count = export_raw_model(
            &path,
            1,
            &root,
            RawModelOptions {
                skins: true,
                wmo_groups: true,
                wmo_doodads: true,
                ..Default::default()
            },
            true,
            false,
            &token,
            |id| {
                *reads.entry(id).or_insert(0) += 1;
                resources
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| io::Error::other("unexpected"))
            },
            |_| None,
            None,
            |_| None,
        )
        .unwrap();
        assert_eq!(count, (5, 0));
        assert!(reads.values().all(|&n| n == 1));
        assert_eq!(std::fs::read(&path).unwrap(), root);
        for (id, ext) in [(2, "wmo"), (3, "skin"), (4, "blp"), (5, "wmo"), (6, "m2")] {
            assert_eq!(
                &std::fs::read(dir.path().join(format!("file_{id}.{ext}"))).unwrap(),
                &resources[&id]
            );
        }
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path.with_extension("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(doc["groups"][1]["fileDataID"], 5);
        assert_eq!(doc["textures"][0]["fileDataID"], 4);
        assert_eq!(doc["doodads"].as_array().unwrap().len(), 1);
        assert!(
            doc["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["parentFileDataID"] == 6 && r["fileDataID"] == 3)
        );
        assert_eq!(doc["missing"], 0);
        let path = dir.path().join("groups-only.wmo");
        let count = export_raw_model(
            &path,
            1,
            &root,
            RawModelOptions {
                wmo_groups: true,
                ..Default::default()
            },
            false,
            false,
            &token,
            |id| {
                resources
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| io::Error::other("unexpected"))
            },
            |_| None,
            None,
            |_| None,
        )
        .unwrap();
        assert_eq!(count, (2, 0));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(
                &std::fs::read(path.with_extension("manifest.json")).unwrap()
            )
            .unwrap()["dependencies"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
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
            ..Default::default()
        };
        let mut reads = BTreeMap::new();
        let result = export_raw_model(
            &path,
            1,
            &root,
            opts,
            true,
            false,
            &token,
            |id| {
                *reads.entry(id).or_insert(0) += 1;
                resources
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing"))
            },
            |_| None,
            None,
            |_| None,
        )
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
            export_raw_model(
                &path,
                1,
                &root,
                opts,
                true,
                false,
                &token,
                |_| panic!(),
                |_| None,
                None,
                |_| None
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::AlreadyExists
        );
        let other = dir.path().join("cancel.m2");
        token.store(true, Ordering::Relaxed);
        assert_eq!(
            export_raw_model(
                &other,
                1,
                &root,
                opts,
                true,
                false,
                &token,
                |_| panic!(),
                |_| None,
                None,
                |_| None
            )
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
                    .ok_or_else(|| io::Error::other("unexpected")),
                |_| None,
                None,
                |_| None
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
