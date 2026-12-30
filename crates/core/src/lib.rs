//! UI-independent World of Warcraft metadata and resource formats.

pub mod blp;
pub mod catalog;
pub mod character_skin;
pub mod customization;
pub mod dbd;
pub mod encounters;
pub mod mesh_export;
pub mod model;
pub mod table_data;
pub mod terrain;
pub mod texture_atlas;
pub mod wdc;
pub mod zone;

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const MAX_BUILD_INFO_BYTES: u64 = 1024 * 1024;

/// Product and client version recorded by Battle.net.
#[derive(Debug, PartialEq, Eq)]
pub struct BuildInfo {
    pub product: String,
    pub version: String,
    /// Optional full hexadecimal build configuration key.
    pub build_key: Option<String>,
    /// Optional full hexadecimal CDN configuration key.
    pub cdn_key: Option<String>,
}

/// Read only the installation's .build.info, not the game archives.
pub fn read_build_info(installation: &Path) -> io::Result<Vec<BuildInfo>> {
    let mut contents = String::new();
    File::open(installation.join(".build.info"))?
        .take(MAX_BUILD_INFO_BYTES + 1)
        .read_to_string(&mut contents)?;
    if contents.len() as u64 > MAX_BUILD_INFO_BYTES {
        return Err(invalid("build manifest exceeds 1 MiB"));
    }
    parse_build_info(&contents)
}

/// Parse product/version columns from a pipe-delimited Battle.net manifest.
pub fn parse_build_info(contents: &str) -> io::Result<Vec<BuildInfo>> {
    let mut lines = contents.trim_start_matches('\u{feff}').lines();
    let header = lines
        .next()
        .ok_or_else(|| invalid("empty build manifest"))?;
    let fields: Vec<_> = header
        .split('|')
        .map(|field| field.split('!').next().unwrap_or("").trim())
        .collect();
    let column = |name| {
        fields
            .iter()
            .position(|field| *field == name)
            .ok_or_else(|| invalid("missing Product or Version column"))
    };
    let product = column("Product")?;
    let version = column("Version")?;
    let build_key = fields.iter().position(|field| *field == "Build Key");
    let cdn_key = fields.iter().position(|field| *field == "CDN Key");

    let mut builds = Vec::new();
    for line in lines.filter(|line| !line.trim().is_empty() && !line.starts_with('#')) {
        let values: Vec<_> = line.split('|').collect();
        if values.len() != fields.len()
            || values[product].trim().is_empty()
            || values[version].trim().is_empty()
        {
            return Err(invalid("malformed build manifest row"));
        }
        builds.push(BuildInfo {
            product: values[product].trim().to_owned(),
            version: values[version].trim().to_owned(),
            build_key: build_key
                .map(|index| values[index].trim())
                .filter(|value| !value.is_empty())
                .map(str::to_owned),
            cdn_key: cdn_key
                .map(|index| values[index].trim())
                .filter(|value| !value.is_empty())
                .map(str::to_owned),
        });
    }
    if builds.is_empty() {
        return Err(invalid("no builds found in manifest"));
    }
    Ok(builds)
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_battle_net_manifest_and_rejects_invalid_input() {
        let input = "\u{feff}Version!STRING:0|Active!DEC:1|Product!STRING:0\r\n# comment\r\n11.2.0.12345|1|wow\r\n\r\n4.4.2.12345|0|wow_classic";
        assert_eq!(
            parse_build_info(input).expect("valid manifest"),
            [
                BuildInfo {
                    product: "wow".into(),
                    version: "11.2.0.12345".into(),
                    build_key: None,
                    cdn_key: None
                },
                BuildInfo {
                    product: "wow_classic".into(),
                    version: "4.4.2.12345".into(),
                    build_key: None,
                    cdn_key: None
                },
            ],
        );
        let with_keys = parse_build_info("Product|Version|Build Key!HEX:16|CDN Key!HEX:16\nwow|1.0|aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa|bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb").unwrap();
        assert_eq!(
            with_keys[0].build_key.as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(
            with_keys[0].cdn_key.as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
        for malformed in [
            "",
            "Product!STRING:0",
            "Product|Version\nwow",
            "Product|Version\nwow|",
            "Product|Version\n",
        ] {
            assert!(parse_build_info(malformed).is_err(), "{malformed:?}");
        }
    }

    #[test]
    fn reads_a_synthetic_installation_and_rejects_large_manifests() -> io::Result<()> {
        let directory = std::env::temp_dir().join(format!("wow-export-{}", std::process::id()));
        std::fs::create_dir(&directory)?;
        let manifest = directory.join(".build.info");
        let result = (|| -> io::Result<()> {
            assert_eq!(
                read_build_info(&directory).unwrap_err().kind(),
                io::ErrorKind::NotFound
            );
            std::fs::write(&manifest, "Product|Version\nwow|11.2.0.12345\n")?;
            assert_eq!(read_build_info(&directory)?[0].product, "wow");
            File::options()
                .write(true)
                .open(&manifest)?
                .set_len(MAX_BUILD_INFO_BYTES + 1)?;
            assert_eq!(
                read_build_info(&directory).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            Ok(())
        })();
        if manifest.exists() {
            std::fs::remove_file(manifest)?;
        }
        std::fs::remove_dir(directory)?;
        result
    }
}
pub mod terrain_liquid;
pub mod terrain_scene;
pub mod terrain_texture;
