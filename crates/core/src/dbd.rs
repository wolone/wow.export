//! Local DBD schema selection and typed legacy DBC decoding.
use crate::{model::invalid, table_data::Dbc, terrain_scene::csv_field};
use std::{
    collections::BTreeMap,
    io::{self, Write},
};
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Int,
    Float,
    String,
    Localized,
}
pub struct Field {
    pub name: String,
    pub(crate) kind: Kind,
    pub(crate) width: usize,
    pub(crate) signed: bool,
    pub(crate) count: usize,
    pub non_inline: bool,
    pub(crate) is_id: bool,
    pub(crate) relation: bool,
}
pub struct Schema {
    pub fields: Vec<Field>,
    locale_count: usize,
}
fn build_id(s: &str) -> Option<[u32; 4]> {
    let values = s
        .trim()
        .split('.')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    values.try_into().ok()
}

impl Schema {
    pub fn select(text: &str, build: Option<&str>, layout: Option<u32>) -> io::Result<Self> {
        if text.len() > 4 * 1024 * 1024 {
            return Err(invalid("DBD exceeds size limit"));
        }
        let build = build.and_then(build_id);
        let mut columns = BTreeMap::new();
        let mut blocks = Vec::new();
        let mut block = Vec::new();
        for line in text.lines() {
            let line = line.split("//").next().unwrap_or_default().trim();
            if line.is_empty() {
                if !block.is_empty() {
                    blocks.push(std::mem::take(&mut block));
                }
            } else {
                block.push(line);
            }
        }
        if !block.is_empty() {
            blocks.push(block)
        }
        for b in &blocks {
            if b[0] != "COLUMNS" {
                continue;
            }
            for line in &b[1..] {
                let mut words = line.split_whitespace();
                let kind = match words
                    .next()
                    .unwrap_or_default()
                    .split('<')
                    .next()
                    .unwrap_or_default()
                {
                    "int" => Kind::Int,
                    "float" => Kind::Float,
                    "string" => Kind::String,
                    "locstring" => Kind::Localized,
                    _ => continue,
                };
                let name = words
                    .next()
                    .ok_or_else(|| invalid("DBD column name missing"))?
                    .trim_end_matches('?');
                columns.insert(name, kind);
            }
        }
        if columns.is_empty() {
            return Err(invalid("DBD contains no columns"));
        }
        let mut candidates = Vec::new();
        for b in blocks.iter().filter(|b| b[0] != "COLUMNS") {
            let matches_layout = layout.is_some_and(|layout| {
                b.iter().any(|line| {
                    line.strip_prefix("LAYOUT ").is_some_and(|values| {
                        values
                            .split(',')
                            .any(|v| u32::from_str_radix(v.trim(), 16).ok() == Some(layout))
                    })
                })
            });
            let matches_build = build.is_some_and(|build| {
                b.iter().any(|line| {
                    line.strip_prefix("BUILD ").is_some_and(|values| {
                        values.split(',').any(|v| {
                            if let Some((lo, hi)) = v.split_once('-') {
                                build_id(lo)
                                    .zip(build_id(hi))
                                    .is_some_and(|(lo, hi)| lo <= build && build <= hi)
                            } else {
                                build_id(v) == Some(build)
                            }
                        })
                    })
                })
            });
            let score = if matches_layout {
                2
            } else if matches_build
                && (layout.is_none() || !b.iter().any(|line| line.starts_with("LAYOUT ")))
            {
                1
            } else if layout.is_none() && build.is_none() {
                0
            } else {
                continue;
            };
            if b.iter()
                .any(|line| line.starts_with("BUILD ") || line.starts_with("LAYOUT "))
            {
                candidates.push((score, b));
            }
        }
        candidates.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        let Some((score, b)) = candidates.first() else {
            return Err(invalid("no matching DBD build/layout"));
        };
        if candidates.get(1).is_some_and(|(other, _)| other == score) {
            return Err(invalid(
                "ambiguous DBD schema; select a build-specific definition",
            ));
        }
        let mut fields = Vec::new();
        for line in b.iter().filter(|line| {
            !line.starts_with("BUILD ")
                && !line.starts_with("LAYOUT ")
                && !line.starts_with("COMMENT ")
        }) {
            let (annotations, entry) = if let Some(tail) = line.strip_prefix('$') {
                tail.split_once('$')
                    .ok_or_else(|| invalid("invalid DBD annotation"))?
            } else {
                ("", *line)
            };
            let split = entry.find(['<', '[']).unwrap_or(entry.len());
            let name = entry[..split].trim();
            let kind = *columns
                .get(name)
                .ok_or_else(|| invalid("undefined DBD field"))?;
            let options = &entry[split..];
            let size = options
                .strip_prefix('<')
                .and_then(|s| s.split_once('>'))
                .map(|(s, _)| s)
                .unwrap_or("32");
            let signed = !size.starts_with('u');
            let width = size
                .trim_start_matches('u')
                .parse::<usize>()
                .map_err(io::Error::other)?
                / 8;
            let count = options
                .split_once('[')
                .and_then(|(_, s)| s.split_once(']'))
                .map_or(Ok(1), |(s, _)| s.parse::<usize>())
                .map_err(io::Error::other)?;
            if !matches!(width, 1 | 2 | 4 | 8) || count == 0 || count > 1024 {
                return Err(invalid("unsupported DBD field size"));
            }
            fields.push(Field {
                name: name.into(),
                kind,
                width,
                signed,
                count,
                non_inline: annotations
                    .split(',')
                    .any(|a| a == "noninline" || a == "relation"),
                is_id: annotations.split(',').any(|a| a == "id"),
                relation: annotations.split(',').any(|a| a == "relation"),
            });
        }
        if fields.is_empty() || fields.len() > 1024 {
            return Err(invalid("empty or excessive DBD schema"));
        }
        Ok(Self {
            fields,
            locale_count: if build.is_some_and(|b| b[0] >= 3) {
                16
            } else {
                8
            },
        })
    }

    pub fn dbc_row(&self, table: &Dbc, index: usize) -> io::Result<Vec<String>> {
        let mut record = table.record(index)?;
        let mut result = Vec::new();
        for f in &self.fields {
            if f.non_inline {
                return Err(invalid("non-inline DBD field cannot decode fixed DBC"));
            }
            let mut values = Vec::new();
            for _ in 0..f.count {
                let width = match f.kind {
                    Kind::Int => f.width,
                    Kind::Localized => (self.locale_count + 1) * 4,
                    _ => 4,
                };
                let (value, tail) = record
                    .split_at_checked(width)
                    .ok_or_else(|| invalid("DBD field exceeds record"))?;
                record = tail;
                let text = match f.kind {
                    Kind::Int => {
                        let mut bytes = [0; 8];
                        bytes[..width].copy_from_slice(value);
                        let raw = u64::from_le_bytes(bytes);
                        if f.signed {
                            (((raw << (64 - width * 8)) as i64) >> (64 - width * 8)).to_string()
                        } else {
                            raw.to_string()
                        }
                    }
                    Kind::Float => f32::from_le_bytes(value.try_into().unwrap()).to_string(),
                    Kind::String | Kind::Localized => table
                        .string(u32::from_le_bytes(value[..4].try_into().unwrap()) as usize)?
                        .to_string(),
                };
                values.push(text);
            }
            result.push(values.join(","));
        }
        if !record.is_empty() {
            return Err(invalid("DBD schema does not cover full DBC record"));
        }
        Ok(result)
    }

    pub fn write_dbc_csv(&self, table: &Dbc, mut out: impl Write) -> io::Result<()> {
        writeln!(
            out,
            "{}",
            self.fields
                .iter()
                .map(|f| csv_field(&f.name))
                .collect::<Vec<_>>()
                .join(";")
        )?;
        for i in 0..table.record_count {
            writeln!(
                out,
                "{}",
                self.dbc_row(table, i)?
                    .iter()
                    .map(|v| csv_field(v))
                    .collect::<Vec<_>>()
                    .join(";")
            )?;
        }
        Ok(())
    }
}
/// MySQL/MariaDB writer with optional explicit DDL. Batches 100 rows without keeping the table in memory.
/// Text is type-aware; backslash/control bytes use explicit UTF-8 hex to avoid SQL-mode ambiguity.
pub struct SqlWriter<'a, W: Write> {
    schema: &'a Schema,
    out: W,
    prefix: String,
    rows: usize,
}
impl<'a, W: Write> SqlWriter<'a, W> {
    pub fn new(out: W, schema: &'a Schema, table: &str) -> io::Result<Self> {
        Self::with_ddl(out, schema, table, false)
    }
    /// Include DROP/CREATE TABLE in the generated file only when explicitly selected.
    pub fn with_ddl(mut out: W, schema: &'a Schema, table: &str, ddl: bool) -> io::Result<Self> {
        fn identifier(value: &str) -> io::Result<String> {
            if value.is_empty() || value.contains('\0') {
                return Err(invalid("invalid SQL identifier"));
            }
            Ok(format!(
                "{}{}{}",
                '\x60',
                value.replace('\x60', "\x60\x60"),
                '\x60'
            ))
        }
        let table = identifier(table)?;
        let fields = schema
            .fields
            .iter()
            .map(|f| identifier(&f.name))
            .collect::<io::Result<Vec<_>>>()?
            .join(", ");
        if fields.is_empty() {
            return Err(invalid("SQL requires fields"));
        }
        if ddl {
            let mut columns = Vec::new();
            let mut primary = None;
            for field in &schema.fields {
                let name = identifier(&field.name)?;
                let ty = if field.count != 1 {
                    "TEXT".to_owned()
                } else {
                    match field.kind {
                        Kind::String | Kind::Localized => "TEXT".into(),
                        Kind::Float => "FLOAT".into(),
                        Kind::Int => {
                            let kind = match field.width {
                                1 => "TINYINT",
                                2 => "SMALLINT",
                                3 => "MEDIUMINT",
                                4 => "INT",
                                _ => "BIGINT",
                            };
                            if field.signed {
                                kind.to_owned()
                            } else {
                                format!("{kind} UNSIGNED")
                            }
                        }
                    }
                };
                let id = field.is_id && field.count == 1 && matches!(field.kind, Kind::Int);
                if id && primary.is_none() {
                    primary = Some(name.clone());
                }
                columns.push(format!(
                    "    {name} {ty}{}",
                    if id { " NOT NULL" } else { "" }
                ));
            }
            if let Some(id) = primary {
                columns.push(format!("    PRIMARY KEY ({id})"));
            }
            writeln!(
                out,
                "DROP TABLE IF EXISTS {table};\n\nCREATE TABLE {table} (\n{}\n);\n",
                columns.join(",\n")
            )?;
        }
        Ok(Self {
            schema,
            out,
            prefix: format!("INSERT INTO {table} ({fields}) VALUES\n"),
            rows: 0,
        })
    }
    fn value(field: &Field, value: &str) -> io::Result<String> {
        if field.count == 1 {
            match field.kind {
                Kind::Int => {
                    if value.parse::<i64>().is_err() && value.parse::<u64>().is_err() {
                        return Err(invalid("invalid SQL integer"));
                    }
                    return Ok(value.to_owned());
                }
                Kind::Float => {
                    if !value.parse::<f64>().is_ok_and(f64::is_finite) {
                        return Err(invalid("non-finite SQL float"));
                    }
                    return Ok(value.to_owned());
                }
                _ => {}
            }
        }
        if value.contains('\\') || value.chars().any(char::is_control) {
            let hex = value
                .as_bytes()
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<String>();
            Ok(format!("CONVERT(X'{hex}' USING utf8mb4)"))
        } else {
            Ok(format!("'{}'", value.replace('\'', "''")))
        }
    }
    pub fn row(&mut self, row: &[String]) -> io::Result<()> {
        if row.len() != self.schema.fields.len() {
            return Err(invalid("SQL row does not match schema"));
        }
        let values = self
            .schema
            .fields
            .iter()
            .zip(row)
            .map(|(field, value)| Self::value(field, value))
            .collect::<io::Result<Vec<_>>>()?
            .join(", ");
        if self.rows.is_multiple_of(100) {
            if self.rows > 0 {
                writeln!(self.out, ";")?;
            }
            write!(self.out, "{}", self.prefix)?;
        } else {
            writeln!(self.out, ",")?;
        }
        write!(self.out, "({values})")?;
        self.rows += 1;
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<W> {
        if self.rows > 0 {
            writeln!(self.out, ";")?;
        }
        Ok(self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mysql_insert_writer_preserves_types_and_escapes_values() {
        let schema=Schema::select("COLUMNS\nint ID\nstring Name\nfloat Value\n\nBUILD 1.2.3.4\n$id$ID<u32>\nName\nValue\n",Some("1.2.3.4"),None).unwrap();
        let mut out = SqlWriter::new(Vec::new(), &schema, "A`B").unwrap();
        out.row(&["1".into(), "O'Brien".into(), "2.5".into()])
            .unwrap();
        out.row(&["2".into(), "a\\b\n".into(), "0".into()]).unwrap();
        let text = String::from_utf8(out.finish().unwrap()).unwrap();
        assert_eq!(
            text,
            "INSERT INTO `A``B` (`ID`, `Name`, `Value`) VALUES\n(1, 'O''Brien', 2.5),\n(2, CONVERT(X'615C620A' USING utf8mb4), 0);\n"
        );
        let mut rejected = SqlWriter::new(Vec::new(), &schema, "T").unwrap();
        assert!(
            rejected
                .row(&["1; DROP".into(), "x".into(), "0".into()])
                .is_err()
        );
        for _ in 0..101 {
            rejected
                .row(&["1".into(), "12".into(), "0".into()])
                .unwrap();
        }
        let text = String::from_utf8(rejected.finish().unwrap()).unwrap();
        assert_eq!(text.matches("INSERT INTO").count(), 2);
        assert!(text.contains("(1, '12', 0)"));
    }
    #[test]
    fn mysql_ddl_is_explicit_and_preserves_schema_types() {
        let schema=Schema::select("COLUMNS\nint ID\nint Small\nint Flags\nint Big\nfloat Rate\nstring Name\nint Values\n\nBUILD 1.2.3.4\n$id$ID<u32>\nSmall<8>\nFlags<u16>\nBig<u64>\nRate\nName\nValues<32>[2]\n",Some("1.2.3.4"),None).unwrap();
        let mut writer = SqlWriter::with_ddl(Vec::new(), &schema, "A`B", true).unwrap();
        writer
            .row(&[
                "4294967295".into(),
                "-128".into(),
                "65535".into(),
                "18446744073709551615".into(),
                "0.5".into(),
                "x".into(),
                "1,2".into(),
            ])
            .unwrap();
        let sql = String::from_utf8(writer.finish().unwrap()).unwrap();
        assert!(sql.starts_with("DROP TABLE IF EXISTS `A``B`;\n\nCREATE TABLE `A``B` ("));
        for expected in [
            "`ID` INT UNSIGNED NOT NULL",
            "`Small` TINYINT",
            "`Flags` SMALLINT UNSIGNED",
            "`Big` BIGINT UNSIGNED",
            "`Rate` FLOAT",
            "`Name` TEXT",
            "`Values` TEXT",
            "PRIMARY KEY (`ID`)",
            "INSERT INTO",
        ] {
            assert!(sql.contains(expected), "{sql}");
        }
        assert!(
            !String::from_utf8(
                SqlWriter::new(Vec::new(), &schema, "T")
                    .unwrap()
                    .finish()
                    .unwrap()
            )
            .unwrap()
            .contains("DROP TABLE")
        );
    }
    #[test]
    fn dbd_build_range_and_typed_csv() {
        let text = "COLUMNS\nint Id\nstring Name\nfloat Value\n\nBUILD 3.0.0.1-3.3.5.12340\n$id$Id<u32>\nName\nValue\n";
        let schema = Schema::select(text, Some("3.1.2.5000"), None).unwrap();
        let mut data = b"WDBC".to_vec();
        for n in [1u32, 3, 12, 5, 7, 1, 2.5f32.to_bits()] {
            data.extend(n.to_le_bytes());
        }
        data.extend(b"\0a;b\0");
        let dbc = Dbc::parse(&data).unwrap();
        let mut out = Vec::new();
        schema.write_dbc_csv(&dbc, &mut out).unwrap();
        assert_eq!(out, b"Id;Name;Value\n7;\"a;b\";2.5\n");
        assert!(Schema::select(text, Some("4.0.0.1"), None).is_err());
    }
}
