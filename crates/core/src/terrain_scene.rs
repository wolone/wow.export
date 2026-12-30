//! ADT split object placements and the legacy semicolon CSV contract.
use crate::model::{chunks, float, get, invalid, required, u16_at, u32_at};
use std::io::{self, Write};

pub const PLACEMENT_HEADER: &str = "ModelFile;PositionX;PositionY;PositionZ;RotationX;RotationY;RotationZ;RotationW;ScaleFactor;ModelId;Type;FileDataID;DoodadSetIndexes;DoodadSetNames";

pub struct Placement {
    pub id: u32,
    pub name: Option<String>,
    pub unique_id: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: f32,
    pub wmo: bool,
    pub doodad_sets: Vec<u16>,
}

pub fn placements(bytes: &[u8]) -> io::Result<Vec<Placement>> {
    let entries = chunks(bytes)?;
    if required(&entries, b"REVM")? != 18u32.to_le_bytes() {
        return Err(invalid("unsupported ADT object version"));
    }
    let (sets, tail) = get(&entries, b"SDWM").unwrap_or_default().as_chunks::<2>();
    if !tail.is_empty() {
        return Err(invalid("invalid ADT doodad sets"));
    }
    let sets: Vec<_> = sets.iter().map(|s| u16::from_le_bytes(*s)).collect();
    let mut out = Vec::new();
    for (wmo, tag, names_tag, offsets_tag, stride) in [
        (false, b"FDDM", b"XDMM", b"DIMM", 36usize),
        (true, b"FDOM", b"OMWM", b"DIWM", 64),
    ] {
        let data = get(&entries, tag).unwrap_or_default();
        if !data.len().is_multiple_of(stride) || data.len() / stride > 100_000 {
            return Err(invalid("invalid ADT placement table"));
        }
        let names = get(&entries, names_tag);
        let offsets = get(&entries, offsets_tag).unwrap_or_default();
        for row in data.chunks_exact(stride) {
            let index = u32_at(row, 0);
            let name = if let Some(names) = names {
                let offset = (index as usize)
                    .checked_mul(4)
                    .and_then(|i| offsets.get(i..i + 4))
                    .ok_or_else(|| invalid("invalid placement name index"))?;
                let text = names
                    .get(u32_at(offset, 0) as usize..)
                    .ok_or_else(|| invalid("invalid placement name offset"))?;
                let end = text
                    .iter()
                    .position(|&b| b == 0)
                    .ok_or_else(|| invalid("unterminated placement name"))?;
                Some(
                    std::str::from_utf8(&text[..end])
                        .map_err(io::Error::other)?
                        .to_string(),
                )
            } else {
                None
            };
            let vector = |offset| {
                Ok::<_, io::Error>([
                    float(row, offset)?,
                    float(row, offset + 4)?,
                    float(row, offset + 8)?,
                ])
            };
            let doodad_sets = if wmo {
                if u16_at(row, 56) & 0x80 != 0 {
                    sets.clone()
                } else {
                    vec![u16_at(row, 58)]
                }
            } else {
                vec![0]
            };
            out.push(Placement {
                id: if name.is_some() { 0 } else { index },
                name,
                unique_id: u32_at(row, 4),
                position: vector(8)?,
                rotation: vector(20)?,
                scale: f32::from(u16_at(row, if wmo { 62 } else { 32 })) / 1024.,
                wmo,
                doodad_sets,
            });
        }
    }
    Ok(out)
}

pub(crate) fn csv_field(value: &str) -> String {
    if value.contains([';', '"', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Rows represent only successfully exported children, using relative paths.
pub fn write_placements<'a>(
    rows: impl IntoIterator<Item = (&'a Placement, &'a str, &'a str)>,
    mut output: impl Write,
) -> io::Result<()> {
    writeln!(output, "{PLACEMENT_HEADER}")?;
    for (p, path, set_names) in rows {
        let mut fields = vec![csv_field(path)];
        fields.extend(
            p.position
                .iter()
                .chain(&p.rotation)
                .map(ToString::to_string),
        );
        fields.extend([
            if p.wmo { "0".into() } else { String::new() },
            p.scale.to_string(),
            p.unique_id.to_string(),
            if p.wmo { "wmo".into() } else { "m2".into() },
            p.id.to_string(),
            p.doodad_sets
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(","),
            csv_field(set_names),
        ]);
        writeln!(output, "{}", fields.join(";"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn chunk(tag: &[u8; 4], data: &[u8], out: &mut Vec<u8>) {
        out.extend(tag);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
    }
    #[test]
    fn modern_placements_keep_legacy_csv_delimiter_and_sets() {
        let mut data = Vec::new();
        chunk(b"REVM", &18u32.to_le_bytes(), &mut data);
        let mut m2 = [0; 36];
        m2[..4].copy_from_slice(&42u32.to_le_bytes());
        m2[32..34].copy_from_slice(&1024u16.to_le_bytes());
        chunk(b"FDDM", &m2, &mut data);
        let mut wmo = [0; 64];
        wmo[..4].copy_from_slice(&43u32.to_le_bytes());
        wmo[56] = 0x80;
        wmo[62..64].copy_from_slice(&512u16.to_le_bytes());
        wmo[8..12].copy_from_slice(&3.5f32.to_le_bytes());
        chunk(b"FDOM", &wmo, &mut data);
        chunk(b"SDWM", &[1, 0, 3, 0], &mut data);
        let placements = placements(&data).unwrap();
        let mut csv = Vec::new();
        write_placements(
            [
                (&placements[0], "models/file_42.obj", ""),
                (&placements[1], "models/a;b.obj", "a,b"),
            ],
            &mut csv,
        )
        .unwrap();
        let csv = String::from_utf8(csv).unwrap();
        assert_eq!(
            csv,
            format!(
                "{PLACEMENT_HEADER}\nmodels/file_42.obj;0;0;0;0;0;0;;1;0;m2;42;0;\n\"models/a;b.obj\";3.5;0;0;0;0;0;0;0.5;0;wmo;43;1,3;a,b\n"
            )
        );
    }
}
