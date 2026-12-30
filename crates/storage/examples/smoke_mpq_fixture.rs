//! Generate a tiny, entirely synthetic legacy installation for GPUI smoke.
use std::{io, path::PathBuf};
use wow_mpq::ArchiveBuilder;

fn put(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
fn pair(data: &mut Vec<u8>, header: usize, bytes: &[u8], count: u32) {
    let offset = data.len() as u32;
    put(data, header, count);
    put(data, header + 4, offset);
    data.extend(bytes);
}
fn chunk(tag: &[u8; 4], body: &[u8], out: &mut Vec<u8>) {
    out.extend(tag);
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
}
fn geometry() -> [Vec<u8>; 5] {
    let mut m2 = vec![0; 160];
    m2[..4].copy_from_slice(b"MD20");
    put(&mut m2, 4, 264);
    put(&mut m2, 68, 1);
    let mut vertices = [0; 144];
    put(&mut vertices, 48, 1f32.to_bits());
    put(&mut vertices, 100, 1f32.to_bits());
    pair(&mut m2, 60, &vertices, 3);
    let name = b"synthetic\\wood.blp\0";
    let pos = m2.len() as u32;
    m2.extend(name);
    let mut texture = [0; 16];
    put(&mut texture, 8, name.len() as u32);
    put(&mut texture, 12, pos);
    pair(&mut m2, 80, &texture, 1);
    pair(&mut m2, 112, &[0; 4], 1);
    pair(&mut m2, 128, &[0; 2], 1);
    let mut skin = vec![0; 48];
    skin[..4].copy_from_slice(b"SKIN");
    pair(&mut skin, 4, &[0, 0, 1, 0, 2, 0], 3);
    pair(&mut skin, 12, &[0, 0, 1, 0, 2, 0], 3);
    let mut sub = [0; 48];
    sub[10] = 3;
    pair(&mut skin, 28, &sub, 1);
    let mut unit = [0; 24];
    unit[14] = 1;
    pair(&mut skin, 36, &unit, 1);
    let mut wmo = Vec::new();
    chunk(b"REVM", &17u32.to_le_bytes(), &mut wmo);
    let mut header = [0; 64];
    put(&mut header, 0, 1);
    put(&mut header, 4, 1);
    chunk(b"DHOM", &header, &mut wmo);
    chunk(b"XTOM", name, &mut wmo);
    chunk(b"TMOM", &[0; 64], &mut wmo);
    let mut group = Vec::new();
    chunk(b"REVM", &17u32.to_le_bytes(), &mut group);
    let mut body = vec![0; 68];
    let mut positions = [0; 36];
    put(&mut positions, 12, 1f32.to_bits());
    put(&mut positions, 28, 1f32.to_bits());
    chunk(b"TVOM", &positions, &mut body);
    chunk(b"RNOM", &[0; 36], &mut body);
    chunk(b"VTOM", &[0; 24], &mut body);
    chunk(b"IVOM", &[0, 0, 1, 0, 2, 0], &mut body);
    let mut batch = [0; 24];
    batch[16] = 3;
    chunk(b"ABOM", &batch, &mut body);
    chunk(b"PGOM", &body, &mut group);
    let mut blp = vec![0; 148];
    blp[..4].copy_from_slice(b"BLP2");
    put(&mut blp, 4, 1);
    blp[8] = 3;
    blp[9] = 8;
    put(&mut blp, 12, 1);
    put(&mut blp, 16, 1);
    put(&mut blp, 20, 148);
    put(&mut blp, 84, 4);
    blp.extend([10, 20, 230, 255]);
    [m2, skin, wmo, group, blp]
}
fn other_models() -> [Vec<u8>; 2] {
    let mut m3 = Vec::new();
    let mut inner = Vec::new();
    let mut chunk16 = |tag: &[u8; 4], format: [u8; 4], b: u32, data: &[u8]| {
        inner.extend(tag);
        inner.extend((data.len() as u32).to_le_bytes());
        inner.extend(format);
        inner.extend(b.to_le_bytes());
        inner.extend(data);
    };
    let mut vertices = [0; 36];
    put(&mut vertices, 12, 1f32.to_bits());
    put(&mut vertices, 28, 1f32.to_bits());
    chunk16(b"VPOS", *b"3F32", 0, &vertices);
    chunk16(b"VNML", *b"3F32", 0, &[0; 36]);
    chunk16(b"VUV0", *b"2F32", 0, &[0; 24]);
    chunk16(b"VINX", *b"1U16", 0, &[0, 0, 1, 0, 2, 0]);
    let mut geo = [0; 36];
    geo[16] = 3;
    chunk16(b"VGEO", 1u32.to_le_bytes(), 0, &geo);
    chunk16(b"LODS", [0; 4], 1, &[0; 8]);
    m3.extend(b"MES3");
    m3.extend((inner.len() as u32).to_le_bytes());
    m3.extend([0; 8]);
    m3.extend(inner);
    let mut mdx = b"MDLX".to_vec();
    chunk(b"VERS", &1300u32.to_le_bytes(), &mut mdx);
    let mut geos = 1u32.to_le_bytes().to_vec();
    geos.extend([0; 4]);
    {
        let mut arr = |tag: &[u8; 4], count: u32, data: &[u8]| {
            geos.extend(tag);
            geos.extend(count.to_le_bytes());
            geos.extend(data);
        };
        arr(b"VRTX", 3, &vertices);
        arr(b"NRMS", 3, &[0; 36]);
        arr(b"UVAS", 1, &[0; 24]);
        arr(b"PTYP", 1, &[4]);
        arr(b"PCNT", 1, &3u32.to_le_bytes());
        arr(b"PVTX", 3, &[0, 0, 1, 0, 2, 0]);
        for tag in [b"GNDX", b"MTGC", b"MATS", b"BIDX", b"BWGT"] {
            arr(tag, 0, &[])
        }
    }
    geos.extend([0; 44]);
    chunk(b"GEOS", &geos, &mut mdx);
    [m3, mdx]
}
fn wdc_fixture() -> Vec<u8> {
    let mut bytes = vec![0; 4 + 68 + 40 + 12 + 3 * 24];
    bytes[..4].copy_from_slice(b"WDC3");
    for (i, n) in [
        (4, 1),
        (8, 3),
        (12, 12),
        (24, 0x1234),
        (44, 3),
        (56, 72),
        (68, 1),
    ] {
        put(&mut bytes, i, n);
    }
    let section = 72;
    let start = bytes.len() as u32;
    for (i, n) in [(8, start), (12, 1), (16, 5), (24, 4), (28, 20)] {
        put(&mut bytes, section + i, n);
    }
    for i in 0..3 {
        put(
            &mut bytes,
            section + 40 + 12 + i * 24,
            (32u32 << 16) | (i * 32) as u32,
        );
    }
    bytes.extend(12u32.to_le_bytes());
    bytes.extend(2.5f32.to_bits().to_le_bytes());
    bytes.extend((-3i32).to_le_bytes());
    bytes.extend(b"a;b\0\0");
    bytes.extend(42u32.to_le_bytes());
    for n in [1u32, 0, 0, 77, 0] {
        bytes.extend(n.to_le_bytes());
    }
    bytes
}
fn sparse_fixture() -> Vec<u8> {
    let start = 4 + 68 + 40 + 8 + 48;
    let mut bytes = vec![0; start];
    bytes[..4].copy_from_slice(b"WDC3");
    for (at, n) in [
        (4, 2),
        (8, 2),
        (24, 0x2222),
        (40, 1),
        (44, 2),
        (56, 48),
        (68, 1),
        (80, start as u32),
        (84, 2),
        (96, 8),
        (104, 2),
    ] {
        put(&mut bytes, at, n);
    }
    bytes.extend(b"short\0");
    bytes.extend((-7i32).to_le_bytes());
    let second = bytes.len();
    bytes.extend(b"longer;name\0");
    bytes.extend(99i32.to_le_bytes());
    let end = bytes.len();
    put(&mut bytes, 92, end as u32);
    bytes.extend(7u32.to_le_bytes());
    bytes.extend(9u32.to_le_bytes());
    for (at, size) in [(start, second - start), (second, end - second)] {
        bytes.extend((at as u32).to_le_bytes());
        bytes.extend((size as u16).to_le_bytes());
    }
    bytes.extend(7u32.to_le_bytes());
    bytes.extend(9u32.to_le_bytes());
    bytes
}
fn main() -> io::Result<()> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or_else(|| io::Error::other("pass a new output directory"))?,
    );
    std::fs::create_dir(&dir)?;
    std::fs::write(
        dir.join("wdc.dbd"),
        "COLUMNS\nint ID\nstring Name\nfloat Value\nint Count\nint Parent\n\nLAYOUT 00001234\n$id,noninline$ID<u32>\nName\nValue\nCount<32>\n$noninline,relation$Parent<u32>\n",
    )?;
    std::fs::write(
        dir.join("data.dbd"),
        "COLUMNS\nint First\nint Second\n\nBUILD 3.3.5.12340\nFirst<u32>\nSecond<u32>\n",
    )?;
    std::fs::write(
        dir.join("sparse.dbd"),
        "COLUMNS\nint ID\nstring Name\nint Number\n\nLAYOUT 00002222\n$id,noninline$ID<u32>\nName\nNumber<32>\n",
    )?;
    let mut dbc = b"WDBC".to_vec();
    for value in [1u32, 2, 8, 1, 1, 2] {
        dbc.extend(value.to_le_bytes());
    }
    dbc.push(0);
    let mut manifest = b"IN\x01\x10\0\0\0\0\0\x01synthetic/file\0".to_vec();
    manifest.extend([0; 16]);
    manifest.extend(42u32.to_be_bytes());
    let [m2, skin, wmo, group, blp] = geometry();
    let [m3, mdx] = other_models();
    ArchiveBuilder::new()
        .add_file_data(b"old text".to_vec(), "Synthetic\\Asset.txt")
        .add_file_data(dbc, "synthetic\\data.dbc")
        .add_file_data(manifest, "synthetic\\install.bin")
        .add_file_data(m2, "synthetic\\model.m2")
        .add_file_data(skin, "synthetic\\model00.skin")
        .add_file_data(blp, "synthetic\\wood.blp")
        .add_file_data(wmo, "synthetic\\world.wmo")
        .add_file_data(group, "synthetic\\world_000.wmo")
        .add_file_data(m3, "synthetic\\zz_m3.m3")
        .add_file_data(mdx, "synthetic\\zz_mdx.mdx")
        .add_file_data(wdc_fixture(), "synthetic\\zz_wdc.db2")
        .add_file_data(sparse_fixture(), "synthetic\\zzz_sparse.db2")
        .build(dir.join("base.mpq"))
        .map_err(io::Error::other)?;
    ArchiveBuilder::new()
        .add_file_data(b"synthetic patch text".to_vec(), "synthetic\\asset.txt")
        .build(dir.join("patch.mpq"))
        .map_err(io::Error::other)?;
    Ok(())
}
