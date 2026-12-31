//! Bounded fixed-record WDC2–5 DB2 decoding without inferring DBD field types.
use crate::model::{invalid, u16_at, u32_at};
mod typed;
use std::{
    borrow::Cow,
    collections::BTreeMap,
    io::{self, Write},
};

enum Compression<'a> {
    Raw,
    Bits(bool),
    Common(u32, BTreeMap<u32, u32>),
    Pallet(&'a [u8], usize),
}
struct Field<'a> {
    offset: usize,
    bits: usize,
    compression: Compression<'a>,
}
struct Section<'a> {
    records: &'a [u8],
    offsets: Vec<(usize, usize)>,
    ids: Cow<'a, [u8]>,
    count: usize,
    copies: &'a [u8],
    strings: &'a [u8],
    string_base: usize,
    row_base: usize,
    relations: BTreeMap<usize, u32>,
}
pub struct Wdc<'a> {
    pub version: u8,
    pub sparse: bool,
    pub layout_hash: u32,
    pub record_count: usize,
    pub skipped_encrypted: usize,
    pub record_size: usize,
    id_index: usize,
    fields: Vec<Field<'a>>,
    sections: Vec<Section<'a>>,
}
fn take<'a>(data: &mut &'a [u8], size: usize) -> io::Result<&'a [u8]> {
    let (head, tail) = data
        .split_at_checked(size)
        .ok_or_else(|| invalid("truncated WDC data"))?;
    *data = tail;
    Ok(head)
}
fn bits(data: &[u8], offset: usize, size: usize) -> io::Result<u64> {
    if size == 0
        || size > 64
        || offset
            .checked_add(size)
            .is_none_or(|end| end > data.len() * 8)
    {
        return Err(invalid("WDC bitfield outside record"));
    }
    let mut out = 0;
    for i in 0..size {
        out |= u64::from((data[(offset + i) / 8] >> ((offset + i) % 8)) & 1) << i;
    }
    Ok(out)
}
impl<'a> Wdc<'a> {
    pub fn parse(bytes: &'a [u8]) -> io::Result<Self> {
        let version = match bytes.get(..4) {
            Some(b"WDC2" | b"1SLC") => 2,
            Some(b"WDC3") => 3,
            Some(b"WDC4") => 4,
            Some(b"WDC5") => 5,
            _ => return Err(invalid("unsupported WDC format")),
        };
        let mut rest = bytes
            .get(if version == 5 { 136 } else { 4 }..)
            .ok_or_else(|| invalid("truncated WDC header"))?;
        let h = take(&mut rest, 68)?;
        let count = u32_at(h, 0) as usize;
        let record_size = u32_at(h, 8) as usize;
        let flags = u16_at(h, 36);
        let sparse = flags & 1 != 0;
        let total_fields = u32_at(h, 40) as usize;
        let info_size = u32_at(h, 52) as usize;
        let common_size = u32_at(h, 56) as usize;
        let pallet_size = u32_at(h, 60) as usize;
        let sections = u32_at(h, 64) as usize;
        if count > 2_000_000
            || (!sparse && record_size == 0)
            || record_size > 65536
            || total_fields == 0
            || total_fields > 1024
            || sections > 4096
            || info_size != total_fields * 24
        {
            return Err(invalid("WDC dimensions exceed limits"));
        }
        let legacy_sparse = sparse && version == 2;
        let min_id = u32_at(h, 24);
        let legacy_map_count = if legacy_sparse {
            u32_at(h, 28)
                .checked_sub(min_id)
                .and_then(|n| n.checked_add(1))
                .filter(|&n| n <= 2_000_000)
                .ok_or_else(|| invalid("WDC2 sparse ID range exceeds limits"))? as usize
        } else {
            0
        };
        let section_size = if version == 2 { 36 } else { 40 };
        let section_headers = take(&mut rest, sections * section_size)?;
        take(&mut rest, total_fields * 4)?;
        let field_info = take(&mut rest, info_size)?;
        let mut pallet = take(&mut rest, pallet_size)?;
        let mut common = take(&mut rest, common_size)?;
        let data_start = bytes.len() - rest.len();
        let mut fields = Vec::with_capacity(total_fields);
        for f in field_info.as_chunks::<24>().0 {
            let offset = u16_at(f, 0) as usize;
            let size = u16_at(f, 2) as usize;
            let extra = u32_at(f, 4) as usize;
            let kind = u32_at(f, 8);
            let compression = match kind {
                0 => Compression::Raw,
                1 => Compression::Bits(false),
                5 => Compression::Bits(true),
                2 => {
                    let (pairs, tail) = take(&mut common, extra)?.as_chunks::<8>();
                    if !tail.is_empty() {
                        return Err(invalid("invalid WDC common data"));
                    }
                    Compression::Common(
                        u32_at(f, 12),
                        pairs.iter().map(|p| (u32_at(p, 0), u32_at(p, 4))).collect(),
                    )
                }
                3 | 4 => {
                    let p = take(&mut pallet, extra)?;
                    let n = if kind == 4 { u32_at(f, 20) as usize } else { 1 };
                    if n == 0 || n > 1024 || !p.len().is_multiple_of(n * 4) {
                        return Err(invalid("invalid WDC pallet data"));
                    }
                    Compression::Pallet(p, n)
                }
                _ => return Err(invalid("unsupported WDC field compression")),
            };
            if sparse && !matches!(compression, Compression::Raw) {
                return Err(invalid("Compressed sparse WDC field unsupported"));
            }
            if !sparse
                && !matches!(compression, Compression::Common(..))
                && (size == 0 || offset + size > record_size * 8)
            {
                return Err(invalid("WDC field exceeds record"));
            }
            fields.push(Field {
                offset,
                bits: size,
                compression,
            });
        }
        if !pallet.is_empty() || !common.is_empty() {
            return Err(invalid("WDC field auxiliary sizes mismatch"));
        }
        let mut parsed = Vec::new();
        let mut skipped = 0usize;
        let mut rows = 0usize;
        let mut string_base = 0usize;
        for s in section_headers.chunks_exact(section_size) {
            let offset = u32_at(s, 8) as usize;
            let n = u32_at(s, 12) as usize;
            let strings = u32_at(s, 16) as usize;
            let section_string_base = string_base;
            string_base = string_base
                .checked_add(strings)
                .ok_or_else(|| invalid("WDC string table overflow"))?;
            let row_base = rows;
            rows = rows
                .checked_add(n)
                .ok_or_else(|| invalid("WDC row count overflow"))?;
            if rows > count {
                return Err(invalid("WDC section rows exceed header count"));
            }
            if s[..8] != [0; 8] {
                skipped += n;
                continue;
            }
            let (id_size, copy_size, offset_count) = if version == 2 {
                (u32_at(s, 28) as usize, u32_at(s, 20) as usize, 0)
            } else {
                (
                    u32_at(s, 24) as usize,
                    (u32_at(s, 36) as usize)
                        .checked_mul(8)
                        .ok_or_else(|| invalid("WDC copy count overflow"))?,
                    u32_at(s, 32) as usize,
                )
            };
            if (if sparse {
                if legacy_sparse {
                    n > legacy_map_count
                } else {
                    offset_count != n || strings != 0
                }
            } else {
                offset_count != 0
            }) || (id_size != 0 && id_size != n * 4)
                || !copy_size.is_multiple_of(8)
                || copy_size / 8 > 2_000_000
                || offset < data_start
            {
                return Err(invalid("unsupported or invalid WDC section layout"));
            }
            let mut data = bytes
                .get(offset..)
                .ok_or_else(|| invalid("WDC section offset outside input"))?;
            let records_size = if sparse {
                (u32_at(s, if legacy_sparse { 24 } else { 20 }) as usize)
                    .checked_sub(offset)
                    .ok_or_else(|| invalid("WDC sparse record end before start"))?
            } else {
                n.checked_mul(record_size)
                    .ok_or_else(|| invalid("WDC record size overflow"))?
            };
            let records = take(&mut data, records_size)?;
            let record_range = |entry: &[u8]| -> io::Result<(usize, usize)> {
                let start = (u32_at(entry, 0) as usize)
                    .checked_sub(offset)
                    .ok_or_else(|| invalid("WDC sparse record offset before data"))?;
                let size = u16_at(entry, 4) as usize;
                if size == 0
                    || start
                        .checked_add(size)
                        .is_none_or(|end| end > records.len())
                {
                    return Err(invalid("WDC sparse record outside section"));
                }
                Ok((start, size))
            };
            // WDC2 stores a dense ID-indexed offset map immediately after the records;
            // WDC3+ stores the compact map after ID and copy tables.
            let mut legacy_map = Vec::new();
            if legacy_sparse {
                for (i, entry) in take(&mut data, legacy_map_count * 6)?
                    .as_chunks::<6>()
                    .0
                    .iter()
                    .enumerate()
                {
                    if u16_at(entry, 4) == 0 {
                        continue;
                    }
                    if legacy_map.len() == n {
                        return Err(invalid("WDC2 sparse map exceeds section count"));
                    }
                    legacy_map.push((min_id + i as u32, record_range(entry)?));
                }
                if legacy_map.len() != n {
                    return Err(invalid("WDC2 sparse map count mismatch"));
                }
            }
            let strings = take(&mut data, if legacy_sparse { 0 } else { strings })?;
            let id_bytes = take(&mut data, id_size)?;
            let copies = take(&mut data, copy_size)?;
            let mut offsets = Vec::new();
            let ids = if legacy_sparse {
                if id_bytes.is_empty() {
                    offsets.extend(legacy_map.iter().map(|(_, range)| *range));
                    Cow::Owned(
                        legacy_map
                            .iter()
                            .flat_map(|(id, _)| id.to_le_bytes())
                            .collect(),
                    )
                } else {
                    let mut used = std::collections::BTreeSet::new();
                    for entry in id_bytes.as_chunks::<4>().0 {
                        let id = u32_at(entry, 0);
                        let i = legacy_map
                            .binary_search_by_key(&id, |(id, _)| *id)
                            .map_err(|_| invalid("WDC2 sparse ID missing from offset map"))?;
                        if !used.insert(id) {
                            return Err(invalid("duplicate WDC2 sparse ID"));
                        }
                        offsets.push(legacy_map[i].1);
                    }
                    Cow::Borrowed(id_bytes)
                }
            } else {
                if sparse {
                    offsets.reserve(n);
                    for entry in take(&mut data, n * 6)?.as_chunks::<6>().0 {
                        offsets.push(record_range(entry)?);
                    }
                }
                Cow::Borrowed(id_bytes)
            };
            let relation_size = u32_at(s, if version == 2 { 32 } else { 28 }) as usize;
            let mut relations = BTreeMap::new();
            if relation_size > 0 {
                let relation = take(&mut data, relation_size)?;
                if relation.len() < 12 {
                    return Err(invalid("truncated WDC relationship header"));
                }
                let count = u32_at(relation, 0) as usize;
                if count > n || relation.len() < 12 + count * 8 {
                    return Err(invalid("invalid WDC relationship data"));
                }
                for r in relation[12..12 + count * 8].as_chunks::<8>().0 {
                    let index = u32_at(r, 4) as usize;
                    if index >= n || relations.insert(index, u32_at(r, 0)).is_some() {
                        return Err(invalid("invalid WDC relationship index"));
                    }
                }
            }
            let ids = if sparse && !legacy_sparse {
                let offset_ids = take(&mut data, n * 4)?;
                if !ids.is_empty() && ids != offset_ids {
                    return Err(invalid("WDC sparse offset IDs differ from ID list"));
                }
                Cow::Borrowed(offset_ids)
            } else {
                ids
            };
            parsed.push(Section {
                offsets,
                records,
                ids,
                count: n,
                copies,
                strings,
                string_base: section_string_base,
                row_base,
                relations,
            });
        }
        if rows != count {
            return Err(invalid("WDC section count mismatch"));
        }
        Ok(Self {
            version,
            sparse,
            layout_hash: u32_at(h, 20),
            record_count: count,
            skipped_encrypted: skipped,
            record_size,
            id_index: u16_at(h, 38) as usize,
            fields,
            sections: parsed,
        })
    }

    pub fn field_count(&self) -> usize {
        self.fields.len()
    }
    fn id(&self, s: &Section, index: usize, record: &[u8]) -> io::Result<u32> {
        if !s.ids.is_empty() {
            return Ok(u32_at(&s.ids, index * 4));
        }
        let f = self
            .fields
            .get(self.id_index)
            .ok_or_else(|| invalid("WDC inline ID is missing"))?;
        if !matches!(f.compression, Compression::Raw | Compression::Bits(_)) {
            return Err(invalid("unsupported compressed inline WDC ID"));
        }
        u32::try_from(bits(record, f.offset, f.bits)?).map_err(io::Error::other)
    }
    fn values(&self, record: &[u8], id: u32) -> io::Result<Vec<String>> {
        self.fields
            .iter()
            .map(|f| {
                Ok(match &f.compression {
                    Compression::Raw if f.bits > 64 => {
                        if !f.offset.is_multiple_of(8) || !f.bits.is_multiple_of(8) {
                            return Err(invalid("unsupported WDC wide bitfield"));
                        }
                        record[f.offset / 8..(f.offset + f.bits) / 8]
                            .iter()
                            .map(|v| format!("{v:02x}"))
                            .collect()
                    }
                    Compression::Raw | Compression::Bits(false) => {
                        bits(record, f.offset, f.bits)?.to_string()
                    }
                    Compression::Bits(true) => {
                        let value = bits(record, f.offset, f.bits)?;
                        (((value << (64 - f.bits)) as i64) >> (64 - f.bits)).to_string()
                    }
                    Compression::Common(default, values) => {
                        values.get(&id).unwrap_or(default).to_string()
                    }
                    Compression::Pallet(p, n) => {
                        let index = usize::try_from(bits(record, f.offset, f.bits)?)
                            .map_err(io::Error::other)?;
                        let start = index
                            .checked_mul(n * 4)
                            .ok_or_else(|| invalid("WDC pallet index overflow"))?;
                        let end = start
                            .checked_add(n * 4)
                            .ok_or_else(|| invalid("WDC pallet index overflow"))?;
                        let v = p
                            .get(start..end)
                            .ok_or_else(|| invalid("WDC pallet index out of bounds"))?;
                        v.as_chunks::<4>()
                            .0
                            .iter()
                            .map(|c| u32::from_le_bytes(*c).to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    }
                })
            })
            .collect()
    }

    pub fn preview(&self, limit: usize) -> io::Result<Vec<(u32, Vec<String>)>> {
        if self.sparse {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for s in &self.sections {
            for (i, record) in s.records.chunks_exact(self.record_size).enumerate() {
                if out.len() == limit {
                    return Ok(out);
                }
                let id = self.id(s, i, record)?;
                out.push((id, self.values(record, id)?));
            }
        }
        Ok(out)
    }

    pub fn write_csv(&self, mut output: impl Write) -> io::Result<()> {
        if self.sparse {
            return Err(invalid("Sparse WDC requires matching DBD for CSV"));
        }
        writeln!(
            output,
            "ID;{}",
            (0..self.fields.len())
                .map(|i| format!("Raw_{i}"))
                .collect::<Vec<_>>()
                .join(";")
        )?;
        // Store source rows only when copy entries require them.
        let has_copies = self.sections.iter().any(|s| !s.copies.is_empty());
        let mut source = BTreeMap::new();
        for s in &self.sections {
            debug_assert_eq!(s.records.len() / self.record_size, s.count);
            for (i, record) in s.records.chunks_exact(self.record_size).enumerate() {
                let id = self.id(s, i, record)?;
                writeln!(output, "{};{}", id, self.values(record, id)?.join(";"))?;
                if has_copies {
                    source.insert(id, record);
                }
            }
        }
        for s in &self.sections {
            for pair in s.copies.as_chunks::<8>().0 {
                let dest = u32_at(pair, 0);
                let src = u32_at(pair, 4);
                if dest == src {
                    continue;
                }
                let record = source
                    .get(&src)
                    .ok_or_else(|| invalid("WDC copy source not available"))?;
                writeln!(output, "{};{}", dest, self.values(record, src)?.join(";"))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wdc5_numeric_compression_and_copy_records() {
        fn put(b: &mut [u8], i: usize, n: u32) {
            b[i..i + 4].copy_from_slice(&n.to_le_bytes());
        }
        let mut data = vec![0; 136 + 68 + 40 + 6 * 4 + 6 * 24 + 8 + 16 + 8];
        data[..4].copy_from_slice(b"WDC5");
        let start = 136;
        for (offset, n) in [
            (0, 2),
            (4, 6),
            (8, 2),
            (20, 0x1234),
            (40, 6),
            (52, 144),
            (56, 8),
            (60, 24),
            (64, 1),
        ] {
            put(&mut data, start + offset, n);
        }
        let section = start + 68;
        let record_start = data.len();
        put(&mut data, section + 8, record_start as u32);
        put(&mut data, section + 12, 2);
        put(&mut data, section + 24, 8);
        put(&mut data, section + 36, 1);
        let info = section + 40 + 24;
        for (i, (offset, size, extra, kind, default, array)) in [
            (0u16, 4u16, 0, 0, 0, 0),
            (4, 3, 0, 1, 0, 0),
            (0, 0, 8, 2, 10, 0),
            (7, 1, 8, 3, 0, 0),
            (8, 1, 16, 4, 0, 2),
            (9, 4, 0, 5, 0, 0),
        ]
        .into_iter()
        .enumerate()
        {
            let p = info + i * 24;
            data[p..p + 2].copy_from_slice(&offset.to_le_bytes());
            data[p + 2..p + 4].copy_from_slice(&size.to_le_bytes());
            put(&mut data, p + 4, extra);
            put(&mut data, p + 8, kind);
            put(&mut data, p + 12, default);
            put(&mut data, p + 20, array);
        }
        let pallet = info + 144;
        for (i, v) in [100, 200, 1, 2, 3, 4, 1, 99].into_iter().enumerate() {
            put(&mut data, pallet + i * 4, v);
        }
        let word = 3u16 | (5 << 4) | (1 << 7) | (1 << 8) | (14 << 9);
        data.extend(word.to_le_bytes());
        data.extend(0u16.to_le_bytes());
        for v in [1u32, 2, 3, 1] {
            data.extend(v.to_le_bytes());
        }
        let wdc = Wdc::parse(&data).unwrap();
        assert_eq!(
            wdc.preview(1).unwrap()[0],
            (
                1,
                ["3", "5", "99", "200", "3,4", "-2"]
                    .map(str::to_string)
                    .to_vec()
            )
        );
        let mut csv = Vec::new();
        wdc.write_csv(&mut csv).unwrap();
        assert!(
            String::from_utf8(csv)
                .unwrap()
                .contains("3;3;5;99;200;3,4;-2")
        );
        assert!(Wdc::parse(&data[..data.len() - 1]).is_err());
    }
}
