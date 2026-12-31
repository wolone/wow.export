//! Schema-oriented DB2 access, shared by preview, CSV and lookup caches.
use super::{Compression, Section, Wdc, bits, invalid};
use crate::{
    dbd::{Field, Kind, Schema},
    terrain_scene::csv_field,
};
use std::{
    collections::BTreeMap,
    io::{self, Write},
};

fn numeric(raw: u64, field: &Field) -> io::Result<String> {
    let width = field.width * 8;
    if matches!(field.kind, Kind::Float) {
        return Ok(f32::from_bits(raw as u32).to_string());
    }
    if !matches!(field.kind, Kind::Int) {
        return Err(invalid("compressed WDC strings unsupported"));
    }
    Ok(if field.signed {
        (((raw << (64 - width)) as i64) >> (64 - width)).to_string()
    } else if width == 64 {
        raw.to_string()
    } else {
        (raw & ((1u64 << width) - 1)).to_string()
    })
}

impl Wdc<'_> {
    fn record<'b>(&self, section: &'b Section<'_>, index: usize) -> &'b [u8] {
        let (start, size) = if self.sparse {
            section.offsets[index]
        } else {
            (index * self.record_size, self.record_size)
        };
        &section.records[start..start + size]
    }
    fn sparse_record(
        &self,
        s: &Section,
        index: usize,
        mut record: &[u8],
        output_id: u32,
        schema: &Schema,
    ) -> io::Result<Vec<String>> {
        let mut values = Vec::with_capacity(schema.fields.len());
        let mut fields = 0;
        for field in &schema.fields {
            if field.non_inline {
                if field.is_id {
                    values.push(output_id.to_string());
                } else if field.relation {
                    values.push(s.relations.get(&index).copied().unwrap_or(0).to_string());
                } else {
                    return Err(invalid("Unsupported sparse non-inline column"));
                }
                continue;
            }
            fields += 1;
            let mut row = Vec::with_capacity(field.count);
            for _ in 0..field.count {
                let value = if matches!(field.kind, Kind::String | Kind::Localized) {
                    let end = record
                        .iter()
                        .position(|&b| b == 0)
                        .ok_or_else(|| invalid("Unterminated sparse string"))?;
                    let name = std::str::from_utf8(super::take(&mut record, end + 1)?)
                        .map_err(io::Error::other)?;
                    name[..end].to_owned()
                } else {
                    let width = if matches!(field.kind, Kind::Float) {
                        4
                    } else {
                        field.width
                    };
                    let raw = super::take(&mut record, width)?;
                    let mut number = [0; 8];
                    number[..width].copy_from_slice(raw);
                    numeric(u64::from_le_bytes(number), field)?
                };
                row.push(value);
            }
            values.push(if field.is_id {
                output_id.to_string()
            } else {
                row.join(",")
            });
        }
        if fields != self.fields.len() || !record.is_empty() {
            return Err(invalid("Sparse DBD layout does not match variable record"));
        }
        Ok(values)
    }
    fn string(
        &self,
        section: &Section,
        index: usize,
        field_offset: usize,
        offset: u64,
    ) -> io::Result<&str> {
        if offset == 0 {
            return Ok("");
        }
        if self.version == 2 {
            return Err(invalid(
                "WDC2 string layout requires legacy schema-specific decoding",
            ));
        }
        let row = section.row_base + index;
        let global = (row * self.record_size + field_offset) as i64 + offset as i64
            - (self.record_count * self.record_size) as i64;
        let global = usize::try_from(global).map_err(io::Error::other)?;
        for s in &self.sections {
            if let Some(local) = global.checked_sub(s.string_base)
                && local < s.strings.len()
            {
                let tail = &s.strings[local..];
                let end = tail
                    .iter()
                    .position(|&b| b == 0)
                    .ok_or_else(|| invalid("unterminated WDC string"))?;
                return std::str::from_utf8(&tail[..end]).map_err(io::Error::other);
            }
        }
        Err(invalid("WDC string outside accessible sections"))
    }

    fn typed_record(
        &self,
        s: &Section,
        index: usize,
        record: &[u8],
        source_id: u32,
        output_id: u32,
        schema: &Schema,
    ) -> io::Result<Vec<String>> {
        if self.sparse {
            return self.sparse_record(s, index, record, output_id, schema);
        }
        let mut values = Vec::with_capacity(schema.fields.len());
        let mut fi = 0;
        for field in &schema.fields {
            if field.non_inline {
                if field.is_id {
                    values.push(output_id.to_string());
                } else if field.relation {
                    values.push(s.relations.get(&index).copied().unwrap_or(0).to_string());
                } else {
                    return Err(invalid("unsupported non-inline DBD column"));
                }
                continue;
            }
            let f = self
                .fields
                .get(fi)
                .ok_or_else(|| invalid("DBD has too many inline fields"))?;
            fi += 1;
            if field.is_id {
                values.push(output_id.to_string());
                continue;
            }
            let mut row = Vec::new();
            match &f.compression {
                Compression::Raw => {
                    let width = if matches!(field.kind, Kind::Int) {
                        field.width * 8
                    } else {
                        32
                    };
                    if f.bits != width * field.count {
                        return Err(invalid("DBD width differs from WDC field storage"));
                    }
                    for j in 0..field.count {
                        let offset = f.offset + j * width;
                        let value = bits(record, offset, width)?;
                        if matches!(field.kind, Kind::String | Kind::Localized) {
                            if !offset.is_multiple_of(8) {
                                return Err(invalid("unaligned WDC string offset"));
                            }
                            row.push(self.string(s, index, offset / 8, value)?.to_owned());
                        } else {
                            row.push(numeric(value, field)?);
                        }
                    }
                }
                Compression::Bits(signed) => {
                    if field.count != 1 {
                        return Err(invalid("unsupported WDC bitpacked array"));
                    }
                    let mut value = bits(record, f.offset, f.bits)?;
                    if *signed {
                        value = (((value << (64 - f.bits)) as i64) >> (64 - f.bits)) as u64;
                    }
                    row.push(numeric(value, field)?);
                }
                Compression::Common(default, lookup) => {
                    if field.count != 1 {
                        return Err(invalid("unsupported WDC common array"));
                    }
                    row.push(numeric(
                        u64::from(*lookup.get(&source_id).unwrap_or(default)),
                        field,
                    )?);
                }
                Compression::Pallet(p, n) => {
                    if field.count != *n {
                        return Err(invalid("DBD pallet array length differs"));
                    }
                    let i = usize::try_from(bits(record, f.offset, f.bits)?)
                        .map_err(io::Error::other)?;
                    let start = i
                        .checked_mul(n * 4)
                        .ok_or_else(|| invalid("WDC pallet index overflow"))?;
                    let data = p
                        .get(
                            start
                                ..start
                                    .checked_add(n * 4)
                                    .ok_or_else(|| invalid("WDC pallet index overflow"))?,
                        )
                        .ok_or_else(|| invalid("WDC pallet index out of bounds"))?;
                    for cell in data.as_chunks::<4>().0 {
                        row.push(numeric(u64::from(u32::from_le_bytes(*cell)), field)?);
                    }
                }
            }
            values.push(row.join(","));
        }
        if fi != self.fields.len() {
            return Err(invalid("DBD does not describe all WDC inline fields"));
        }
        Ok(values)
    }

    /// Iterate typed rows without building a second full data table.
    pub fn visit_typed(
        &self,
        schema: &Schema,
        mut visit: impl FnMut(u32, Vec<String>) -> io::Result<()>,
    ) -> io::Result<()> {
        let has_copies = self.sections.iter().any(|s| !s.copies.is_empty());
        let mut sources = BTreeMap::new();
        for (si, s) in self.sections.iter().enumerate() {
            for index in 0..s.count {
                let record = self.record(s, index);
                let id = self.id(s, index, record)?;
                visit(id, self.typed_record(s, index, record, id, id, schema)?)?;
                if has_copies {
                    sources.insert(id, (si, index, id));
                }
            }
        }
        for s in &self.sections {
            for pair in s.copies.as_chunks::<8>().0 {
                let dest = u32::from_le_bytes(pair[..4].try_into().unwrap());
                let source = u32::from_le_bytes(pair[4..].try_into().unwrap());
                if dest == source {
                    continue;
                }
                let &(si, index, id) = sources
                    .get(&source)
                    .ok_or_else(|| invalid("WDC copy source not accessible"))?;
                let section = &self.sections[si];
                let record = self.record(section, index);
                visit(
                    dest,
                    self.typed_record(section, index, record, id, dest, schema)?,
                )?;
                sources.insert(dest, (si, index, id));
            }
        }
        Ok(())
    }

    pub fn typed_preview(
        &self,
        schema: &Schema,
        limit: usize,
    ) -> io::Result<Vec<(u32, Vec<String>)>> {
        let mut output = Vec::new();
        for s in &self.sections {
            for index in 0..s.count {
                let record = self.record(s, index);
                if output.len() == limit {
                    return Ok(output);
                }
                let id = self.id(s, index, record)?;
                output.push((id, self.typed_record(s, index, record, id, id, schema)?));
            }
        }
        Ok(output)
    }
    pub fn write_typed_csv(&self, schema: &Schema, mut out: impl Write) -> io::Result<()> {
        writeln!(
            out,
            "{}",
            schema
                .fields
                .iter()
                .map(|f| csv_field(&f.name))
                .collect::<Vec<_>>()
                .join(";")
        )?;
        self.visit_typed(schema, |_, values| {
            writeln!(
                out,
                "{}",
                values
                    .iter()
                    .map(|v| csv_field(v))
                    .collect::<Vec<_>>()
                    .join(";")
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_wdc3_strings_relation_and_external_id() {
        let mut bytes = vec![0; 4 + 68 + 40 + 12 + 3 * 24];
        bytes[..4].copy_from_slice(b"WDC3");
        let mut put =
            |offset: usize, n: u32| bytes[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
        for (i, n) in [
            (4, 1),
            (8, 3),
            (12, 12),
            (24, 0x1234),
            (44, 3),
            (56, 72),
            (68, 1),
        ] {
            put(i, n);
        }
        let section = 72;
        let record_start = (4 + 68 + 40 + 12 + 3 * 24) as u32;
        for (i, n) in [(8, record_start), (12, 1), (16, 5), (24, 4), (28, 20)] {
            put(section + i, n);
        }
        let info = section + 40 + 12;
        for i in 0..3 {
            put(info + i * 24, ((32u32) << 16) | (i * 32) as u32);
        }
        bytes.extend(12u32.to_le_bytes()); // string begins immediately after records
        bytes.extend(2.5f32.to_bits().to_le_bytes());
        bytes.extend((-3i32).to_le_bytes());
        bytes.extend(b"a;b\0\0");
        bytes.extend(42u32.to_le_bytes());
        for n in [1u32, 0, 0, 77, 0] {
            bytes.extend(n.to_le_bytes());
        }
        let wdc = Wdc::parse(&bytes).unwrap();
        let schema=Schema::select("COLUMNS\nint ID\nstring Name\nfloat Value\nint Count\nint Parent\n\nLAYOUT 00001234\n$id,noninline$ID<u32>\nName\nValue\nCount<32>\n$noninline,relation$Parent<u32>\n",None,Some(wdc.layout_hash)).unwrap();
        let mut csv = Vec::new();
        wdc.write_typed_csv(&schema, &mut csv).unwrap();
        assert_eq!(csv, b"ID;Name;Value;Count;Parent\n42;\"a;b\";2.5;-3;77\n");
    }
}

#[cfg(test)]
mod sparse_tests {
    use super::*;
    #[test]
    fn wdc2_dense_sparse_map_holes_ids_relationships_and_copies() {
        fn put(b: &mut [u8], at: usize, n: u32) {
            b[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        let start = 4 + 68 + 36 + 8 + 48;
        let mut b = vec![0; start];
        b[..4].copy_from_slice(b"WDC2");
        for (at, value) in [
            (4, 2),
            (8, 2),
            (24, 0x3333),
            (28, 7),
            (32, 11),
            (40, 1),
            (44, 2),
            (56, 48),
            (68, 1),
            (80, start as u32),
            (84, 2),
            (92, 8),
            (100, 8),
            (104, 28),
        ] {
            put(&mut b, at, value);
        }
        b.extend(b"short\0");
        b.extend((-7i32).to_le_bytes());
        let second = b.len();
        b.extend(b"long;name\0");
        b.extend(99i32.to_le_bytes());
        let map = b.len();
        put(&mut b, 96, map as u32);
        b.extend([0u8; 30]);
        put(&mut b, map, start as u32);
        b[map + 4..map + 6].copy_from_slice(&((second - start) as u16).to_le_bytes());
        put(&mut b, map + 12, second as u32);
        b[map + 16..map + 18].copy_from_slice(&((map - second) as u16).to_le_bytes());
        let ids = b.len();
        for n in [9u32, 7, 11, 7, 2, 70, 90, 90, 0, 70, 1] {
            b.extend(n.to_le_bytes());
        }
        let schema=Schema::select("COLUMNS\nint ID\nstring Name\nint Number\nint Parent\n\nLAYOUT 00003333\n$id,noninline$ID<u32>\nName\nNumber<32>\n$noninline,relation$Parent<u32>\n",None,Some(0x3333)).unwrap();
        let table = Wdc::parse(&b).unwrap();
        assert!(table.sparse);
        let mut csv = Vec::new();
        table.write_typed_csv(&schema, &mut csv).unwrap();
        assert_eq!(
            csv,
            b"ID;Name;Number;Parent\n9;\"long;name\";99;90\n7;short;-7;70\n11;short;-7;70\n"
        );
        assert_eq!(table.typed_preview(&schema, 1).unwrap()[0].0, 9);
        let mut no_ids = b.clone();
        no_ids.drain(ids..ids + 8);
        put(&mut no_ids, 100, 0);
        no_ids[..4].copy_from_slice(b"1SLC");
        let table = Wdc::parse(&no_ids).unwrap();
        assert_eq!(
            table
                .typed_preview(&schema, 2)
                .unwrap()
                .iter()
                .map(|row| row.0)
                .collect::<Vec<_>>(),
            [7, 9]
        );
        let mut invalid_id = b.clone();
        put(&mut invalid_id, ids, 8);
        assert!(Wdc::parse(&invalid_id).is_err());
        let mut invalid_range = b.clone();
        put(&mut invalid_range, 32, u32::MAX);
        assert!(Wdc::parse(&invalid_range).is_err());
        let mut invalid_offset = b.clone();
        put(&mut invalid_offset, map, map as u32);
        assert!(Wdc::parse(&invalid_offset).is_err());
        let mut duplicate = b.clone();
        put(&mut duplicate, ids, 7);
        assert!(Wdc::parse(&duplicate).is_err());
        assert!(Wdc::parse(&b[..b.len() - 1]).is_err());
    }

    #[test]
    fn variable_records_inline_strings_copy_ids_and_bounds() {
        fn put(b: &mut [u8], at: usize, n: u32) {
            b[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        let start = 4 + 68 + 40 + 8 + 48;
        let mut b = vec![0; start];
        b[..4].copy_from_slice(b"WDC3");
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
            (108, 1),
        ] {
            put(&mut b, at, n);
        }
        let first = b"short\0";
        b.extend(first);
        b.extend((-7i32).to_le_bytes());
        let second = b"longer;name\0";
        let second_at = b.len();
        b.extend(second);
        b.extend(99i32.to_le_bytes());
        let end = b.len();
        put(&mut b, 92, end as u32);
        for id in [7u32, 9, 11, 7] {
            b.extend(id.to_le_bytes());
        }
        let map = b.len();
        b.extend((start as u32).to_le_bytes());
        b.extend(((first.len() + 4) as u16).to_le_bytes());
        b.extend((second_at as u32).to_le_bytes());
        b.extend(((second.len() + 4) as u16).to_le_bytes());
        b.extend(7u32.to_le_bytes());
        b.extend(9u32.to_le_bytes());
        let table = Wdc::parse(&b).unwrap();
        assert!(table.sparse);
        assert!(table.preview(6).unwrap().is_empty());
        assert!(table.write_csv(Vec::new()).is_err());
        let schema=Schema::select("COLUMNS\nint ID\nstring Name\nint Number\n\nLAYOUT 00002222\n$id,noninline$ID<u32>\nName\nNumber<32>\n",None,Some(0x2222)).unwrap();
        let mut output = Vec::new();
        table.write_typed_csv(&schema, &mut output).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "ID;Name;Number\n7;short;-7\n9;\"longer;name\";99\n11;short;-7\n"
        );
        let mut bad = b.clone();
        put(&mut bad, map, 0);
        assert!(Wdc::parse(&bad).is_err());
        assert!(Wdc::parse(&b[..b.len() - 1]).is_err());
        let mut bad = b.clone();
        bad[start + first.len() - 1] = b'x';
        let table = Wdc::parse(&bad).unwrap();
        assert!(table.write_typed_csv(&schema, Vec::new()).is_err());
    }
}
