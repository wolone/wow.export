//! Static geometry writers. Mesh coordinates already match the original exporter.
use crate::model::{Mesh, Primitive};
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

pub fn write_obj(mesh: &Mesh, library: Option<&str>, mut writer: impl Write) -> io::Result<()> {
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
            writeln!(writer, "usemtl material_{i}")?;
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
        validate(mesh)?;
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
        }
        let mut views = vec![
            json!({"buffer":0,"byteOffset":0,"byteLength":binary.len(),"byteStride":40,"target":34962}),
        ];
        let count = mesh.vertices.len();
        let mut accessors = vec![
            json!({"bufferView":0,"byteOffset":0,"componentType":5126,"count":count,"type":"VEC3","min":min,"max":max}),
            json!({"bufferView":0,"byteOffset":12,"componentType":5126,"count":count,"type":"VEC3"}),
            json!({"bufferView":0,"byteOffset":24,"componentType":5126,"count":count,"type":"VEC2"}),
            json!({"bufferView":0,"byteOffset":32,"componentType":5126,"count":count,"type":"VEC2"}),
        ];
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
            primitives.push(json!({"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2,"TEXCOORD_1":3},"indices":accessor,"material":index,"extras":{"name":primitive.name}}));
        }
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
}
