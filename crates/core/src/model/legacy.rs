//! Name-based legacy M2 and WMO geometry, sharing the modern mesh pipeline.
use super::{
    M2, MAX_INDICES, MAX_VERTICES, MaterialLayer, Mesh, RawReference, Rig, Wmo, array,
    check_wmo_version, chunks, invalid, read_vertices, required, u16_at, u16s, u32_at,
};
use std::io;

fn stem(name: &str) -> io::Result<&str> {
    name.rsplit_once('.')
        .map(|(stem, _)| stem)
        .ok_or_else(|| invalid("legacy model filename has no extension"))
}
fn name_at(bytes: &[u8], offset: usize) -> io::Result<&str> {
    let tail = bytes
        .get(offset..)
        .ok_or_else(|| invalid("legacy texture name outside file"))?;
    let end = tail
        .iter()
        .take(4097)
        .position(|&b| b == 0)
        .ok_or_else(|| invalid("unterminated legacy texture name"))?;
    std::str::from_utf8(&tail[..end]).map_err(io::Error::other)
}

fn m2_texture_names(data: &[u8], textures: usize) -> io::Result<Vec<Option<&str>>> {
    array(data, textures, 16, MAX_VERTICES)?
        .as_chunks::<16>()
        .0
        .iter()
        .map(|tex| {
            let len = u32_at(tex, 8) as usize;
            let ofs = u32_at(tex, 12) as usize;
            if u32_at(tex, 0) != 0 || len == 0 {
                return Ok(None);
            }
            if len > 4096 {
                return Err(invalid("legacy M2 texture path too long"));
            }
            let bytes = data
                .get(
                    ofs..ofs
                        .checked_add(len)
                        .ok_or_else(|| invalid("legacy texture path overflow"))?,
                )
                .ok_or_else(|| invalid("legacy M2 texture outside data"))?;
            Ok(Some(
                std::str::from_utf8(bytes)
                    .map_err(io::Error::other)?
                    .trim_end_matches('\0'),
            ))
        })
        .collect()
}

/// Original name-based RAW references, without loading mesh geometry.
pub fn legacy_raw_references(
    data: &[u8],
    name: &str,
    animations: bool,
) -> io::Result<Vec<RawReference>> {
    let mut refs = Vec::new();
    let mut add = |name: String, group, extension, animation| {
        if !name.is_empty() {
            refs.push(RawReference {
                id: 0,
                group,
                extension,
                animation,
                source_path: Some(name),
            });
        }
    };
    if data.starts_with(b"MD20") {
        if data.len() < 156 {
            return Err(invalid("truncated legacy M2 header"));
        }
        let version = u32_at(data, 4);
        if !matches!(version, 256 | 257 | 260..=264) {
            return Err(invalid("unsupported legacy M2 version"));
        }
        let views = if version <= 257 { 76 } else { 68 };
        let textures = views + if version < 264 { 16 } else { 12 };
        if u32_at(data, textures) > 8192 {
            return Err(invalid("legacy RAW texture budget exceeded"));
        }
        for texture in m2_texture_names(data, textures)?.into_iter().flatten() {
            add(texture.to_owned(), "textures", "blp", None);
        }
        if version == 264 {
            let count = u32_at(data, views) as usize;
            if count > 32 {
                return Err(invalid("legacy M2 skin count exceeds budget"));
            }
            for i in 0..count {
                add(format!("{}{i:02}.skin", stem(name)?), "skins", "skin", None);
            }
            if animations {
                let rig = Rig::parse(data, 44, data, 28)?;
                for (animation, variation) in rig.legacy_animation_sources() {
                    add(
                        format!("{}{animation:04}-{variation:02}.anim", stem(name)?),
                        "anims",
                        "anim",
                        Some((animation, variation)),
                    );
                }
            }
        }
    } else {
        let tables = chunks(data)?;
        check_wmo_version(&tables)?;
        let header = required(&tables, b"DHOM")?;
        if header.len() < 64 {
            return Err(invalid("truncated legacy WMO header"));
        }
        let count = u32_at(header, 4) as usize;
        if count == 0 || count > 4096 {
            return Err(invalid("legacy WMO group limit"));
        }
        for i in 0..count {
            add(format!("{}_{i:03}.wmo", stem(name)?), "groups", "wmo", None);
        }
        let names = required(&tables, b"XTOM")?;
        for (i, text) in names
            .split(|&byte| byte == 0)
            .filter(|s| !s.is_empty())
            .enumerate()
        {
            if i + count >= 8192 {
                return Err(invalid("legacy RAW dependency budget exceeded"));
            }
            if text.len() > 4096 {
                return Err(invalid("legacy WMO texture path too long"));
            }
            add(
                std::str::from_utf8(text)
                    .map_err(io::Error::other)?
                    .to_owned(),
                "textures",
                "blp",
                None,
            );
        }
    }
    if refs.len() > 8192 {
        return Err(invalid("legacy RAW dependency budget exceeded"));
    }
    let mut unique = std::collections::BTreeSet::new();
    refs.retain(|r| {
        unique.insert((
            r.group,
            r.source_path.as_deref().unwrap_or("").to_ascii_lowercase(),
            r.animation,
        ))
    });
    Ok(refs)
}

pub fn legacy_mesh(
    data: &[u8],
    name: &str,
    mut resolve: impl FnMut(&str) -> Option<u32>,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<(Mesh, usize)> {
    let mut missing = 0;
    let mut texture = |name: &str| {
        if name.is_empty() {
            return 0;
        }
        resolve(name).unwrap_or_else(|| {
            missing += 1;
            0
        })
    };
    if data.starts_with(b"MD20") {
        if data.len() < 156 {
            return Err(invalid("truncated legacy M2 header"));
        }
        let version = u32_at(data, 4);
        if !matches!(version, 256 | 257 | 260..=264) {
            return Err(invalid("unsupported legacy M2 version"));
        }
        let vanilla = version <= 257;
        let inline = version < 264;
        let vertex_header = if vanilla { 68 } else { 60 };
        let views = vertex_header + 8;
        let textures = if inline { views + 16 } else { views + 12 };
        let materials = textures + 32 + if vanilla { 8 } else { 0 };
        let combos = materials + 16;
        if data.len() < combos + 8 {
            return Err(invalid("truncated legacy M2 arrays"));
        }
        let vertices = read_vertices(data, vertex_header)?;
        let texture_ids = m2_texture_names(data, textures)?
            .into_iter()
            .map(|name| name.map_or(0, &mut texture))
            .collect();
        let texture_lookup = u16s(array(data, combos, 2, MAX_INDICES)?)?;
        let material_flags = array(data, materials, 4, MAX_VERTICES)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| (u16_at(v, 0), u16_at(v, 2)))
            .collect();
        let rig = if version == 264 {
            let mut rig = Rig::parse(data, 44, data, 28)?;
            if rig.pending_count() != 0 {
                rig.bind_legacy_names(stem(name)?, &mut resolve);
            }
            rig
        } else {
            Rig::parse_legacy(data, vanilla)?
        };
        let model = M2 {
            vertices,
            skin_ids: Vec::new(),
            texture_types: Vec::new(),
            texture_ids,
            texture_lookup,
            material_flags,
            skeleton_id: None,
            rig,
        };
        let mesh = if inline {
            let headers = array(data, views, 44, 32)?;
            if headers.is_empty() {
                return Err(invalid("legacy M2 has no embedded views"));
            }
            model.mesh_at(
                data,
                u32_at(data, views + 4) as usize,
                if vanilla { 32 } else { 48 },
            )?
        } else {
            if u32_at(data, views) == 0 {
                return Err(invalid("legacy M2 has no external skins"));
            }
            let skin = resolve(&format!("{}00.skin", stem(name)?))
                .ok_or_else(|| invalid("legacy M2 skin name not in catalog"))?;
            model.mesh(&read(skin)?)?
        };
        return Ok((mesh, missing));
    }
    let root = chunks(data)?;
    check_wmo_version(&root)?;
    let header = required(&root, b"DHOM")?;
    if header.len() < 64 {
        return Err(invalid("truncated legacy WMO header"));
    }
    let n = u32_at(header, 4) as usize;
    if n == 0 || n > 4096 {
        return Err(invalid("legacy WMO group limit"));
    }
    let names = required(&root, b"XTOM")?;
    let (records, tail) = required(&root, b"TMOM")?.as_chunks::<64>();
    if !tail.is_empty() || records.len() != u32_at(header, 0) as usize || records.len() > 65536 {
        return Err(invalid("invalid legacy WMO material table"));
    }
    let mut materials = Vec::new();
    for m in records {
        let mut texture_ids = Vec::new();
        for (i, offset) in [12, 24, 36].into_iter().enumerate() {
            let pos = u32_at(m, offset) as usize;
            if pos != 0 || i == 0 {
                texture_ids.push(texture(name_at(names, pos)?));
            }
        }
        materials.push(MaterialLayer {
            flags: u32_at(m, 0),
            shader_id: u32_at(m, 4),
            blend_mode: u32_at(m, 8),
            texture_ids,
        });
    }
    let group_ids = (0..n)
        .map(|i| {
            resolve(&format!("{}_{i:03}.wmo", stem(name)?))
                .ok_or_else(|| invalid("legacy WMO group name not in catalog"))
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok((
        Wmo {
            group_ids,
            materials,
        }
        .mesh(read)?,
        missing,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put(data: &mut [u8], offset: usize, value: u32) {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn pair(data: &mut Vec<u8>, header: usize, bytes: &[u8], count: u32) {
        let offset = data.len() as u32;
        put(data, header, count);
        put(data, header + 4, offset);
        data.extend(bytes);
    }
    fn m2(version: u32) -> (Vec<u8>, Vec<u8>) {
        let vanilla = version <= 257;
        let inline = version < 264;
        let v = if vanilla { 68 } else { 60 };
        let views = v + 8;
        let textures = if inline { views + 16 } else { views + 12 };
        let mats = textures + 32 + if vanilla { 8 } else { 0 };
        let mut body = vec![0; 160];
        body[..4].copy_from_slice(b"MD20");
        put(&mut body, 4, version);
        let mut vertices = [0; 144];
        put(&mut vertices, 48, 1f32.to_bits());
        put(&mut vertices, 100, 1f32.to_bits());
        pair(&mut body, v, &vertices, 3);
        let name = b"art\\red.blp\0";
        let name_offset = body.len() as u32;
        body.extend(name);
        let mut tex = [0; 16];
        put(&mut tex, 8, name.len() as u32);
        put(&mut tex, 12, name_offset);
        pair(&mut body, textures, &tex, 1);
        pair(&mut body, mats, &[0; 4], 1);
        pair(&mut body, mats + 16, &[0; 2], 1);
        let mut skin = vec![0; 48];
        skin[..4].copy_from_slice(b"SKIN");
        let h = if inline {
            let offset = body.len();
            pair(&mut body, views, &[0; 44], 1);
            offset
        } else {
            put(&mut body, views, 1);
            4
        };
        let target = if inline { &mut body } else { &mut skin };
        pair(target, h, &[0, 0, 1, 0, 2, 0], 3);
        pair(target, h + 8, &[0, 0, 1, 0, 2, 0], 3);
        let mut sub = vec![0; if vanilla { 32 } else { 48 }];
        sub[10] = 3;
        pair(target, h + 24, &sub, 1);
        let mut unit = [0; 24];
        unit[14] = 1;
        pair(target, h + 32, &unit, 1);
        (body, skin)
    }
    #[test]
    fn legacy_inline_and_external_skin_use_same_mesh() {
        for version in [256, 260, 264] {
            let (body, skin) = m2(version);
            let (mesh, missing) = legacy_mesh(
                &body,
                "thing.m2",
                |name| match name {
                    "art\\red.blp" => Some(3),
                    "thing00.skin" => Some(4),
                    _ => None,
                },
                |id| {
                    assert_eq!(id, 4);
                    Ok(skin.clone())
                },
            )
            .unwrap();
            assert_eq!(mesh.triangle_count(), 1);
            assert_eq!(mesh.vertices.len(), 3);
            assert_eq!(mesh.primitives[0].materials[0].texture_ids, [3]);
            assert_eq!(missing, 0);
        }
    }

    #[test]
    fn vanilla_and_tbc_absolute_animation_ranges() {
        for version in [256, 257, 260, 261, 262, 263] {
            let (mut body, _) = m2(version);
            let mut seq = [0; 136];
            put(&mut seq, 4, 100);
            put(&mut seq, 8, 1100);
            seq[68..70].copy_from_slice(&5u16.to_le_bytes());
            put(&mut seq, 72, 2000);
            put(&mut seq, 76, 3000);
            pair(&mut body, 28, &seq, 2);
            let first_track = if version <= 257 { 12 } else { 16 };
            let mut bone = vec![0; first_track + 96];
            bone[8..10].copy_from_slice(&(-1i16).to_le_bytes());
            bone[first_track..first_track + 2].copy_from_slice(&1u16.to_le_bytes());
            bone[first_track + 2..first_track + 4].copy_from_slice(&u16::MAX.to_le_bytes());
            let ranges = [0u32, 1, 2, 3]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>();
            let times = [100u32, 1100, 2000, 3000]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>();
            let values = [0f32, 0., 0., 1., 2., 3., 0., 0., 0., 4., 5., 6.]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>();
            for (offset, data, count) in [(4, ranges, 2), (12, times, 4), (20, values, 4)] {
                put(&mut bone, first_track + offset, count);
                put(&mut bone, first_track + offset + 4, body.len() as u32);
                body.extend(data);
            }
            pair(&mut body, if version <= 257 { 52 } else { 44 }, &bone, 1);
            let (mesh, _) = legacy_mesh(
                &body,
                "test.m2",
                |n| (n == "art\\red.blp").then_some(3),
                |_| unreachable!(),
            )
            .unwrap();
            assert_eq!(mesh.rig.bones.len(), 1);
            assert_eq!(mesh.rig.clips[0].duration_ms, 1000);
            assert_eq!(mesh.rig.clips[0].channels[0].times, [0, 1000]);
            assert_eq!(mesh.rig.clips[0].channels[0].values[1], [1., 3., -2., 0.]);
            assert_eq!(mesh.rig.clips[1].channels[0].times, [0, 1000]);
            assert_eq!(mesh.rig.clips[1].channels[0].values[1], [4., 6., -5., 0.]);
            assert_eq!(mesh.rig.unsupported_tracks, 0);
            // A malformed inclusive range must not read past the source key table.
            let bone_ofs = u32_at(&body, if version <= 257 { 56 } else { 48 }) as usize;
            let ranges_ofs = u32_at(&body, bone_ofs + first_track + 8) as usize;
            put(&mut body, ranges_ofs + 4, 99);
            assert!(Rig::parse_legacy(&body, version <= 257).is_err());
        }
    }

    #[test]
    fn legacy_raw_paths_follow_model_versions_and_texture_names() {
        for version in [256, 257, 260, 261, 262, 263, 264] {
            let (mut body, _) = m2(version);
            let refs = legacy_raw_references(&body, "art/test.m2", false).unwrap();
            assert_eq!(refs[0].source_path.as_deref(), Some("art\\red.blp"));
            assert_eq!(refs[0].extension, "blp");
            assert_eq!(refs.len(), if version == 264 { 2 } else { 1 });
            if version == 264 {
                assert_eq!(refs[1].source_path.as_deref(), Some("art/test00.skin"));
                put(&mut body, 68, 2);
                assert_eq!(
                    legacy_raw_references(&body, "art/test.m2", false).unwrap()[2]
                        .source_path
                        .as_deref(),
                    Some("art/test01.skin")
                );
            }
        }
    }

    #[test]
    fn wotlk_embedded_and_named_external_animation() {
        let (mut body, skin) = m2(264);
        let mut sequences = [0; 128];
        put(&mut sequences, 4, 1000);
        put(&mut sequences, 12, 0x20);
        sequences[64..66].copy_from_slice(&5u16.to_le_bytes());
        sequences[66..68].copy_from_slice(&2u16.to_le_bytes());
        put(&mut sequences, 68, 1000);
        pair(&mut body, 28, &sequences, 2);
        let mut time_desc = [0; 16];
        put(&mut time_desc, 0, 2);
        put(&mut time_desc, 4, body.len() as u32);
        body.extend([0u32, 1000].into_iter().flat_map(u32::to_le_bytes));
        put(&mut time_desc, 8, 2);
        let mut value_desc = [0; 16];
        put(&mut value_desc, 0, 2);
        put(&mut value_desc, 4, body.len() as u32);
        body.extend(
            [0f32, 0., 0., 1., 2., 3.]
                .into_iter()
                .flat_map(f32::to_le_bytes),
        );
        put(&mut value_desc, 8, 2);
        put(&mut value_desc, 12, 8);
        let mut bone = [0; 88];
        bone[8..10].copy_from_slice(&(-1i16).to_le_bytes());
        bone[16..18].copy_from_slice(&1u16.to_le_bytes());
        bone[18..20].copy_from_slice(&u16::MAX.to_le_bytes());
        put(&mut bone, 20, 2);
        put(&mut bone, 24, body.len() as u32);
        body.extend(time_desc);
        put(&mut bone, 28, 2);
        put(&mut bone, 32, body.len() as u32);
        body.extend(value_desc);
        pair(&mut body, 44, &bone, 1);
        let (mut mesh, _) = legacy_mesh(
            &body,
            "test.m2",
            |name| match name {
                "test00.skin" => Some(2),
                "art\\red.blp" => Some(3),
                "test0005-02.anim" => Some(4),
                _ => None,
            },
            |id| {
                assert_eq!(id, 2);
                Ok(skin.clone())
            },
        )
        .unwrap();
        assert_eq!(mesh.rig.bones.len(), 1);
        assert_eq!(mesh.rig.clips[0].channels[0].values[1], [1., 3., -2., 0.]);
        assert_eq!(mesh.rig.pending_count(), 1);
        let refs = legacy_raw_references(&body, "test.m2", true).unwrap();
        assert!(
            refs.iter()
                .any(|r| r.source_path.as_deref() == Some("test0005-02.anim")
                    && r.animation == Some((5, 2)))
        );
        let mut external = Vec::new();
        external.extend([0u32, 1000].into_iter().flat_map(u32::to_le_bytes));
        external.extend(
            [0f32, 0., 0., 4., 5., 6.]
                .into_iter()
                .flat_map(f32::to_le_bytes),
        );
        assert_eq!(
            mesh.rig.resolve_external(|id| {
                assert_eq!(id, 4);
                Ok(external.clone())
            }),
            0
        );
        assert_eq!(mesh.rig.clips[1].channels[0].values[1], [4., 6., -5., 0.]);
        assert_eq!(mesh.rig.pending_count(), 0);
    }

    fn chunk(tag: &[u8; 4], body: &[u8], out: &mut Vec<u8>) {
        out.extend(tag);
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
    }
    #[test]
    fn legacy_wmo_texture_offset_zero_and_named_group() {
        let mut root = Vec::new();
        chunk(b"REVM", &17u32.to_le_bytes(), &mut root);
        let mut header = [0; 64];
        put(&mut header, 0, 1);
        put(&mut header, 4, 1);
        chunk(b"DHOM", &header, &mut root);
        chunk(b"XTOM", b"art\\red.blp\0", &mut root);
        chunk(b"TMOM", &[0; 64], &mut root);
        let mut body = vec![0; 68];
        let mut vertices = [0; 36];
        put(&mut vertices, 12, 1f32.to_bits());
        put(&mut vertices, 28, 1f32.to_bits());
        chunk(b"TVOM", &vertices, &mut body);
        chunk(b"RNOM", &[0; 36], &mut body);
        chunk(b"VTOM", &[0; 24], &mut body);
        chunk(b"IVOM", &[0, 0, 1, 0, 2, 0], &mut body);
        let mut batch = [0; 24];
        batch[16] = 3;
        chunk(b"ABOM", &batch, &mut body);
        let mut group = Vec::new();
        chunk(b"REVM", &17u32.to_le_bytes(), &mut group);
        chunk(b"PGOM", &body, &mut group);
        let (mesh, missing) = legacy_mesh(
            &root,
            "root.wmo",
            |n| match n {
                "art\\red.blp" => Some(7),
                "root_000.wmo" => Some(8),
                _ => None,
            },
            |id| {
                assert_eq!(id, 8);
                Ok(group.clone())
            },
        )
        .unwrap();
        assert_eq!(mesh.triangle_count(), 1);
        assert_eq!(mesh.primitives[0].materials[0].texture_ids, [7]);
        assert_eq!(missing, 0);
    }
}
