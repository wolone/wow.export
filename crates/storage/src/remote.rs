//! CDN discovery, bounded HTTP transfers and remote archive indexes.

use crate::{
    invalid,
    local::{Key, parse_key},
};
use std::{
    collections::HashMap,
    io::{self, Read},
    time::Duration,
};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

const MAX_DESCRIPTOR_BYTES: usize = 1024 * 1024;

/// Selected Blizzard CDN build metadata and ordered HTTPS content bases.
#[derive(Debug)]
pub struct RemoteSelection {
    pub product: String,
    pub region: String,
    pub version: String,
    pub build_key: Key,
    pub cdn_key: Key,
    pub bases: Vec<String>,
}

impl RemoteSelection {
    /// Read version and CDN metadata, not game archive content.
    pub fn discover(product: &str, region: &str) -> io::Result<Self> {
        let patch = patch_base(product, region)?;
        let agent = https_agent();
        let versions = get_bytes(
            &agent,
            &format!("{patch}/versions"),
            None,
            MAX_DESCRIPTOR_BYTES,
        )?;
        let cdns = get_bytes(&agent, &format!("{patch}/cdns"), None, MAX_DESCRIPTOR_BYTES)?;
        let text =
            |bytes| std::str::from_utf8(bytes).map_err(|_| invalid("invalid UTF-8 CDN descriptor"));
        parse_selection(product, region, text(&versions)?, text(&cdns)?)
    }
}

/// Offset and encoded byte length of a key within a CDN archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveRange {
    pub offset: u32,
    pub size: u32,
}

fn https_agent() -> Agent {
    Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(45)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent()
}

fn patch_base(product: &str, region: &str) -> io::Result<String> {
    if product.is_empty()
        || !product
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(invalid("invalid CDN product"));
    }
    let host = match region {
        "cn" => "cn.version.battlenet.com.cn".to_owned(),
        "us" | "eu" | "kr" | "tw" => format!("{region}.version.battle.net"),
        _ => return Err(invalid("unsupported CDN region")),
    };
    Ok(format!("https://{host}/{product}"))
}

fn parse_selection(
    product: &str,
    region: &str,
    versions: &str,
    cdns: &str,
) -> io::Result<RemoteSelection> {
    patch_base(product, region)?;
    let version = matching_record(versions, "Region", region)?;
    let cdn = matching_record(cdns, "Name", region)?;
    let path = field(&cdn, "Path")?;
    if path.split('/').any(|component| {
        component.is_empty()
            || !component
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    }) {
        return Err(invalid("invalid CDN content path"));
    }
    let mut bases = Vec::new();
    for host in field(&cdn, "Hosts")?.split_ascii_whitespace() {
        if !host.contains('.')
            || host.split('.').any(|component| {
                component.is_empty()
                    || !component
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            })
            || host.parse::<std::net::IpAddr>().is_ok()
        {
            continue;
        }
        let base = format!("https://{host}/{path}/");
        if !bases.contains(&base) {
            bases.push(base);
        }
    }
    if bases.is_empty() {
        return Err(invalid("no valid CDN HTTPS hosts"));
    }
    Ok(RemoteSelection {
        product: product.to_owned(),
        region: region.to_owned(),
        version: field(&version, "VersionsName")?.to_owned(),
        build_key: parse_key(field(&version, "BuildConfig")?)?,
        cdn_key: parse_key(field(&version, "CDNConfig")?)?,
        bases,
    })
}

fn matching_record<'a>(
    text: &'a str,
    column: &str,
    expected: &str,
) -> io::Result<HashMap<&'a str, &'a str>> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let header = lines
        .next()
        .ok_or_else(|| invalid("empty CDN descriptor"))?;
    let headers: Vec<_> = header
        .split('|')
        .map(|value| value.split('!').next().unwrap_or("").trim())
        .collect();
    let selected = headers
        .iter()
        .position(|value| *value == column)
        .ok_or_else(|| invalid("missing region column in CDN descriptor"))?;
    for line in lines
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let values: Vec<_> = line.split('|').collect();
        if values.len() != headers.len() {
            continue;
        }
        if values[selected] == expected {
            return Ok(headers.iter().copied().zip(values).collect());
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "region not present in CDN descriptor",
    ))
}

fn field<'a>(record: &HashMap<&str, &'a str>, field: &str) -> io::Result<&'a str> {
    record
        .get(field)
        .copied()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("CDN descriptor missing required field"))
}

/// Read complete CDN index records with checked offsets and a count ceiling.
/// 16 zero bytes may pad a page boundary; the encoded content is later
/// authenticated against its full BLTE key.
pub fn parse_archive_index(
    data: &[u8],
    max_entries: usize,
) -> io::Result<HashMap<Key, ArchiveRange>> {
    let footer = data
        .len()
        .checked_sub(12)
        .ok_or_else(|| invalid("truncated CDN archive index"))?;
    let count = u32::from_le_bytes(
        data[footer..footer + 4]
            .try_into()
            .map_err(|_| invalid("invalid CDN archive count"))?,
    ) as usize;
    if count > max_entries || count.checked_mul(24).is_none_or(|length| length > footer) {
        return Err(invalid("CDN archive index exceeds size or entry limit"));
    }
    let mut remaining = &data[..footer];
    let mut entries = HashMap::new();
    for _ in 0..count {
        let key = loop {
            let (key, tail) = remaining
                .split_at_checked(16)
                .ok_or_else(|| invalid("truncated CDN archive key"))?;
            remaining = tail;
            let key: Key = key
                .try_into()
                .map_err(|_| invalid("invalid CDN archive key"))?;
            if key != [0; 16] {
                break key;
            }
        };
        let (range, tail) = remaining
            .split_at_checked(8)
            .ok_or_else(|| invalid("truncated CDN archive range"))?;
        remaining = tail;
        let size = u32::from_be_bytes(
            range[..4]
                .try_into()
                .map_err(|_| invalid("invalid CDN archive size"))?,
        );
        let offset = u32::from_be_bytes(
            range[4..]
                .try_into()
                .map_err(|_| invalid("invalid CDN archive offset"))?,
        );
        if size == 0 {
            return Err(invalid("empty CDN archive item"));
        }
        entries.insert(key, ArchiveRange { offset, size });
    }
    Ok(entries)
}

fn get_bytes(
    agent: &Agent,
    url: &str,
    range: Option<ArchiveRange>,
    limit: usize,
) -> io::Result<Vec<u8>> {
    let request = agent.get(url);
    let (request, expected_range) = if let Some(range) = range {
        if range.size == 0 || range.size as usize > limit {
            return Err(invalid("CDN range exceeds encoded size limit"));
        }
        let end = u64::from(range.offset) + u64::from(range.size) - 1;
        let range_value = format!("{}-{end}", range.offset);
        (
            request.header("Range", format!("bytes={range_value}")),
            Some((format!("bytes {range_value}/"), range.size as usize)),
        )
    } else {
        (request, None)
    };
    let mut response = request.call().map_err(io::Error::other)?;
    let status = response.status().as_u16();
    if status == 404 {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "CDN object not found",
        ));
    }
    if let Some((prefix, _)) = &expected_range {
        if status != 206
            || !response
                .headers()
                .get("content-range")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with(prefix))
        {
            return Err(invalid("CDN did not honor the exact archive range"));
        }
    } else if status != 200 {
        return Err(io::Error::other(format!("CDN HTTP {status}")));
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit || expected_range.is_some_and(|(_, expected)| bytes.len() != expected) {
        return Err(invalid("CDN body exceeds limit or range is truncated"));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn metadata_and_padded_archive_indexes_are_bounded() {
        let versions = format!(
            "Region!STRING:0|BuildConfig!HEX:16|CDNConfig!HEX:16|VersionsName!STRING:0\nus|{}|{}|11.2.0",
            "01".repeat(16),
            "02".repeat(16)
        );
        let cdns = "Name!STRING:0|Path!STRING:0|Hosts!STRING:0\nus|tpr/wow|cdn.example.org cdn2.example.org cdn.example.org";
        let selection = parse_selection("wow", "us", &versions, cdns).unwrap();
        assert_eq!(selection.build_key, [1; 16]);
        assert_eq!(
            selection.bases,
            [
                "https://cdn.example.org/tpr/wow/",
                "https://cdn2.example.org/tpr/wow/"
            ]
        );
        assert!(parse_selection("../bad", "us", &versions, cdns).is_err());
        assert!(
            parse_selection(
                "wow",
                "us",
                &versions,
                "Name|Path|Hosts\nus|../root|abc.org"
            )
            .is_err()
        );

        let mut archive = Vec::new();
        archive.extend([1; 16]);
        archive.extend(5u32.to_be_bytes());
        archive.extend(10u32.to_be_bytes());
        archive.extend([0; 16]); // page-boundary padding
        archive.extend([2; 16]);
        archive.extend(7u32.to_be_bytes());
        archive.extend(15u32.to_be_bytes());
        archive.extend(2u32.to_le_bytes());
        archive.extend([0; 8]);
        let index = parse_archive_index(&archive, 2).unwrap();
        assert_eq!(
            index[&[2; 16]],
            ArchiveRange {
                offset: 15,
                size: 7
            }
        );
        assert!(parse_archive_index(&archive, 1).is_err());
        assert!(parse_archive_index(&archive[..20], 2).is_err());
    }

    #[test]
    fn http_range_requires_exact_partial_response_and_bounded_body() -> io::Result<()> {
        fn serve(response: &'static [u8]) -> io::Result<String> {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
            let url = format!("http://{}/test", listener.local_addr()?);
            std::thread::spawn(move || {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut request = [0; 4096];
                    let _ = stream.read(&mut request);
                    let _ = stream.write_all(response);
                }
            });
            Ok(url)
        }
        let agent = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(3)))
            .http_status_as_error(false)
            .proxy(None)
            .build()
            .new_agent();
        let range = Some(ArchiveRange { offset: 3, size: 4 });
        let ok = serve(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-6/10\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest")?;
        assert_eq!(get_bytes(&agent, &ok, range, 4)?, b"test");
        let wrong =
            serve(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest")?;
        assert!(get_bytes(&agent, &wrong, range, 4).is_err());
        let oversized =
            serve(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest")?;
        assert!(get_bytes(&agent, &oversized, None, 3).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires public Blizzard metadata network access"]
    fn live_patch_metadata() -> io::Result<()> {
        let region = std::env::var("WOW_EXPORT_CDN_REGION").unwrap_or_else(|_| "us".to_owned());
        let selection = RemoteSelection::discover("wow", &region)?;
        println!(
            "CDN metadata: {} {} {}, {} HTTPS hosts",
            selection.product,
            selection.region,
            selection.version,
            selection.bases.len()
        );
        assert!(!selection.bases.is_empty());
        Ok(())
    }
}
