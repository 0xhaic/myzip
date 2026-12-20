use crate::models::{ArchiveEntry, ArchiveError, ConflictPolicy};
use std::path::{Path, PathBuf};

/// macOS metadata patterns excluded when `exclude_macos_junk` is enabled.
pub const MACOS_JUNK_EXCLUDE_PATTERNS: &[&str] = &[".DS_Store", "._*", "__MACOSX"];

/// Return 7-Zip `-xr!...` exclusion arguments for macOS junk files.
pub fn macos_junk_exclude_args() -> Vec<String> {
    MACOS_JUNK_EXCLUDE_PATTERNS
        .iter()
        .map(|pat| format!("-xr!{pat}"))
        .collect()
}

/// Returns `true` if the archive-relative path represents macOS metadata junk
/// (`.DS_Store`, AppleDouble `._*`, or `__MACOSX` directory/children).
pub fn is_macos_junk(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    for seg in normalized.split('/').filter(|s| !s.is_empty()) {
        if seg == ".DS_Store" || seg == "__MACOSX" {
            return true;
        }
        if seg.starts_with("._") && seg.len() > 2 {
            return true;
        }
    }
    false
}

/// Validate a single archive entry path against Zip Slip / path traversal attacks.
///
/// Rejects:
/// - Empty paths or NUL/control characters
/// - Absolute Unix/UNC paths (`/foo`, `\foo`)
/// - Windows drive-letter paths (`C:\foo`, `C:/foo`)
/// - Any parent-directory traversal component (`..`)
///
/// Returns a clean normalized relative forward-slash path on success.
pub fn validate_entry_path(raw: &str) -> Result<String, ArchiveError> {
    if raw.is_empty() {
        return Err(ArchiveError::UnsafePath {
            path: raw.to_string(),
            reason: "路径为空".to_string(),
        });
    }
    if raw.bytes().any(|b| b == 0 || b < 0x20) {
        return Err(ArchiveError::UnsafePath {
            path: raw.to_string(),
            reason: "路径包含非法控制字符".to_string(),
        });
    }

    let replaced = raw.replace('\\', "/");
    if replaced.starts_with('/') {
        return Err(ArchiveError::UnsafePath {
            path: raw.to_string(),
            reason: "禁止使用绝对路径".to_string(),
        });
    }

    let bytes = replaced.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(ArchiveError::UnsafePath {
            path: raw.to_string(),
            reason: "禁止包含驱动器盘符路径".to_string(),
        });
    }

    let mut clean_parts: Vec<&str> = Vec::new();
    for part in replaced.split('/') {
        match part {
            "" | "." => continue,
            ".." => {
                return Err(ArchiveError::UnsafePath {
                    path: raw.to_string(),
                    reason: "禁止包含上级目录遍历 (..)".to_string(),
                });
            }
            segment => clean_parts.push(segment),
        }
    }

    if clean_parts.is_empty() {
        return Err(ArchiveError::UnsafePath {
            path: raw.to_string(),
            reason: "规范化后路径为空".to_string(),
        });
    }

    Ok(clean_parts.join("/"))
}

/// Validate that a symbolic link target does not escape the extraction root.
pub fn validate_symlink_target(entry_path: &str, target: &str) -> Result<(), ArchiveError> {
    if target.is_empty() {
        return Ok(());
    }
    if target.bytes().any(|b| b == 0 || b < 0x20) {
        return Err(ArchiveError::UnsafePath {
            path: entry_path.to_string(),
            reason: format!("软链接目标包含非法控制字符: {target}"),
        });
    }

    let normalized_target = target.replace('\\', "/");
    if normalized_target.starts_with('/') {
        return Err(ArchiveError::UnsafePath {
            path: entry_path.to_string(),
            reason: format!("禁止指向绝对路径的软链接: {target}"),
        });
    }

    let bytes = normalized_target.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(ArchiveError::UnsafePath {
            path: entry_path.to_string(),
            reason: format!("禁止指向驱动器路径的软链接: {target}"),
        });
    }

    let clean_entry = validate_entry_path(entry_path)?;
    // Parent depth of the symlink inside the extraction root.
    let mut depth: usize = clean_entry.rsplit_once('/').map_or(0, |(parent, _)| {
        parent.split('/').filter(|s| !s.is_empty()).count()
    });

    for seg in normalized_target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if depth == 0 {
                    return Err(ArchiveError::UnsafePath {
                        path: entry_path.to_string(),
                        reason: format!("软链接目标越出解压根目录: {target}"),
                    });
                }
                depth -= 1;
            }
            _ => depth += 1,
        }
    }

    Ok(())
}

/// Validate that a hard link target does not escape the extraction root.
///
/// TAR hard link targets are archive-root-relative, so any absolute path, drive prefix,
/// control character, or `..` traversal component is rejected.
pub fn validate_hardlink_target(entry_path: &str, target: &str) -> Result<(), ArchiveError> {
    if target.is_empty() {
        return Ok(());
    }
    validate_entry_path(target).map_err(|err| match err {
        ArchiveError::UnsafePath { reason, .. } => ArchiveError::UnsafePath {
            path: entry_path.to_string(),
            reason: format!("不安全的硬链接目标 ({target}): {reason}"),
        },
        other => other,
    })?;
    Ok(())
}

/// Validate all entries in an archive before extracting.
pub fn validate_entries_for_extraction(entries: &[ArchiveEntry]) -> Result<(), ArchiveError> {
    for entry in entries {
        validate_entry_path(&entry.path)?;
        if entry.is_symlink {
            if let Some(target) = &entry.symlink_target {
                validate_symlink_target(&entry.path, target)?;
            }
        }
        if let Some(target) = &entry.hardlink_target {
            validate_hardlink_target(&entry.path, target)?;
        }
    }
    Ok(())
}

/// Split filename into `(stem, ext_with_dot)` preserving compound `.tar.*` and split-volume `.001` extensions.
pub fn split_stem_and_ext(file_name: &str) -> (&str, &str) {
    // Handle multi-volume split suffixes like `backup.7z.001` or `archive.tar.gz.001`.
    let base_end = if let Some(dot_idx) = file_name.rfind('.') {
        let suffix = &file_name[dot_idx + 1..];
        if dot_idx > 0 && suffix.len() == 3 && suffix.chars().all(|c| c.is_ascii_digit()) {
            let before_vol = &file_name[..dot_idx];
            if before_vol.contains('.') {
                dot_idx
            } else {
                file_name.len()
            }
        } else {
            file_name.len()
        }
    } else {
        file_name.len()
    };

    let base_name = &file_name[..base_end];
    let lower = base_name.to_ascii_lowercase();
    for compound in [
        ".tar.gz",
        ".tar.xz",
        ".tar.bz2",
        ".tar.zst",
        ".tar.lz",
        ".tar.lzma",
    ] {
        if lower.ends_with(compound) && base_name.len() > compound.len() {
            let split_at = base_name.len() - compound.len();
            return (&file_name[..split_at], &file_name[split_at..]);
        }
    }

    if let Some(idx) = base_name.rfind('.') {
        if idx > 0 {
            return (&file_name[..idx], &file_name[idx..]);
        }
    }
    (file_name, "")
}

/// Resolve a destination path conflict according to `ConflictPolicy`.
///
/// - `Overwrite`: returns `Some(target.to_path_buf())`
/// - `Skip`: returns `None` if `target` already exists, else `Some(target.to_path_buf())`
/// - `AutoRename`: returns `target` if unused, else `stem (1).ext`, `stem (2).ext`, ...
pub fn resolve_conflict_path(target: &Path, policy: ConflictPolicy) -> Option<PathBuf> {
    match policy {
        ConflictPolicy::Overwrite => Some(target.to_path_buf()),
        ConflictPolicy::Skip => {
            if target.exists() {
                None
            } else {
                Some(target.to_path_buf())
            }
        }
        ConflictPolicy::AutoRename => {
            if !target.exists() {
                return Some(target.to_path_buf());
            }
            let parent = target.parent().unwrap_or_else(|| Path::new(""));
            let file_name = target
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("output");
            let (stem, ext) = split_stem_and_ext(file_name);

            for idx in 1u32..=10_000 {
                let candidate = parent.join(format!("{stem} ({idx}){ext}"));
                if !candidate.exists() {
                    return Some(candidate);
                }
            }
            Some(parent.join(format!("{stem} (copy){ext}")))
        }
    }
}

/// Redact password arguments (`-p...`) before logging or returning command diagnostics.
pub fn redact_sensitive_args(args: &[String]) -> Vec<String> {
    args.iter()
        .map(|arg| {
            if arg.starts_with("-p") {
                "-p***".to_string()
            } else {
                arg.clone()
            }
        })
        .collect()
}

/// Scrub any known password literal from diagnostic strings before surfacing them.
pub fn sanitize_error_text(text: &str, password: Option<&str>) -> String {
    match password {
        Some(pw) if !pw.is_empty() => text.replace(pw, "***"),
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zip_slip_vectors() {
        assert!(validate_entry_path("../evil.txt").is_err());
        assert!(validate_entry_path("a/../../evil.txt").is_err());
        assert!(validate_entry_path("/etc/passwd").is_err());
        assert!(validate_entry_path("\\Windows\\System32\\cmd.exe").is_err());
        assert!(validate_entry_path("C:\\evil.txt").is_err());
        assert!(validate_entry_path("a/b\0c.txt").is_err());
        assert_eq!(validate_entry_path("./foo/bar.txt").unwrap(), "foo/bar.txt");
        assert_eq!(validate_entry_path("dir\\sub\\file.rs").unwrap(), "dir/sub/file.rs");
    }

    #[test]
    fn validates_symlink_targets() {
        assert!(validate_symlink_target("a/b/link", "../file.txt").is_ok());
        assert!(validate_symlink_target("a/b/link", "../../file.txt").is_ok());
        assert!(validate_symlink_target("a/b/link", "../../../etc/passwd").is_err());
        assert!(validate_symlink_target("link", "../outside").is_err());
        assert!(validate_symlink_target("a/link", "/etc/passwd").is_err());
    }

    #[test]
    fn detects_macos_junk() {
        assert!(is_macos_junk(".DS_Store"));
        assert!(is_macos_junk("folder/.DS_Store"));
        assert!(is_macos_junk("__MACOSX/folder/._file.txt"));
        assert!(is_macos_junk("dir/._icon.png"));
        assert!(!is_macos_junk("dir/.gitignore"));
        assert!(!is_macos_junk("dir/file.txt"));
    }

    #[test]
    fn validates_hardlink_targets_and_split_stems() {
        assert!(validate_hardlink_target("sub/hl", "dir/file.txt").is_ok());
        assert!(validate_hardlink_target("sub/hl", "/etc/passwd").is_err());
        assert!(validate_hardlink_target("sub/hl", "../outside.txt").is_err());

        assert_eq!(split_stem_and_ext("backup.7z.001"), ("backup", ".7z.001"));
        assert_eq!(
            split_stem_and_ext("archive.tar.gz.001"),
            ("archive", ".tar.gz.001")
        );
        assert_eq!(split_stem_and_ext("notes.txt"), ("notes", ".txt"));
    }

    #[test]
    fn redacts_password_args() {
        let args = vec![
            "x".to_string(),
            "-pMySecret!".to_string(),
            "-y".to_string(),
        ];
        assert_eq!(redact_sensitive_args(&args), vec!["x", "-p***", "-y"]);
        assert_eq!(
            sanitize_error_text("failed with MySecret! here", Some("MySecret!")),
            "failed with *** here"
        );
    }
}
