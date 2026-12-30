//! Static geometry writers. Mesh coordinates already match the original exporter.
use crate::model::{Mesh, Primitive, Rig, TrackPath};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, Write},
};

fn validate(mesh: &Mesh) -> io::Result<()> {
    if mesh.vertices.is_empty()
        || mesh.primitives.is_empty()
        || mesh.primitives.iter().any(|primitive| {
            primitive.indices.is_empty()
                || !primitive.indices.len().is_multiple_of(3)
                || primitive
                    .indices
                    .iter()
                    .any(|&index| index as usize >= mesh.vertices.len())
        })
        || mesh.vertices.iter().any(|vertex| {
            vertex
                .position
                .iter()
                .chain(&vertex.normal)
                .chain(&vertex.uv)
                .chain(&vertex.uv2)
                .any(|value| !value.is_finite())
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid mesh geometry",
        ));
    }
    Ok(())
}

fn safe_label(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn write_obj(mesh: &Mesh, library: Option<&str>, writer: impl Write) -> io::Result<()> {
    write_obj_named(mesh, library, |i| format!("material_{i}"), writer)
}

pub fn write_obj_named(
    mesh: &Mesh,
    library: Option<&str>,
    mut material: impl FnMut(usize) -> String,
    mut writer: impl Write,
) -> io::Result<()> {
    validate(mesh)?;
    writeln!(writer, "# Exported using wow.export (Rust)")?;
    if let Some(library) = library {
        writeln!(writer, "mtllib {library}")?;
    }
    for vertex in &mesh.vertices {
        let [x, y, z] = vertex.position;
        writeln!(writer, "v {x} {y} {z}")?;
    }
    for vertex in &mesh.vertices {
        let [u, v] = vertex.uv;
        writeln!(writer, "vt {u} {}", 1.0 - v)?;
    }
    for vertex in &mesh.vertices {
        let [x, y, z] = vertex.normal;
        writeln!(writer, "vn {x} {y} {z}")?;
    }
    for (i, primitive) in mesh.primitives.iter().enumerate() {
        writeln!(writer, "g {}", safe_label(&primitive.name))?;
        if library.is_some() {
            writeln!(writer, "usemtl {}", safe_label(&material(i)))?;
        }
        for [a, b, c] in primitive.indices.as_chunks::<3>().0 {
            let (a, b, c) = (a + 1, b + 1, c + 1);
            writeln!(writer, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}")?;
        }
    }
    Ok(())
}

fn first_texture(primitive: &Primitive, textures: &BTreeMap<u32, Vec<u8>>) -> Option<u32> {
    primitive
        .materials
        .iter()
        .flat_map(|layer| &layer.texture_ids)
        .copied()
        .find(|id| textures.contains_key(id))
}

pub fn write_mtl(
    mesh: &Mesh,
    textures: &BTreeMap<u32, Vec<u8>>,
    mut writer: impl Write,
) -> io::Result<()> {
    for (i, primitive) in mesh.primitives.iter().enumerate() {
        writeln!(writer, "newmtl material_{i}\nKd 1 1 1\nd 1")?;
        if let Some(texture) = first_texture(primitive, textures) {
            writeln!(writer, "map_Kd texture_{texture}.png")?;
        }
        writeln!(writer)?;
    }
    Ok(())
}

/// Binary STL contains triangle geometry only.
pub fn write_stl(mesh: &Mesh, mut writer: impl Write) -> io::Result<()> {
    validate(mesh)?;
    let mut header = [0; 80];
    header[..10].copy_from_slice(b"wow.export");
    writer.write_all(&header)?;
    let count = u32::try_from(mesh.triangle_count()).map_err(io::Error::other)?;
    writer.write_all(&count.to_le_bytes())?;
    for primitive in &mesh.primitives {
        for [a, b, c] in primitive.indices.as_chunks::<3>().0 {
            let [a, b, c] = [a, b, c].map(|index| mesh.vertices[*index as usize].position);
            let u = std::array::from_fn::<_, 3, _>(|i| f64::from(b[i]) - f64::from(a[i]));
            let v = std::array::from_fn::<_, 3, _>(|i| f64::from(c[i]) - f64::from(a[i]));
            let cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let len = cross.iter().map(|v| v * v).sum::<f64>().sqrt();
            let normal = if len > 0.0 {
                cross.map(|v| (v / len) as f32)
            } else {
                [0.; 3]
            };
            for value in normal.into_iter().chain(a).chain(b).chain(c) {
                writer.write_all(&value.to_le_bytes())?;
            }
            writer.write_all(&[0, 0])?;
        }
    }
    Ok(())
}

/// glTF JSON and its one binary buffer. With no URI, PNG images are embedded for GLB.
pub struct Gltf {
    pub json: Vec<u8>,
    pub binary: Vec<u8>,
}

impl Gltf {
    pub fn build(
        mesh: &Mesh,
        textures: &BTreeMap<u32, Vec<u8>>,
        buffer_uri: Option<&str>,
    ) -> io::Result<Self> {
        Self::build_with_rig(mesh, &mesh.rig, textures, buffer_uri)
    }

    pub fn build_with_rig(
        mesh: &Mesh,
        rig: &Rig,
        textures: &BTreeMap<u32, Vec<u8>>,
        buffer_uri: Option<&str>,
    ) -> io::Result<Self> {
        validate(mesh)?;
        let skinned = !rig.bones.is_empty();
        let mut binary = Vec::new();
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for vertex in &mesh.vertices {
            for i in 0..3 {
                min[i] = min[i].min(vertex.position[i]);
                max[i] = max[i].max(vertex.position[i]);
            }
            let normal = normalize(vertex.normal);
            for value in vertex
                .position
                .into_iter()
                .chain(normal)
                .chain(vertex.uv)
                .chain(vertex.uv2)
            {
                binary.extend(value.to_le_bytes());
            }
            if skinned {
                let sum: u32 = vertex.weights.iter().map(|&weight| u32::from(weight)).sum();
                let mut joints = vertex.joints;
                let mut weights = [0f32; 4];
                for i in 0..4 {
                    if vertex.weights[i] == 0 {
                        joints[i] = 0;
                    } else if usize::from(joints[i]) >= rig.bones.len() {
                        return Err(io::Error::other("vertex joint outside M2 skeleton"));
                    }
                    if sum > 0 {
                        weights[i] = f32::from(vertex.weights[i]) / sum as f32;
                    }
                }
                if sum == 0 {
                    joints[0] = 0;
                    weights[0] = 1.;
                }
                binary.extend(joints);
                for value in weights {
                    binary.extend(value.to_le_bytes());
                }
            }
        }
        let mut views = vec![
            json!({"buffer":0,"byteOffset":0,"byteLength":binary.len(),"byteStride":if skinned {60}else{40},"target":34962}),
        ];
        let count = mesh.vertices.len();
        let mut accessors = vec![
            json!({"bufferView":0,"byteOffset":0,"componentType":5126,"count":count,"type":"VEC3","min":min,"max":max}),
            json!({"bufferView":0,"byteOffset":12,"componentType":5126,"count":count,"type":"VEC3"}),
            json!({"bufferView":0,"byteOffset":24,"componentType":5126,"count":count,"type":"VEC2"}),
            json!({"bufferView":0,"byteOffset":32,"componentType":5126,"count":count,"type":"VEC2"}),
        ];
        let mut attributes = json!({"POSITION":0,"NORMAL":1,"TEXCOORD_0":2,"TEXCOORD_1":3});
        if skinned {
            accessors.push(json!({"bufferView":0,"byteOffset":40,"componentType":5121,"count":count,"type":"VEC4"}));
            accessors.push(json!({"bufferView":0,"byteOffset":44,"componentType":5126,"count":count,"type":"VEC4"}));
            attributes["JOINTS_0"] = json!(4);
            attributes["WEIGHTS_0"] = json!(5);
        }
        let mut primitives = Vec::new();
        let mut materials = Vec::new();
        let mut images = Vec::new();
        let mut texture_refs = Vec::new();
        let mut texture_index = BTreeMap::new();
        for (&id, png) in textures {
            let index = images.len();
            let image = if buffer_uri.is_some() {
                json!({"uri":format!("texture_{id}.png")})
            } else {
                align(&mut binary, 0);
                let view = views.len();
                views.push(json!({"buffer":0,"byteOffset":binary.len(),"byteLength":png.len()}));
                binary.extend(png);
                json!({"bufferView":view,"mimeType":"image/png"})
            };
            images.push(image);
            texture_refs.push(json!({"source":index}));
            texture_index.insert(id, index);
        }
        align(&mut binary, 0);
        for (index, primitive) in mesh.primitives.iter().enumerate() {
            let view = views.len();
            let accessor = accessors.len();
            let offset = binary.len();
            for index in &primitive.indices {
                binary.extend(index.to_le_bytes());
            }
            views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":binary.len()-offset,"target":34963}));
            accessors.push(json!({"bufferView":view,"componentType":5125,"count":primitive.indices.len(),"type":"SCALAR"}));
            let layers: Vec<Value> = primitive.materials.iter().map(|layer| json!({"flags":layer.flags,"blendMode":layer.blend_mode,"shaderId":layer.shader_id,"textureFileDataIDs":layer.texture_ids})).collect();
            let mut material = json!({"name":format!("material_{index}"),"pbrMetallicRoughness":{"metallicFactor":0.0,"roughnessFactor":1.0},"extras":{"wowLayers":layers}});
            if let Some(texture) = first_texture(primitive, textures) {
                material["pbrMetallicRoughness"]["baseColorTexture"] =
                    json!({"index":texture_index[&texture]});
            }
            let blend = primitive
                .materials
                .first()
                .map_or(0, |layer| layer.blend_mode);
            if blend != 0 {
                material["alphaMode"] = json!(if blend == 1 { "MASK" } else { "BLEND" });
            }
            materials.push(material);
            primitives.push(json!({"attributes":attributes,"indices":accessor,"material":index,"extras":{"name":primitive.name}}));
        }
        let rig_json = if skinned {
            Some(append_rig(rig, &mut binary, &mut views, &mut accessors)?)
        } else {
            None
        };
        let mut buffer = json!({"byteLength":binary.len()});
        if let Some(uri) = buffer_uri {
            buffer["uri"] = json!(uri);
        }
        let mut document = json!({
            "asset":{"version":"2.0","generator":"wow.export (Rust)"},
            "scene":0, "scenes":[{"nodes":[0]}], "nodes":[{"mesh":0}],
            "meshes":[{"primitives":primitives}], "materials":materials,
            "buffers":[buffer], "bufferViews":views, "accessors":accessors
        });
        if let Some(Value::Object(rig_json)) = rig_json {
            document.as_object_mut().unwrap().extend(rig_json);
        }
        if !images.is_empty() {
            document["images"] = json!(images);
            document["textures"] = json!(texture_refs);
        }
        let json = serde_json::to_vec(&document).map_err(io::Error::other)?;
        Ok(Self { json, binary })
    }

    pub fn write_glb(mut self, mut writer: impl Write) -> io::Result<()> {
        align(&mut self.json, b' ');
        align(&mut self.binary, 0);
        let json_len = u32::try_from(self.json.len()).map_err(io::Error::other)?;
        let bin_len = u32::try_from(self.binary.len()).map_err(io::Error::other)?;
        let total = 28u32
            .checked_add(json_len)
            .and_then(|n| n.checked_add(bin_len))
            .ok_or_else(|| io::Error::other("GLB exceeds 4 GiB"))?;
        writer.write_all(b"glTF")?;
        for value in [2, total, json_len, 0x4e4f534a] {
            writer.write_all(&value.to_le_bytes())?;
        }
        writer.write_all(&self.json)?;
        writer.write_all(&bin_len.to_le_bytes())?;
        writer.write_all(&0x004e4942u32.to_le_bytes())?;
        writer.write_all(&self.binary)?;
        Ok(())
    }
}

/// Emit the rest-pose joint hierarchy, inverse bind matrices, and supported local clips.
fn append_rig(
    rig: &Rig,
    binary: &mut Vec<u8>,
    views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
) -> io::Result<Value> {
    let mut nodes = vec![json!({"mesh":0,"skin":0})];
    let mut scene = vec![0usize];
    let mut children = vec![Vec::new(); rig.bones.len()];
    for (i, bone) in rig.bones.iter().enumerate() {
        if let Some(parent) = bone.parent {
            children[parent].push(i + 1);
        } else {
            scene.push(i + 1);
        }
    }
    let view = views.len();
    let offset = binary.len();
    for (i, bone) in rig.bones.iter().enumerate() {
        let translation = rig.local_pivot(i);
        if translation.iter().any(|value| !value.is_finite()) {
            return Err(io::Error::other("invalid bone translation"));
        }
        let mut node = json!({"name":format!("bone_{i}"),"translation":translation});
        if !children[i].is_empty() {
            node["children"] = json!(children[i]);
        }
        nodes.push(node);
        let [x, y, z] = bone.pivot;
        for value in [
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., -x, -y, -z, 1.,
        ] {
            binary.extend(value.to_le_bytes());
        }
    }
    views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":binary.len()-offset}));
    let inverse_bind = accessors.len();
    accessors.push(
        json!({"bufferView":view,"componentType":5126,"count":rig.bones.len(),"type":"MAT4"}),
    );
    let joints: Vec<_> = (1..=rig.bones.len()).collect();
    let mut skin = json!({"joints":joints,"inverseBindMatrices":inverse_bind});
    if scene.len() == 2 {
        skin["skeleton"] = json!(scene[1]);
    }
    let mut animations = Vec::new();
    for clip in &rig.clips {
        let mut samplers = Vec::new();
        let mut channels = Vec::new();
        for channel in &clip.channels {
            if channel.times.is_empty() || channel.times.len() != channel.values.len() {
                continue;
            }
            let times: Vec<_> = channel
                .times
                .iter()
                .map(|&time| time as f32 / 1000.)
                .collect();
            if times.windows(2).any(|pair| pair[0] >= pair[1]) {
                continue;
            }
            let offset = binary.len();
            for time in &times {
                binary.extend(time.to_le_bytes());
            }
            let view = views.len();
            views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":binary.len()-offset}));
            let input = accessors.len();
            accessors.push(json!({"bufferView":view,"componentType":5126,"type":"SCALAR","count":times.len(),"min":[times[0]],"max":[times[times.len()-1]]}));
            let offset = binary.len();
            let components = channel.path.components();
            let pivot = rig.local_pivot(channel.bone);
            for value in &channel.values {
                for (i, &value) in value[..components].iter().enumerate() {
                    let value = if channel.path == TrackPath::Translation {
                        value + pivot[i]
                    } else {
                        value
                    };
                    if !value.is_finite() {
                        return Err(io::Error::other("non-finite animation output"));
                    }
                    binary.extend(value.to_le_bytes());
                }
            }
            let view = views.len();
            views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":binary.len()-offset}));
            let output = accessors.len();
            accessors.push(json!({"bufferView":view,"componentType":5126,"type":if components==4 {"VEC4"}else{"VEC3"},"count":times.len()}));
            let sampler = samplers.len();
            samplers.push(json!({"input":input,"output":output,"interpolation":if channel.step{"STEP"}else{"LINEAR"}}));
            channels.push(json!({"sampler":sampler,"target":{"node":channel.bone+1,"path":channel.path.name()}}));
        }
        if !channels.is_empty() {
            animations.push(json!({"name":format!("animation_{}_{}",clip.id,clip.variation),"samplers":samplers,"channels":channels,"extras":{"durationMs":clip.duration_ms}}));
        }
    }
    let mut result = json!({"nodes":nodes,"scenes":[{"nodes":scene}],"skins":[skin]});
    if !animations.is_empty() {
        result["animations"] = json!(animations);
    }
    Ok(result)
}

fn align(data: &mut Vec<u8>, value: u8) {
    data.resize(data.len().next_multiple_of(4), value);
}

fn normalize(vector: [f32; 3]) -> [f32; 3] {
    let len = vector
        .iter()
        .map(|&v| f64::from(v).powi(2))
        .sum::<f64>()
        .sqrt();
    if len > 0.0 {
        vector.map(|v| (f64::from(v) / len) as f32)
    } else {
        [0., 1., 0.]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MaterialLayer, Vertex};

    fn triangle() -> Mesh {
        let vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
            .into_iter()
            .map(|position| Vertex {
                position,
                normal: [0., 0., 1.],
                uv: [position[0], position[1]],
                uv2: [0.; 2],
                weights: [0; 4],
                joints: [0; 4],
            })
            .collect();
        Mesh {
            vertices,
            rig: Default::default(),
            primitives: vec![Primitive {
                name: "triangle".into(),
                indices: vec![0, 1, 2],
                materials: vec![MaterialLayer {
                    flags: 0,
                    blend_mode: 1,
                    shader_id: 0,
                    texture_ids: vec![42],
                }],
            }],
        }
    }

    #[test]
    fn obj_stl_keep_faces_and_geometry() {
        let mesh = triangle();
        let mut output = Vec::new();
        write_obj(&mesh, Some("file_1.mtl"), &mut output).unwrap();
        let obj = String::from_utf8(output).unwrap();
        assert!(obj.contains("vt 0 1"));
        assert!(obj.contains("f 1/1/1 2/2/2 3/3/3"));
        assert!(obj.contains("usemtl material_0"));
        let mut stl = Vec::new();
        write_stl(&mesh, &mut stl).unwrap();
        assert_eq!(stl.len(), 134);
        assert_eq!(&stl[80..84], &1u32.to_le_bytes());
        assert_eq!(f32::from_le_bytes(stl[92..96].try_into().unwrap()), 1.);
    }

    #[test]
    fn gltf_glb_layout_and_embedded_texture() {
        let mesh = triangle();
        let mut png = Vec::new();
        crate::blp::write_png(
            &image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255])),
            &mut png,
        )
        .unwrap();
        let textures = BTreeMap::from([(42, png.clone())]);
        let external = Gltf::build(&mesh, &textures, Some("file_1.bin")).unwrap();
        let json: Value = serde_json::from_slice(&external.json).unwrap();
        assert_eq!(json["buffers"][0]["byteLength"], external.binary.len());
        assert_eq!(json["buffers"][0]["uri"], "file_1.bin");
        assert_eq!(json["accessors"][0]["min"], json!([0., 0., 0.]));
        assert_eq!(json["images"][0]["uri"], "texture_42.png");
        assert_eq!(json["materials"][0]["alphaMode"], "MASK");
        let glb = Gltf::build(&mesh, &textures, None).unwrap();
        let json: Value = serde_json::from_slice(&glb.json).unwrap();
        let image_view = json["images"][0]["bufferView"].as_u64().unwrap() as usize;
        let offset = json["bufferViews"][image_view]["byteOffset"]
            .as_u64()
            .unwrap() as usize;
        assert_eq!(&glb.binary[offset..offset + png.len()], png);
        let mut bytes = Vec::new();
        glb.write_glb(&mut bytes).unwrap();
        assert_eq!(&bytes[..4], b"glTF");
        assert_eq!(
            u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize,
            bytes.len()
        );
        let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        assert_eq!(json_len % 4, 0);
        assert_eq!(&bytes[24 + json_len..28 + json_len], b"BIN\0");
        let mut mtl = Vec::new();
        write_mtl(&mesh, &textures, &mut mtl).unwrap();
        assert!(
            String::from_utf8(mtl)
                .unwrap()
                .contains("map_Kd texture_42.png")
        );
    }
    #[test]
    fn provided_rig_overrides_mesh_rig_for_lazy_animation_export() {
        use crate::model::{Bone, Channel, Clip};
        let mut mesh = triangle();
        mesh.rig.bones.push(Bone {
            name_crc: 0,
            parent: None,
            pivot: [0.; 3],
        });
        let mut resolved = mesh.rig.clone();
        resolved.clips.push(Clip {
            id: 1,
            variation: 0,
            duration_ms: 1000,
            flags: 0,
            channels: vec![Channel {
                bone: 0,
                path: TrackPath::Translation,
                step: false,
                times: vec![0, 1000],
                values: vec![[0.; 4], [1., 0., 0., 0.]],
            }],
        });
        let gltf = Gltf::build_with_rig(&mesh, &resolved, &BTreeMap::new(), None).unwrap();
        let json: Value = serde_json::from_slice(&gltf.json).unwrap();
        assert_eq!(json["skins"][0]["joints"], json!([1]));
        assert_eq!(
            json["animations"][0]["channels"][0]["target"]["path"],
            "translation"
        );
    }
}
