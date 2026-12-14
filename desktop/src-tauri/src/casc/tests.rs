use super::*;
use flate2::{write::ZlibEncoder, Compression};
use std::io::Write;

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

fn fixture() -> tempfile::TempDir {
    fixture_with_texture(b"BLP2synthetic-texture")
}

fn fixture_with_texture(texture: &[u8]) -> tempfile::TempDir {
    let base = tempfile::tempdir().unwrap();
    let data = base.path().join("Data/data");
    fs::create_dir_all(&data).unwrap();

    let (model, skin) = sample_geometry();
    let model = wrap(&model, true);
    let texture = wrap(texture, false);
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
        .path()
        .join("Data/config")
        .join(&build[..2])
        .join(&build[2..4]);
    fs::create_dir_all(&config_dir).unwrap();
    fs::write(config_dir.join(&build), config).unwrap();
    fs::write(base.path().join(".build.info"), format!("Product!STRING:0|Version!STRING:0|Active!DEC:1|Build Key!HEX:16\r\nwow|12.0.1.1|1|{build}\r\n")).unwrap();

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
    let result = inspect_model(fixture.path(), 101, "zhCN").unwrap();
    assert_eq!(result.model.file_data_id, 101);
    assert_eq!(result.model.byte_length, 252);
    assert_eq!(result.texture_file_data_id, Some(201));
    assert_eq!(result.texture.unwrap().byte_length, 21);
    assert!(result.texture_error.is_none());
}

#[test]
fn previews_a_local_blp_without_a_model_and_distinguishes_invalid_ids() {
    let blp = test_blp(2, 1, 3, 8, 0, &[0, 0, 255, 255, 255, 0, 0, 64]);
    let fixture = fixture_with_texture(&blp);
    assert_eq!(
        preview_texture(fixture.path(), 201, "zhCN").unwrap(),
        [2, 0, 0, 0, 1, 0, 0, 0, 255, 0, 0, 255, 0, 0, 255, 64]
    );
    assert_eq!(
        preview_texture(fixture.path(), 101, "enUS"),
        Err("casc_not_texture")
    );
    assert_eq!(
        preview_texture(fixture.path(), 999, "enUS"),
        Err("casc_missing")
    );
    assert_eq!(
        preview_texture(fixture.path(), 0, "enUS"),
        Err("casc_invalid_id")
    );
}

#[test]
fn distinguishes_missing_file_corrupt_record_and_non_model() {
    let fixture = fixture();
    assert!(matches!(
        inspect_model(fixture.path(), 999, "enUS"),
        Err("casc_missing")
    ));
    assert!(matches!(
        inspect_model(fixture.path(), 201, "enUS"),
        Err("casc_not_model")
    ));
    let archive = fixture.path().join("Data/data/data.001");
    let mut data = fs::read(&archive).unwrap();
    data[8 + 30 + 36] ^= 1;
    fs::write(archive, data).unwrap();
    assert!(matches!(
        inspect_model(fixture.path(), 101, "enUS"),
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
    let archive = fixture.path().join("Data/data/data.001");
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
    let model = inspect_model(fixture.path(), 101, "enUS").unwrap();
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
    let packet = preview_model(fixture.path(), 101, "zhCN").unwrap();
    assert_eq!(&packet[..4], b"WMP3");
    assert_eq!(le32(&packet, 4), Ok(3));
    assert_eq!(le32(&packet, 8), Ok(3));
    assert_eq!(packet.len(), 20 + 3 * 40 + 3 * 2 + 20);
    assert_eq!(f32::from_bits(le32(&packet, 24).unwrap()), -1.0);
    assert_eq!(f32::from_bits(le32(&packet, 28).unwrap()), -0.0);
    assert_eq!(f32::from_bits(le32(&packet, 64).unwrap()), -1.0);
    assert_eq!(&packet[140..146], &[0, 0, 1, 0, 2, 0]);
}

#[test]
fn preview_rejects_nonfinite_vertices_and_out_of_range_skin_indices() {
    let (model, mut skin) = sample_geometry();
    skin[54..56].copy_from_slice(&3u16.to_le_bytes());
    assert_eq!(
        mesh::encode(&model, &skin, |_| Err("casc_missing")),
        Err("casc_corrupt")
    );
    let (mut model, skin) = sample_geometry();
    model[80..84].copy_from_slice(&f32::NAN.to_le_bytes());
    assert_eq!(
        mesh::encode(&model, &skin, |_| Err("casc_missing")),
        Err("casc_corrupt")
    );
    assert_eq!(
        mesh::skin_file_id(&model[..model.len() - 12]),
        Err("preview_no_skin")
    );
}

#[test]
fn preview_reports_missing_skin_without_breaking_asset_inspection() {
    let fixture = fixture();
    let path = fixture.path().join("Data/data/0000000002.idx");
    let mut index = fs::read(&path).unwrap();
    index.drain(24 + 2 * 18..24 + 3 * 18);
    index[16..20].copy_from_slice(&(4u32 * 18).to_le_bytes());
    fs::write(path, index).unwrap();
    assert!(inspect_model(fixture.path(), 101, "enUS").is_ok());
    assert_eq!(
        preview_model(fixture.path(), 101, "enUS"),
        Err("preview_skin_missing")
    );
}

fn write_word(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn test_blp(width: u32, height: u32, encoding: u8, depth: u8, alpha: u8, mip: &[u8]) -> Vec<u8> {
    let offset = if encoding == 1 { 1172 } else { 148 };
    let mut out = vec![0; offset];
    out[..4].copy_from_slice(b"BLP2");
    for (pos, value) in [
        (4, 1),
        (12, width),
        (16, height),
        (20, offset as u32),
        (84, mip.len() as u32),
    ] {
        write_word(&mut out, pos, value);
    }
    out[8..11].copy_from_slice(&[encoding, depth, alpha]);
    out.extend_from_slice(mip);
    out
}

#[test]
fn decodes_palette_bgra_and_dxt_with_partial_blocks() {
    let mut palette = test_blp(2, 1, 1, 4, 0, &[0, 1, 0xf1]);
    palette[148..156].copy_from_slice(&[0, 0, 255, 0, 255, 0, 0, 0]);
    assert_eq!(
        blp::decode(&palette).unwrap().rgba,
        [255, 0, 0, 17, 0, 0, 255, 255]
    );
    let bgra = test_blp(1, 1, 3, 8, 0, &[6, 7, 8, 9]);
    assert_eq!(blp::decode(&bgra).unwrap().rgba, [8, 7, 6, 9]);
    let green = [0xe0, 0x07, 0, 0, 0, 0, 0, 0];
    let bc1 = test_blp(3, 2, 2, 0, 0, &green);
    assert_eq!(blp::decode(&bc1).unwrap().rgba, [0, 255, 0, 255].repeat(6));
    let bc2 = test_blp(1, 1, 2, 4, 1, &[&[0x88; 8][..], &green].concat());
    assert_eq!(blp::decode(&bc2).unwrap().rgba, [0, 255, 0, 136]);
    let bc3 = test_blp(
        1,
        1,
        2,
        8,
        7,
        &[&[0, 255, 0, 0, 0, 0, 0, 0][..], &green].concat(),
    );
    assert_eq!(blp::decode(&bc3).unwrap().rgba, [0, 255, 0, 0]);
    assert!(matches!(
        blp::decode(&bc1[..bc1.len() - 1]),
        Err("casc_corrupt")
    ));

    let mut mips = test_blp(2048, 2048, 2, 0, 0, &[]);
    write_word(&mut mips, 24, 148);
    write_word(&mut mips, 88, 8);
    mips.extend_from_slice(&green);
    // The first eligible level has an undersized payload, not a valid 1024-square mip.
    assert!(matches!(blp::decode(&mips), Err("casc_corrupt")));
}

fn sample_textured_geometry() -> (Vec<u8>, Vec<u8>) {
    let mut header = vec![0; 144 + 6 * 48 + 32 + 8 + 4 + 4];
    header[..4].copy_from_slice(b"MD20");
    let texture = 144 + 6 * 48;
    let material = texture + 32;
    let combo = material + 8;
    let uv = combo + 4;
    for (pos, value) in [
        (60, 6),
        (64, 144),
        (68, 1),
        (80, 2),
        (84, texture),
        (112, 2),
        (116, material),
        (128, 2),
        (132, combo),
        (136, 2),
        (140, uv),
    ] {
        write_word(&mut header, pos, value as u32);
    }
    write_word(&mut header, texture + 4, 1); // repeat U
    write_word(&mut header, material, 1); // unlit, opaque
    write_word(&mut header, material + 4, 0x10001); // unlit, alpha-key
    header[combo..combo + 4].copy_from_slice(&[1, 0, 0, 0]);
    header[uv..uv + 4].copy_from_slice(&[0, 0, 1, 0]);
    for (i, (x, z)) in [
        (-2.0_f32, -1.0_f32),
        (0.0, -1.0),
        (-1.0, 1.0),
        (0.0, -1.0),
        (2.0, -1.0),
        (1.0, 1.0),
    ]
    .into_iter()
    .enumerate()
    {
        let p = 144 + i * 48;
        write_word(&mut header, p, x.to_bits());
        write_word(&mut header, p + 8, z.to_bits());
        write_word(&mut header, p + 24, 1.0_f32.to_bits());
        write_word(&mut header, p + 32, 0.25_f32.to_bits());
        write_word(&mut header, p + 40, 0.75_f32.to_bits());
    }
    let mut model = b"MD21".to_vec();
    model.extend_from_slice(&(header.len() as u32).to_le_bytes());
    model.extend(header);
    model.extend_from_slice(b"TXID");
    model.extend_from_slice(&8u32.to_le_bytes());
    model.extend_from_slice(&301u32.to_le_bytes());
    model.extend_from_slice(&302u32.to_le_bytes());

    let mut skin = vec![0; 48 + 12 + 12 + 96 + 48];
    skin[..4].copy_from_slice(b"SKIN");
    for (pos, value) in [
        (4, 6),
        (8, 48),
        (12, 6),
        (16, 60),
        (28, 2),
        (32, 72),
        (36, 2),
        (40, 168),
    ] {
        write_word(&mut skin, pos, value);
    }
    for i in 0..6 {
        skin[48 + i * 2..50 + i * 2].copy_from_slice(&(i as u16).to_le_bytes());
        skin[60 + i * 2..62 + i * 2].copy_from_slice(&(i as u16).to_le_bytes());
    }
    skin[72..74].copy_from_slice(&101u16.to_le_bytes());
    skin[120..122].copy_from_slice(&202u16.to_le_bytes());
    skin[82] = 3;
    skin[128] = 3;
    skin[130] = 3;
    for i in 0..2 {
        let start = 168 + i * 24;
        skin[start + 4] = i as u8;
        skin[start + 10] = i as u8;
        skin[start + 14] = 1;
        skin[start + 16] = i as u8;
        skin[start + 18] = i as u8;
    }
    (model, skin)
}

fn textured_packet(missing: bool) -> Vec<u8> {
    let (model, skin) = sample_textured_geometry();
    mesh::encode(&model, &skin, |id| match id {
        301 if !missing => Ok(test_blp(1, 1, 3, 0, 0, &[0, 0, 255, 255])),
        302 => Ok(test_blp(1, 1, 3, 0, 0, &[255, 0, 0, 255])),
        _ => Err("casc_missing"),
    })
    .unwrap()
}

#[test]
fn binds_distinct_submesh_textures_and_falls_back_for_missing_material() {
    let packet = textured_packet(false);
    let group = 20 + 6 * 40 + 6 * 2;
    assert_eq!(le32(&packet, 12), Ok(2));
    assert_eq!(le32(&packet, 16), Ok(2));
    assert_eq!(le32(&packet, group + 8), Ok(0)); // slot 302 goes to section 0.
    assert_eq!(le32(&packet, group + 12), Ok(8)); // opaque and unlit.
    assert_eq!(le32(&packet, group + 16), Ok(101));
    assert_eq!(le32(&packet, group + 28), Ok(1)); // slot 301 goes to section 1.
    assert_eq!(le32(&packet, group + 32), Ok(29)); // repeat U, cutout, unlit, UV1.
    assert_eq!(le32(&packet, group + 36), Ok(202));
    assert_eq!(&packet[group + 48..group + 52], [0, 0, 255, 255]);
    assert_eq!(&packet[group + 60..group + 64], [255, 0, 0, 255]);
    let fallback = textured_packet(true);
    assert_eq!(le32(&fallback, 16), Ok(1));
    assert_eq!(le32(&fallback, group + 28), Ok(u32::MAX));
}

#[test]
fn checks_a_page_of_ids_and_distinguishes_missing_index_and_missing_root() {
    let fixture = fixture();
    let index = fixture.path().join("Data/data/0000000002.idx");
    let mut raw = fs::read(&index).unwrap();
    raw.drain(24 + 18..24 + 2 * 18); // Texture stays in Root and Encoding, but isn't indexed.
    raw[16..20].copy_from_slice(&(4u32 * 18).to_le_bytes());
    fs::write(index, raw).unwrap();
    let ids = [101, 201, 999, 101];
    let statuses = check_model_availability(fixture.path(), &ids, "zhCN").unwrap();
    assert_eq!(
        statuses
            .iter()
            .map(|item| item.file_data_id)
            .collect::<Vec<_>>(),
        ids
    );
    assert_eq!(
        statuses.iter().map(|item| item.status).collect::<Vec<_>>(),
        [
            AvailabilityStatus::Indexed,
            AvailabilityStatus::NotLocal,
            AvailabilityStatus::NotInRoot,
            AvailabilityStatus::Indexed
        ],
    );
}

#[test]
fn an_index_hit_does_not_decode_or_guarantee_valid_model_bytes() {
    let fixture = fixture();
    let archive = fixture.path().join("Data/data/data.001");
    let mut raw = fs::read(&archive).unwrap();
    raw[8 + 30] ^= 1;
    fs::write(archive, raw).unwrap();
    assert_eq!(
        check_model_availability(fixture.path(), &[101], "enUS").unwrap()[0].status,
        AvailabilityStatus::Indexed
    );
    assert!(matches!(
        inspect_model(fixture.path(), 101, "enUS"),
        Err("casc_corrupt")
    ));

    let index = fixture.path().join("Data/data/0000000002.idx");
    let mut raw = fs::read(&index).unwrap();
    raw[24 + 14..24 + 18].copy_from_slice(&u32::MAX.to_le_bytes());
    fs::write(index, raw).unwrap();
    assert_eq!(
        check_model_availability(fixture.path(), &[101], "enUS").unwrap()[0].status,
        AvailabilityStatus::NotLocal
    );
}

#[test]
fn local_status_checks_are_bounded_before_opening_an_installation() {
    let absent = Path::new("not-an-install");
    assert!(matches!(
        check_model_availability(absent, &[1; 51], "enUS"),
        Err("casc_limit")
    ));
    assert!(matches!(
        check_model_availability(absent, &[0], "enUS"),
        Err("casc_invalid_id")
    ));
    assert!(check_model_availability(absent, &[], "enUS")
        .unwrap()
        .is_empty());
}
