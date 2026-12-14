use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

const MAX_MANIFEST_BYTES: u64 = 256 * 1024;

pub fn inspect(directory: &Path) -> Result<Vec<String>, &'static str> {
    if !directory.is_absolute() {
        return Err("missing_manifest");
    }

    let manifest = directory.join(".build.info");
    let metadata =
        fs::symlink_metadata(&manifest).map_err(|e| read_error(e, "missing_manifest"))?;
    if !metadata.is_file() || metadata.len() > MAX_MANIFEST_BYTES {
        return Err("invalid_manifest");
    }

    let data = fs::metadata(directory.join("Data").join("data"))
        .map_err(|e| read_error(e, "missing_data"))?;
    if !data.is_dir() {
        return Err("missing_data");
    }

    let mut bytes = Vec::new();
    File::open(manifest)
        .and_then(|file| file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| "unreadable")?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("invalid_manifest");
    }

    retail_versions(std::str::from_utf8(&bytes).map_err(|_| "invalid_manifest")?)
}

fn read_error(error: io::Error, missing: &'static str) -> &'static str {
    if error.kind() == io::ErrorKind::NotFound {
        missing
    } else {
        "unreadable"
    }
}

fn retail_versions(manifest: &str) -> Result<Vec<String>, &'static str> {
    let mut lines = manifest.trim_start_matches('\u{feff}').lines();
    let header = lines.next().ok_or("invalid_manifest")?;
    let fields: Vec<_> = header
        .split('|')
        .map(|field| field.split('!').next().unwrap_or_default().trim())
        .collect();
    let product = fields
        .iter()
        .position(|&name| name == "Product")
        .ok_or("invalid_manifest")?;
    let version = fields
        .iter()
        .position(|&name| name == "Version")
        .ok_or("invalid_manifest")?;

    let mut versions = Vec::new();
    for line in lines
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let values: Vec<_> = line.split('|').map(str::trim).collect();
        if values.len() != fields.len() {
            return Err("invalid_manifest");
        }
        if values[product] == "wow" {
            let value = values[version];
            if value.is_empty()
                || !value
                    .split('.')
                    .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
            {
                return Err("invalid_manifest");
            }
            if !versions.iter().any(|existing| existing == value) {
                versions.push(value.to_owned());
            }
        }
    }
    if versions.is_empty() {
        return Err("unsupported_product");
    }
    Ok(versions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_retail_from_typed_crlf_manifest() {
        let manifest = "\u{feff}Version!STRING:0|Product!STRING:0\r\n12.0.1.12345|wow\r\n4.4.2.0|wow_classic\r\n12.0.1.12345|wow\r\n";
        assert_eq!(
            retail_versions(manifest),
            Ok(vec!["12.0.1.12345".to_string()])
        );
    }

    #[test]
    fn rejects_bad_header_rows_and_classic_only() {
        assert_eq!(retail_versions("Version\n12.0.1"), Err("invalid_manifest"));
        assert_eq!(
            retail_versions("Product|Version\nwow"),
            Err("invalid_manifest")
        );
        assert_eq!(
            retail_versions("Product|Version\nwow|"),
            Err("invalid_manifest")
        );
        assert_eq!(
            retail_versions("Product|Version\nwow_classic|4.4.2.0"),
            Err("unsupported_product")
        );
    }

    #[test]
    fn checks_expected_installation_layout() {
        let root = std::env::temp_dir().join(format!("wow-export-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        assert_eq!(inspect(&root), Err("missing_manifest"));
        fs::write(
            root.join(".build.info"),
            "Product|Version\nwow|12.0.1.12345\n",
        )
        .unwrap();
        assert_eq!(inspect(&root), Err("missing_data"));
        fs::create_dir_all(root.join("Data/data")).unwrap();
        assert_eq!(inspect(&root), Ok(vec!["12.0.1.12345".to_string()]));
        fs::remove_dir_all(root).unwrap();
    }
}
