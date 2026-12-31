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
