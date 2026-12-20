use crate::models::{ArchiveEntry, ArchiveFormat, ArchiveInfo, ArchiveListing};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Parsed archive header metadata from the `--` section of `7zz l -slt`.
#[derive(Debug, Clone, Default)]
pub struct ParsedHeader {
    pub path: Option<String>,
    pub raw_type: Option<String>,
    pub physical_size: Option<u64>,
    pub headers_size: Option<u64>,
    pub method: Option<String>,
    pub solid: bool,
    pub blocks: Option<u32>,
    pub comment: Option<String>,
    pub encrypted_headers_hint: bool,
}

/// Parse key-value output from `7zz l -slt` or `7zz l -slt -ba`.
///
/// Supports both:
/// - Full `7zz l -slt` output (containing `--` archive metadata block and `----------` entry divider)
/// - Bare `7zz l -slt -ba` output (entry blocks only)
pub fn parse_slt_output(
    stdout: &str,
    archive_path: &Path,
    fallback_physical_size: Option<u64>,
    headers_encrypted: bool,
) -> ArchiveListing {
    let normalized = stdout.replace("\r\n", "\n");

    let (header, entries_section) = split_header_and_entries(&normalized);
    let entries = parse_entry_blocks(entries_section);

    let mut uncompressed_size: u64 = 0;
    let mut summed_packed: u64 = 0;
    let mut file_count: usize = 0;
    let mut folder_count: usize = 0;
    let mut any_encrypted = headers_encrypted || header.encrypted_headers_hint;

    for e in &entries {
        if e.is_dir {
            folder_count += 1;
        } else {
            file_count += 1;
            uncompressed_size = uncompressed_size.saturating_add(e.size);
            if let Some(p) = e.packed_size {
                summed_packed = summed_packed.saturating_add(p);
            }
        }
        if e.encrypted {
            any_encrypted = true;
        }
    }

    let physical_size = header
        .physical_size
        .or(fallback_physical_size)
        .or_else(|| std::fs::metadata(archive_path).ok().map(|m| m.len()))
        .unwrap_or(0);

    let raw_type = header.raw_type.clone().unwrap_or_else(|| {
        ArchiveFormat::from_path(archive_path)
            .display_name()
            .to_ascii_lowercase()
    });
    let format = ArchiveFormat::from_7z_type(&raw_type, Some(archive_path));

    let packed_size = if summed_packed > 0 {
        summed_packed
    } else {
        physical_size
    };

    let info = ArchiveInfo {
        path: archive_path.to_path_buf(),
        format: format.clone(),
        raw_type,
        physical_size,
        headers_size: header.headers_size,
        uncompressed_size,
        packed_size,
        file_count,
        folder_count,
        solid: header.solid,
        blocks: header.blocks,
        method: header.method.or_else(|| {
            entries
                .iter()
                .find_map(|e| e.method.clone())
        }),
        is_encrypted: any_encrypted,
        headers_encrypted: headers_encrypted || header.encrypted_headers_hint,
        is_compound_tar: format.is_compound_tar(),
        comment: header.comment,
    };

    ArchiveListing { info, entries }
}

/// Split full `l -slt` output into parsed archive metadata and the entries substring.
/// If no `----------` marker exists (as in `l -slt -ba`), treats the entire text as entries.
fn split_header_and_entries(text: &str) -> (ParsedHeader, &str) {
    let mut header = ParsedHeader::default();

    // Locate the `----------` separator line between archive header and entry list.
    let mut divider_start = None;
    let mut divider_end = None;
    let mut offset = 0usize;

    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed == "----------" {
            divider_start = Some(offset);
            divider_end = Some(offset + line.len());
            break;
        }
        offset += line.len();
    }

    let Some(div_start) = divider_start else {
        // Bare `-ba` output (entries only) or headerless stream.
        return (header, text);
    };

    let header_slice = &text[..div_start];
    let entries_slice = &text[divider_end.unwrap_or(text.len())..];

    // Find the last `--` marker in header_slice (7-Zip prints `--` right before archive metadata).
    let meta_block = header_slice
        .rsplit_once("\n--\n")
        .map(|(_, after)| after)
        .or_else(|| header_slice.strip_prefix("--\n"))
        .unwrap_or(header_slice);

    let fields = parse_kv_block(meta_block);
    header.path = non_empty(fields.get("Path"));
    header.raw_type = non_empty(fields.get("Type"));
    header.physical_size = fields.get("Physical Size").and_then(|v| v.parse::<u64>().ok());
    header.headers_size = fields.get("Headers Size").and_then(|v| v.parse::<u64>().ok());
    header.method = non_empty(fields.get("Method"));
    header.solid = fields.get("Solid").map(|v| v == "+").unwrap_or(false);
    header.blocks = fields.get("Blocks").and_then(|v| v.parse::<u32>().ok());
    header.comment = non_empty(fields.get("Comment"));

    if let Some(method) = &header.method {
        let upper = method.to_ascii_uppercase();
        if upper.contains("7ZAES") || upper.contains("AES") {
            header.encrypted_headers_hint = true;
        }
    }

    (header, entries_slice)
}

/// Parse one or more blank-line-delimited `Key = Value` blocks into `ArchiveEntry` items.
pub fn parse_entry_blocks(entries_text: &str) -> Vec<ArchiveEntry> {
    let mut entries = Vec::new();
    let mut current_block = String::new();

    for line in entries_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !current_block.is_empty() {
                if let Some(entry) = build_entry(&parse_kv_block(&current_block)) {
                    entries.push(entry);
                }
                current_block.clear();
            }
        } else {
            current_block.push_str(line);
            current_block.push('\n');
        }
    }

    if !current_block.is_empty() {
        if let Some(entry) = build_entry(&parse_kv_block(&current_block)) {
            entries.push(entry);
        }
    }

    entries
}

fn parse_kv_block(block: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut last_key: Option<String> = None;

    for line in block.lines() {
        if let Some((k, v)) = line.split_once(" = ") {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            last_key = Some(key.clone());
            map.insert(key, val);
        } else if let Some(k) = line.strip_suffix(" =") {
            let key = k.trim().to_string();
            last_key = Some(key.clone());
            map.insert(key, String::new());
        } else if let Some(ref key) = last_key {
            // Multiline field (e.g. Comment)
            if key == "Comment" {
                if let Some(existing) = map.get_mut(key) {
                    if !existing.is_empty() {
                        existing.push('\n');
                    }
                    existing.push_str(line);
                }
            }
        }
    }

    map
}

fn non_empty(val: Option<&String>) -> Option<String> {
    val.map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

/// Normalize entry path for display/tree while deliberately preserving dangerous
/// prefixes (`/` or `..`) so `security::validate_entry_path` catches Zip Slip vectors.
fn normalize_entry_path(raw: &str) -> String {
    let mut p = raw.replace('\\', "/");
    while let Some(stripped) = p.strip_prefix("./") {
        p = stripped.to_string();
    }
    while p.len() > 1 && p.ends_with('/') {
        p.pop();
    }
    p
}

fn build_entry(fields: &HashMap<String, String>) -> Option<ArchiveEntry> {
    let raw_path = non_empty(fields.get("Path"))?;
    let path = normalize_entry_path(&raw_path);
    if path.is_empty() || path == "." {
        return None;
    }

    let folder_flag = fields.get("Folder").map(|s| s.as_str());
    let attributes = non_empty(fields.get("Attributes")).or_else(|| non_empty(fields.get("Mode")));
    let symlink_target = non_empty(fields.get("Symbolic Link"));
    let hardlink_target = non_empty(fields.get("Hard Link"));

    let is_symlink = symlink_target.is_some()
        || attributes
            .as_deref()
            .map(attributes_indicate_symlink)
            .unwrap_or(false);

    let is_dir = match folder_flag {
        Some("+") => true,
        Some("-") => false,
        _ => {
            !is_symlink
                && (raw_path.ends_with('/')
                    || raw_path.ends_with('\\')
                    || attributes
                        .as_deref()
                        .map(attributes_indicate_dir)
                        .unwrap_or(false))
        }
    };

    let size = fields
        .get("Size")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);

    let packed_size = fields
        .get("Packed Size")
        .and_then(|v| v.parse::<u64>().ok());

    let modified = non_empty(fields.get("Modified")).map(|m| clean_timestamp(&m));
    let crc = non_empty(fields.get("CRC"));
    let method = non_empty(fields.get("Method"));
    let encrypted = fields.get("Encrypted").map(|v| v == "+").unwrap_or(false);
    let block = fields.get("Block").and_then(|v| v.parse::<u32>().ok());

    let (parent_path, name) = match path.rsplit_once('/') {
        Some((parent, leaf)) => (parent.to_string(), leaf.to_string()),
        None => (String::new(), path.clone()),
    };

    let extension = if is_dir {
        None
    } else {
        Path::new(&name)
            .extension()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase())
    };

    Some(ArchiveEntry {
        path,
        name,
        parent_path,
        is_dir,
        is_symlink,
        symlink_target,
        hardlink_target,
        size,
        packed_size,
        modified,
        crc,
        attributes,
        method,
        encrypted,
        block,
        extension,
    })
}

fn attributes_indicate_dir(attr: &str) -> bool {
    let trimmed = attr.trim();
    if trimmed.is_empty() {
        return false;
    }
    // 7z style: "D drwxr-xr-x" or "D...."
    // tar/unix mode style: "drwxr-xr-x"
    if trimmed.starts_with('D') || trimmed.starts_with('d') {
        return true;
    }
    trimmed
        .split_whitespace()
        .any(|tok| tok.len() >= 10 && tok.starts_with('d'))
}

fn attributes_indicate_symlink(attr: &str) -> bool {
    let trimmed = attr.trim();
    if trimmed.starts_with('l') && trimmed.len() >= 10 {
        return true;
    }
    trimmed
        .split_whitespace()
        .any(|tok| tok.len() >= 10 && tok.starts_with('l'))
}

/// Strip sub-second nanoseconds from 7-Zip timestamps (`2026-12-20 00:34:14.7112760` -> `2026-12-20 00:34:14`).
fn clean_timestamp(raw: &str) -> String {
    match raw.split_once('.') {
        Some((prefix, _)) => prefix.to_string(),
        None => raw.to_string(),
    }
}

/// Helper to build an `ArchiveInfo` for a compound tar archive by merging outer layer metadata
/// (format, physical size, headers size) with inner tar listing entries.
pub fn merge_compound_tar_listing(
    archive_path: &Path,
    outer_listing: &ArchiveListing,
    mut inner_tar_listing: ArchiveListing,
) -> ArchiveListing {
    let format = ArchiveFormat::from_path(archive_path);
    inner_tar_listing.info.path = PathBuf::from(archive_path);
    inner_tar_listing.info.format = format.clone();
    inner_tar_listing.info.raw_type = format.display_name().to_ascii_lowercase();
    inner_tar_listing.info.physical_size = outer_listing.info.physical_size;
    inner_tar_listing.info.headers_size = outer_listing.info.headers_size;
    inner_tar_listing.info.packed_size = outer_listing.info.physical_size;
    inner_tar_listing.info.is_compound_tar = true;
    if inner_tar_listing.info.method.is_none() {
        inner_tar_listing.info.method = Some(match format {
            ArchiveFormat::TarGz => "TAR + GZIP".to_string(),
            ArchiveFormat::TarXz => "TAR + XZ".to_string(),
            ArchiveFormat::TarBz2 => "TAR + BZIP2".to_string(),
            ArchiveFormat::TarZst => "TAR + ZSTD".to_string(),
            _ => "TAR".to_string(),
        });
    }
    inner_tar_listing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_7z_slt_output() {
        let sample = r#"
7-Zip (z) 26.06 (arm64) : Copyright (c) 1999-2026 Igor Pavlov : 2026-11-06

Listing archive: /tmp/demo.7z

--
Path = /tmp/demo.7z
Type = 7z
Physical Size = 260
Headers Size = 215
Method = LZMA2:12
Solid = +
Blocks = 1

----------
Path = src
Size = 0
Packed Size = 0
Modified = 2026-12-20 00:34:14.7112760
Attributes = D drwxr-xr-x
CRC = 
Encrypted = -
Method = 
Block = 

Path = src/hello.txt
Size = 1200
Packed Size = 45
Modified = 2026-12-20 00:34:14.7110008
Attributes = A -rw-r--r--
CRC = 5DB0F92E
Encrypted = +
Method = LZMA2:12 7zAES
Block = 0
"#;

        let listing = parse_slt_output(sample, Path::new("/tmp/demo.7z"), None, false);
        assert_eq!(listing.info.format, ArchiveFormat::SevenZ);
        assert_eq!(listing.info.physical_size, 260);
        assert_eq!(listing.info.headers_size, Some(215));
        assert!(listing.info.solid);
        assert_eq!(listing.info.blocks, Some(1));
        assert!(listing.info.is_encrypted);
        assert_eq!(listing.info.file_count, 1);
        assert_eq!(listing.info.folder_count, 1);
        assert_eq!(listing.entries.len(), 2);

        let dir = &listing.entries[0];
        assert!(dir.is_dir);
        assert_eq!(dir.path, "src");

        let file = &listing.entries[1];
        assert!(!file.is_dir);
        assert!(file.encrypted);
        assert_eq!(file.name, "hello.txt");
        assert_eq!(file.parent_path, "src");
        assert_eq!(file.extension.as_deref(), Some("txt"));
        assert_eq!(file.modified.as_deref(), Some("2026-12-20 00:34:14"));
        assert_eq!(file.crc.as_deref(), Some("5DB0F92E"));
    }

    #[test]
    fn parses_bare_ba_output_with_symlink() {
        let sample = r#"Path = src/sym.bin
Folder = -
Size = 7
Packed Size = 0
Modified = 2026-12-20 00:34:28
Mode = lrwxr-xr-x
Symbolic Link = big.bin
"#;
        let listing = parse_slt_output(sample, Path::new("/tmp/test.tar"), Some(1024), false);
        assert_eq!(listing.entries.len(), 1);
        let e = &listing.entries[0];
        assert!(e.is_symlink);
        assert!(!e.is_dir);
        assert_eq!(e.symlink_target.as_deref(), Some("big.bin"));
    }
}
