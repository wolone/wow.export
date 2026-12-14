use super::*;
use flate2::{write::ZlibEncoder, Compression};
use std::io::Write;

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wrap(content: &[u8], compressed: bool) -> (Key, Key, Vec<u8>) {
    let mut blte = b"BLTE".to_vec();
    if compressed {
        let mut encoder = ZlibEncoder::new(vec![b'Z'], Compression::default());
        encoder.write_all(content).unwrap();
        let frame = encoder.finish().unwrap();
        blte.extend_from_slice(&36u32.to_be_bytes());
        blte.extend_from_slice(&[15, 0, 0, 1]);
        blte.extend_from_slice(&(frame.len() as u32).to_be_bytes());
        blte.extend_from_slice(&(content.len() as u32).to_be_bytes());
        blte.extend_from_slice(&md5::compute(&frame).0);
        let ekey = md5::compute(&blte).0;
        blte.extend_from_slice(&frame);
        (md5::compute(content).0, ekey, blte)
    } else {
        blte.extend_from_slice(&[0, 0, 0, 0, b'N']);
        blte.extend_from_slice(content);
        (md5::compute(content).0, md5::compute(&blte).0, blte)
    }
}

fn fixture() -> Fixture {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base =
        Fixture(std::env::temp_dir().join(format!("wow-casc-{}-{stamp}", std::process::id())));
    let data = base.0.join("Data/data");
    fs::create_dir_all(&data).unwrap();

    let (model, skin) = sample_geometry();
    let model = wrap(&model, true);
    let texture = wrap(b"BLP2synthetic-texture", false);
    let skin = wrap(&skin, true);

    let mut root = b"TSFM".to_vec();
    for value in [24u32, 2, 3, 0, 0, 3, 0x42, 0x10000000, 0] {
        root.extend_from_slice(&value.to_le_bytes());
    }
    root.push(0);
    root.extend_from_slice(&101i32.to_le_bytes());
    root.extend_from_slice(&99i32.to_le_bytes());
    root.extend_from_slice(&0i32.to_le_bytes());
    root.extend_from_slice(&model.0);
    root.extend_from_slice(&texture.0);
    root.extend_from_slice(&skin.0);
    let root = wrap(&root, true);

    let mut encoding = b"EN\x01\x10\x10".to_vec();
    encoding.extend_from_slice(&1u16.to_be_bytes());
    encoding.extend_from_slice(&1u16.to_be_bytes());
    encoding.extend_from_slice(&1u32.to_be_bytes());
    encoding.extend_from_slice(&0u32.to_be_bytes());
    encoding.push(0);
    encoding.extend_from_slice(&0u32.to_be_bytes());
    encoding.extend_from_slice(&[0; 32]);
    for (ckey, ekey) in [
        (root.0, root.1),
        (model.0, model.1),
        (texture.0, texture.1),
        (skin.0, skin.1),
    ] {
        encoding.extend_from_slice(&[1, 0, 0, 0, 0, 0]);
        encoding.extend_from_slice(&ckey);
        encoding.extend_from_slice(&ekey);
    }
    encoding.resize(22 + 32 + 1024, 0);
    let encoding = wrap(&encoding, false);

    let config = format!(
        "root = {:x}\nencoding = {:x} {:x}\n",
        md5::Digest(root.0),
        md5::Digest(encoding.0),
        md5::Digest(encoding.1)
    );
    let build = format!("{:x}", md5::compute(&config));
    let config_dir = base
        .0
        .join("Data/config")
        .join(&build[..2])
        .join(&build[2..4]);
    fs::create_dir_all(&config_dir).unwrap();
    fs::write(config_dir.join(&build), config).unwrap();
    fs::write(base.0.join(".build.info"), format!("Product!STRING:0|Version!STRING:0|Active!DEC:1|Build Key!HEX:16\r\nwow|12.0.1.1|1|{build}\r\n")).unwrap();

    let mut archive = vec![0; 8];
    let mut idx = vec![0; 16];
    idx.extend_from_slice(&(5u32 * 18).to_le_bytes());
    idx.extend_from_slice(&[0; 4]);
    for (_, ekey, frame) in [model, texture, skin, root, encoding] {
        idx.extend_from_slice(&ekey[..9]);
        idx.push(0);
        idx.extend_from_slice(&((1u32 << 30) | archive.len() as u32).to_be_bytes());
        idx.extend_from_slice(&((frame.len() + 30) as u32).to_le_bytes());
        archive.extend_from_slice(&[0; 30]);
        archive.extend_from_slice(&frame);
    }
    fs::write(data.join("data.001"), archive).unwrap();
    fs::write(data.join("0000000001.idx"), b"obsolete").unwrap();
    fs::write(data.join("0000000002.idx"), idx).unwrap();
    base
}

#[test]
fn resolves_a_model_and_its_first_texture_from_local_archives() {
    let fixture = fixture();
    let result = inspect_model(&fixture.0, 101, "zhCN").unwrap();
    assert_eq!(result.model.file_data_id, 101);
    assert_eq!(result.model.byte_length, 252);
    assert_eq!(result.texture_file_data_id, Some(201));
    assert_eq!(result.texture.unwrap().byte_length, 21);
    assert!(result.texture_error.is_none());
}

#[test]
fn distinguishes_missing_file_corrupt_record_and_non_model() {
    let fixture = fixture();
    assert!(matches!(
        inspect_model(&fixture.0, 999, "enUS"),
        Err("casc_missing")
    ));
    assert!(matches!(
        inspect_model(&fixture.0, 201, "enUS"),
        Err("casc_not_model")
    ));
    let archive = fixture.0.join("Data/data/data.001");
    let mut data = fs::read(&archive).unwrap();
    data[8 + 30 + 36] ^= 1;
    fs::write(archive, data).unwrap();
    assert!(matches!(
        inspect_model(&fixture.0, 101, "enUS"),
        Err("casc_corrupt")
    ));
}

#[test]
fn reads_headerless_compressed_frames_and_reports_encrypted_frames() {
    let mut compressed = b"BLTE\0\0\0\0Z".to_vec();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(b"hello").unwrap();
    compressed.extend(encoder.finish().unwrap());
    assert_eq!(
        blte::decode(&compressed, md5::compute(&compressed).0).unwrap(),
        b"hello"
    );
    let encrypted = b"BLTE\0\0\0\0E";
    assert_eq!(
        blte::decode(encrypted, md5::compute(encrypted).0),
        Err("casc_encrypted")
    );
}

#[test]
fn preserves_model_when_the_referenced_texture_is_invalid() {
    let fixture = fixture();
    let archive = fixture.0.join("Data/data/data.001");
    let mut data = fs::read(&archive).unwrap();
    let texture_start = data
        .windows(4)
        .enumerate()
        .filter(|(_, span)| *span == b"BLTE")
        .nth(1)
        .unwrap()
        .0;
    data[texture_start + 9] ^= 1;
    fs::write(archive, data).unwrap();
    let model = inspect_model(&fixture.0, 101, "enUS").unwrap();
    assert!(model.texture.is_none());
    assert_eq!(model.texture_error, Some("casc_corrupt"));
}

#[test]
fn supports_tsfm_named_records_and_filters_game_locale() {
    let key = [0x42; 16];
    for header in [vec![1u32, 1], vec![24u32, 1, 1, 1, 0]] {
        let mut root = b"TSFM".to_vec();
        for word in header.into_iter().chain([1, 0, 0x2, 101]) {
            root.extend_from_slice(&word.to_le_bytes());
        }
        root.extend_from_slice(&key);
        root.extend_from_slice(&[0; 8]); // Name hash.
        assert_eq!(tables::root_key(&root, 101, 0x2), Ok(key));
        assert_eq!(tables::root_key(&root, 101, 0x40), Err("casc_missing"));
        root.pop();
        assert_eq!(tables::root_key(&root, 101, 0x2), Err("casc_corrupt"));
    }
}

#[test]
fn rejects_a_build_key_that_is_not_a_digest() {
    assert_eq!(
        build_key("Product|Active|Build Key\nwow|1|../../outside"),
        Err("invalid_manifest")
    );
}

fn sample_geometry() -> (Vec<u8>, Vec<u8>) {
    let mut md20 = vec![0; 72 + 3 * 48];
    md20[..4].copy_from_slice(b"MD20");
    let set = |data: &mut [u8], offset, value: u32| {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    set(&mut md20, 60, 3);
    set(&mut md20, 64, 72);
    set(&mut md20, 68, 1);
    for (v, coords) in md20[72..].chunks_exact_mut(48).zip([
        [-1.0_f32, 0.0, -1.0],
        [1.0, 0.0, -1.0],
        [0.0, 0.0, 1.0],
    ]) {
        for (i, axis) in coords.into_iter().enumerate() {
            set(v, i * 4, axis.to_bits());
        }
        set(v, 24, 1.0_f32.to_bits());
    }

    let mut model = b"MD21".to_vec();
    model.extend_from_slice(&(md20.len() as u32).to_le_bytes());
    model.extend(&md20);
    model.extend_from_slice(b"TXID");
    model.extend_from_slice(&8u32.to_le_bytes());
    model.extend_from_slice(&0u32.to_le_bytes());
    model.extend_from_slice(&201u32.to_le_bytes());
    model.extend_from_slice(b"SFID");
    model.extend_from_slice(&4u32.to_le_bytes());
    model.extend_from_slice(&202u32.to_le_bytes());

    let mut skin = vec![0; 48];
    skin[..4].copy_from_slice(b"SKIN");
    for (offset, value) in [(4, 3), (8, 48), (12, 3), (16, 54), (28, 1), (32, 60)] {
        set(&mut skin, offset, value);
    }
    for index in [2u16, 0, 1, 1, 2, 0] {
        skin.extend_from_slice(&index.to_le_bytes());
    }
    skin.extend_from_slice(&[0; 48]);
    skin[70..72].copy_from_slice(&3u16.to_le_bytes());
    (model, skin)
}

#[test]
fn packs_preview_from_archived_m2_and_primary_skin() {
    let fixture = fixture();
    let packet = preview_model(&fixture.0, 101, "zhCN").unwrap();
    assert_eq!(&packet[..4], b"WMP1");
    assert_eq!(le32(&packet, 4), Ok(3));
    assert_eq!(le32(&packet, 8), Ok(3));
    assert_eq!(packet.len(), 12 + 3 * 24 + 3 * 2);
    assert_eq!(f32::from_bits(le32(&packet, 16).unwrap()), -1.0);
    assert_eq!(f32::from_bits(le32(&packet, 20).unwrap()), -0.0);
    assert_eq!(f32::from_bits(le32(&packet, 56).unwrap()), -1.0);
    assert_eq!(&packet[84..], &[0, 0, 1, 0, 2, 0]);
}

#[test]
fn preview_rejects_nonfinite_vertices_and_out_of_range_skin_indices() {
    let (model, mut skin) = sample_geometry();
    skin[54..56].copy_from_slice(&3u16.to_le_bytes());
    assert_eq!(mesh::encode(&model, &skin), Err("casc_corrupt"));
    let (mut model, skin) = sample_geometry();
    model[80..84].copy_from_slice(&f32::NAN.to_le_bytes());
    assert_eq!(mesh::encode(&model, &skin), Err("casc_corrupt"));
    assert_eq!(
        mesh::skin_file_id(&model[..model.len() - 12]),
        Err("preview_no_skin")
    );
}

#[test]
fn preview_reports_missing_skin_without_breaking_asset_inspection() {
    let fixture = fixture();
    let path = fixture.0.join("Data/data/0000000002.idx");
    let mut index = fs::read(&path).unwrap();
    index.drain(24 + 2 * 18..24 + 3 * 18);
    index[16..20].copy_from_slice(&(4u32 * 18).to_le_bytes());
    fs::write(path, index).unwrap();
    assert!(inspect_model(&fixture.0, 101, "enUS").is_ok());
    assert_eq!(
        preview_model(&fixture.0, 101, "enUS"),
        Err("preview_skin_missing")
    );
}
