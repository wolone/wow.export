//! Bounded WDBC records and install manifest metadata.
use crate::{
    model::{invalid, u32_at},
    terrain_scene::csv_field,
};
use std::io::{self, Write};

pub struct Dbc<'a> {
    pub record_count: usize,
    pub field_count: usize,
    pub record_size: usize,
    records: &'a [u8],
    strings: &'a [u8],
}
impl<'a> Dbc<'a> {
    pub fn parse(bytes: &'a [u8]) -> io::Result<Self> {
        if bytes.get(..4) != Some(b"WDBC") || bytes.len() < 20 {
            return Err(invalid("invalid WDBC header"));
        }
        let count = u32_at(bytes, 4) as usize;
        let fields = u32_at(bytes, 8) as usize;
        let record_size = u32_at(bytes, 12) as usize;
        let string_size = u32_at(bytes, 16) as usize;
        if count > 4_000_000
            || fields == 0
            || fields > 1024
            || record_size == 0
            || record_size > 65536
        {
            return Err(invalid("invalid WDBC dimensions"));
        }
        let end = count
            .checked_mul(record_size)
            .and_then(|v| v.checked_add(20))
            .ok_or_else(|| invalid("WDBC records overflow"))?;
        let string_end = end
            .checked_add(string_size)
            .ok_or_else(|| invalid("WDBC strings overflow"))?;
        if string_end != bytes.len() {
            return Err(invalid("WDBC size mismatch"));
        }
        Ok(Self {
            record_count: count,
            field_count: fields,
            record_size,
            records: &bytes[20..end],
            strings: &bytes[end..],
        })
    }

    pub fn record(&self, index: usize) -> io::Result<&[u8]> {
        let offset = index
            .checked_mul(self.record_size)
            .ok_or_else(|| invalid("WDBC index overflow"))?;
        self.records
            .get(
                offset
                    ..offset
                        .checked_add(self.record_size)
                        .ok_or_else(|| invalid("WDBC index overflow"))?,
            )
            .ok_or_else(|| invalid("WDBC record outside table"))
    }

    pub fn string(&self, offset: usize) -> io::Result<&str> {
        let tail = self
            .strings
            .get(offset..)
            .ok_or_else(|| invalid("WDBC string offset outside table"))?;
        let end = tail
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| invalid("unterminated WDBC string"))?;
        std::str::from_utf8(&tail[..end]).map_err(io::Error::other)
    }

    /// No schema is inferred: 32-bit words are exported explicitly as raw values.
    pub fn raw_words(&self, index: usize) -> io::Result<Vec<u32>> {
        if self.record_size != self.field_count * 4 {
            return Err(invalid("WDBC raw word view requires 4 bytes per field"));
        }
        Ok(self
            .record(index)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| u32::from_le_bytes(*v))
            .collect())
    }

    pub fn write_csv(&self, mut output: impl Write) -> io::Result<()> {
        if self.record_size != self.field_count * 4 {
            return Err(invalid(
                "WDBC raw CSV requires a schema for non-word records",
            ));
        }
        writeln!(
            output,
            "{}",
            (0..self.field_count)
                .map(|i| format!("Raw_{i}"))
                .collect::<Vec<_>>()
                .join(";")
        )?;
        for i in 0..self.record_count {
            writeln!(
                output,
                "{}",
                self.raw_words(i)?
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(";")
            )?;
        }
        Ok(())
    }
}

pub struct InstallFile<'a> {
    pub name: &'a str,
    pub content_key: &'a [u8],
    pub size: u32,
}
pub struct InstallTag<'a> {
    pub name: &'a str,
    pub kind: u16,
    pub mask: &'a [u8],
}
pub struct InstallManifest<'a> {
    pub files: Vec<InstallFile<'a>>,
    pub tags: Vec<InstallTag<'a>>,
}
impl<'a> InstallManifest<'a> {
    pub fn parse(bytes: &'a [u8]) -> io::Result<Self> {
        if bytes.get(..2) != Some(b"IN") || bytes.len() < 10 || bytes[2] != 1 || bytes[3] != 16 {
            return Err(invalid("unsupported install manifest header"));
        }
        let tags = u16::from_be_bytes(bytes[4..6].try_into().unwrap()) as usize;
        let count = u32::from_be_bytes(bytes[6..10].try_into().unwrap()) as usize;
        if tags > 1024 || count > 2_000_000 {
            return Err(invalid("install manifest count limit exceeded"));
        }
        let mask_size = count.div_ceil(8);
        let mut remaining = &bytes[10..];
        let mut tag_list = Vec::with_capacity(tags);
        for _ in 0..tags {
            let name = take_name(&mut remaining)?;
            let kind = u16::from_be_bytes(take(&mut remaining, 2)?.try_into().unwrap());
            let mask = take(&mut remaining, mask_size)?;
            tag_list.push(InstallTag { name, kind, mask });
        }
        if count > remaining.len() / 21 {
            return Err(invalid("install manifest file count exceeds data"));
        }
        let mut files = Vec::with_capacity(count);
        for _ in 0..count {
            let name = take_name(&mut remaining)?;
            let content_key = take(&mut remaining, 16)?;
            let size = u32::from_be_bytes(take(&mut remaining, 4)?.try_into().unwrap());
            files.push(InstallFile {
                name,
                content_key,
                size,
            });
        }
        if !remaining.is_empty() {
            return Err(invalid("unexpected install manifest tail"));
        }
        Ok(Self {
            files,
            tags: tag_list,
        })
    }
    pub fn tags_for(&self, index: usize) -> impl Iterator<Item = &str> {
        self.tags
            .iter()
            .filter(move |tag| {
                index < self.files.len() && tag.mask[index / 8] & (1 << (7 - index % 8)) != 0
            })
            .map(|tag| tag.name)
    }
    pub fn write_csv(&self, mut output: impl Write) -> io::Result<()> {
        writeln!(output, "Name;ContentKey;Size;Tags")?;
        for (i, file) in self.files.iter().enumerate() {
            let hash = file
                .content_key
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect::<String>();
            let tags = self.tags_for(i).collect::<Vec<_>>().join(",");
            writeln!(
                output,
                "{};{};{};{}",
                csv_field(file.name),
                hash,
                file.size,
                csv_field(&tags)
            )?;
        }
        Ok(())
    }
}

fn take<'a>(data: &mut &'a [u8], length: usize) -> io::Result<&'a [u8]> {
    let (value, tail) = data
        .split_at_checked(length)
        .ok_or_else(|| invalid("truncated install manifest"))?;
    *data = tail;
    Ok(value)
}
fn take_name<'a>(data: &mut &'a [u8]) -> io::Result<&'a str> {
    let size = data
        .iter()
        .take(4097)
        .position(|&b| b == 0)
        .ok_or_else(|| invalid("invalid install manifest name"))?;
    let name = take(data, size + 1)?;
    std::str::from_utf8(&name[..size]).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dbc_records_and_string_table_are_bounded() {
        let mut bytes = b"WDBC".to_vec();
        for n in [2u32, 2, 8, 4, 1, 1, 2, 0] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(b"\0hi\0");
        let db = Dbc::parse(&bytes).unwrap();
        assert_eq!(db.raw_words(0).unwrap(), [1, 1]);
        assert_eq!(db.string(1).unwrap(), "hi");
        assert!(db.record(2).is_err());
        assert!(db.string(4).is_err());
        let mut csv = Vec::new();
        db.write_csv(&mut csv).unwrap();
        assert_eq!(csv, b"Raw_0;Raw_1\n1;1\n2;0\n");
        assert!(Dbc::parse(&bytes[..bytes.len() - 1]).is_err());
    }
    #[test]
    fn install_tags_use_most_significant_bit_first() {
        let mut bytes = b"IN\x01\x10\0\x01\0\0\0\x02".to_vec();
        bytes.extend(b"windows\0\0\x01\x80");
        for name in [b"one;file\0".as_slice(), b"two\0"] {
            bytes.extend(name);
            bytes.extend([2; 16]);
            bytes.extend(9u32.to_be_bytes());
        }
        let manifest = InstallManifest::parse(&bytes).unwrap();
        assert_eq!(manifest.tags_for(0).collect::<Vec<_>>(), ["windows"]);
        assert_eq!(manifest.tags_for(1).count(), 0);
        let mut csv = Vec::new();
        manifest.write_csv(&mut csv).unwrap();
        assert!(
            String::from_utf8(csv)
                .unwrap()
                .contains("\"one;file\";0202")
        );
        assert!(InstallManifest::parse(&bytes[..bytes.len() - 1]).is_err());
    }
}
