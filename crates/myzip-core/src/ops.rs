use crate::engine::{classify_7z_error, extract_error_summary, SevenZipEngine};
use crate::models::{
    ArchiveError, ArchiveFormat, ArchiveListing, CancelToken, CompressOptions, ExtractOptions,
    ExtractResult, PreviewResult, ProgressEvent, ProgressPhase, TestResult,
};
use crate::parser::{merge_compound_tar_listing, parse_slt_output};
use crate::security::{
    macos_junk_exclude_args, validate_entries_for_extraction, validate_entry_path,
};
use crate::tree::{analyze_smart_extract, archive_stem};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::NamedTempFile;

/// Default maximum entry size extracted for Quick Preview (16 MiB).
pub const DEFAULT_PREVIEW_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Maximum UTF-8 bytes loaded directly into `PreviewResult::text_preview` (256 KiB).
const MAX_INLINE_TEXT_PREVIEW_BYTES: usize = 256 * 1024;

/// RAII guard that removes a newly created temporary directory unless disarmed on success.
struct TempDirGuard(Option<PathBuf>);

impl TempDirGuard {
    fn new(dir: PathBuf) -> Self {
        Self(Some(dir))
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// RAII guard that removes a brand-new extraction subfolder (one that did not exist before this
/// call) on error or cancellation so failed extractions never leave empty folders or 0-byte
/// placeholder files behind. Pre-existing directories are never touched.
struct NewSubfolderGuard(Option<PathBuf>);

impl NewSubfolderGuard {
    fn new(dir: Option<PathBuf>) -> Self {
        Self(dir)
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for NewSubfolderGuard {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// Ergonomic cloneable service wrapper around `Arc<SevenZipEngine>`.
#[derive(Debug, Clone)]
pub struct ArchiveService {
    engine: Arc<SevenZipEngine>,
}

impl ArchiveService {
    pub fn discover() -> Result<Self, ArchiveError> {
        Ok(Self {
            engine: Arc::new(SevenZipEngine::discover()?),
        })
    }

    pub fn new(engine: Arc<SevenZipEngine>) -> Self {
        Self { engine }
    }

    pub fn engine(&self) -> &SevenZipEngine {
        &self.engine
    }

    pub fn list_archive(
        &self,
        archive_path: &Path,
        password: Option<&str>,
    ) -> Result<ArchiveListing, ArchiveError> {
        list_archive(&self.engine, archive_path, password)
    }

    pub fn extract_archive(
        &self,
        archive_path: &Path,
        options: &ExtractOptions,
        on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
        cancel: Option<&CancelToken>,
    ) -> Result<ExtractResult, ArchiveError> {
        extract_archive(&self.engine, archive_path, options, on_progress, cancel)
    }

    pub fn create_archive(
        &self,
        sources: &[PathBuf],
        output_path: &Path,
        options: &CompressOptions,
        on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
        cancel: Option<&CancelToken>,
    ) -> Result<PathBuf, ArchiveError> {
        create_archive(
            &self.engine,
            sources,
            output_path,
            options,
            on_progress,
            cancel,
        )
    }

    pub fn add_entries(
        &self,
        archive_path: &Path,
        sources: &[PathBuf],
        password: Option<&str>,
        exclude_macos_junk: bool,
        on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
        cancel: Option<&CancelToken>,
    ) -> Result<(), ArchiveError> {
        add_entries(
            &self.engine,
            archive_path,
            sources,
            password,
            exclude_macos_junk,
            on_progress,
            cancel,
        )
    }

    pub fn delete_entries(
        &self,
        archive_path: &Path,
        entry_paths: &[String],
        password: Option<&str>,
        on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
        cancel: Option<&CancelToken>,
    ) -> Result<(), ArchiveError> {
        delete_entries(
            &self.engine,
            archive_path,
            entry_paths,
            password,
            on_progress,
            cancel,
        )
    }

    pub fn test_archive(
        &self,
        archive_path: &Path,
        password: Option<&str>,
        on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
        cancel: Option<&CancelToken>,
    ) -> Result<TestResult, ArchiveError> {
        test_archive(&self.engine, archive_path, password, on_progress, cancel)
    }

    pub fn extract_entry_for_preview(
        &self,
        archive_path: &Path,
        entry_path: &str,
        password: Option<&str>,
        max_bytes: Option<u64>,
        cancel: Option<&CancelToken>,
    ) -> Result<PreviewResult, ArchiveError> {
        extract_entry_for_preview(
            &self.engine,
            archive_path,
            entry_path,
            password,
            max_bytes,
            cancel,
        )
    }
}

/// List archive metadata and all entries.
///
/// Automatically detects encrypted headers (`EncryptedHeaderNeedsPassword`), wrong password
/// (`WrongPassword`), and compound `.tar.gz`/`.tar.xz`/`.tar.bz2`/`.tar.zst` archives.
pub fn list_archive(
    engine: &SevenZipEngine,
    archive_path: &Path,
    password: Option<&str>,
) -> Result<ArchiveListing, ArchiveError> {
    if !archive_path.exists() {
        return Err(ArchiveError::InvalidInput(format!(
            "压缩包不存在: {}",
            archive_path.display()
        )));
    }

    let password_non_empty = password.filter(|p| !p.is_empty());
    let mut args = vec![
        "l".to_string(),
        "-slt".to_string(),
        "-sccUTF-8".to_string(),
        password_switch(password_non_empty),
        "--".to_string(),
        path_to_string(archive_path)?,
    ];

    let output = engine.run_streaming(
        &args,
        ProgressPhase::Listing,
        password_non_empty,
        None,
        None,
    )?;

    if !output.status.success() {
        return Err(classify_7z_error(
            &output,
            password_non_empty.is_some(),
            true,
        ));
    }

    // Check whether header-level encryption was needed by inspecting if AES is present when password was provided.
    let mut outer_listing = parse_slt_output(&output.stdout, archive_path, None, false);
    if password_non_empty.is_some()
        && outer_listing
            .info
            .method
            .as_deref()
            .is_some_and(|m| m.to_ascii_uppercase().contains("AES"))
    {
        outer_listing.info.headers_encrypted = true;
        outer_listing.info.is_encrypted = true;
    }

    // For compound tar archives (.tar.gz / .tgz / .tar.xz / .tar.bz2 / .tar.zst),
    // inspect the inner tar stream directly so the user browses real files instead of a single `.tar`.
    let looks_like_compound_tar = outer_listing.info.format.is_compound_tar()
        || (outer_listing.entries.len() == 1
            && outer_listing.entries[0]
                .name
                .to_ascii_lowercase()
                .ends_with(".tar"));

    if looks_like_compound_tar {
        args.clear();
        let stage1 = vec![
            "x".to_string(),
            "-so".to_string(),
            "-y".to_string(),
            password_switch(password_non_empty),
            "--".to_string(),
            path_to_string(archive_path)?,
        ];
        let stage2 = vec![
            "l".to_string(),
            "-slt".to_string(),
            "-si".to_string(),
            "-ttar".to_string(),
            "-sccUTF-8".to_string(),
        ];

        if let Ok((out1, out2)) = engine.run_piped_streaming(
            &stage1,
            &stage2,
            ProgressPhase::Listing,
            password_non_empty,
            None,
            None,
        ) {
            if out1.status.success() && out2.status.success() {
                let inner = parse_slt_output(
                    &out2.stdout,
                    archive_path,
                    Some(outer_listing.info.physical_size),
                    outer_listing.info.headers_encrypted,
                );
                return Ok(merge_compound_tar_listing(archive_path, &outer_listing, inner));
            }
        }
    }

    Ok(outer_listing)
}

/// Extract an entire archive or selected entries with Bandizip Smart Extract, Zip Slip
/// validation, real-time progress streaming, and cooperative cancellation.
pub fn extract_archive(
    engine: &SevenZipEngine,
    archive_path: &Path,
    options: &ExtractOptions,
    mut on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
    cancel: Option<&CancelToken>,
) -> Result<ExtractResult, ArchiveError> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(ArchiveError::Cancelled);
    }
    if !archive_path.exists() {
        return Err(ArchiveError::InvalidInput(format!(
            "压缩包不存在: {}",
            archive_path.display()
        )));
    }

    let password_non_empty = options.password.as_deref().filter(|p| !p.is_empty());

    // Pre-list archive for Smart Extract analysis and Zip Slip / symlink validation.
    let listing = list_archive(engine, archive_path, password_non_empty)?;

    let expanded_selection = if let Some(selected) = &options.selected_paths {
        if selected.is_empty() {
            return Err(ArchiveError::InvalidInput(
                "未选择任何待解压的条目".to_string(),
            ));
        }
        let mut normalized_targets = Vec::new();
        for raw in selected {
            let clean = validate_entry_path(raw)?;
            let prefix = format!("{clean}/");
            let mut matched_any = false;
            for entry in &listing.entries {
                if entry.path == clean || entry.path.starts_with(&prefix) {
                    normalized_targets.push(entry.path.clone());
                    matched_any = true;
                }
            }
            if !matched_any {
                normalized_targets.push(clean);
            }
        }
        normalized_targets.sort();
        normalized_targets.dedup();
        Some(normalized_targets)
    } else {
        None
    };

    if options.validate_paths {
        let to_validate: Vec<_> = if let Some(ref targets) = expanded_selection {
            let target_set: std::collections::HashSet<&str> =
                targets.iter().map(String::as_str).collect();
            listing
                .entries
                .iter()
                .filter(|e| target_set.contains(e.path.as_str()))
                .cloned()
                .collect()
        } else {
            listing.entries.clone()
        };
        validate_entries_for_extraction(&to_validate)?;
        if !options.preserve_paths {
            for e in &to_validate {
                if e.is_symlink || e.hardlink_target.is_some() {
                    return Err(ArchiveError::UnsafePath {
                        path: e.path.clone(),
                        reason: "扁平解压模式禁止包含软链接或硬链接条目".to_string(),
                    });
                }
            }
        }
    }

    let decision = analyze_smart_extract(
        archive_path,
        &listing.entries,
        &options.destination,
        options.mode,
    );

    let created_new_target = decision.create_subfolder && !decision.target_dir.exists();
    fs::create_dir_all(&decision.target_dir)?;
    let mut empty_dir_guard = NewSubfolderGuard::new(if created_new_target {
        Some(decision.target_dir.clone())
    } else {
        None
    });

    let listfile = match &expanded_selection {
        Some(paths) => Some(write_utf8_listfile(paths)?),
        None => None,
    };

    let cmd_verb = if options.preserve_paths { "x" } else { "e" };
    let target_flag = format!("-o{}", path_to_string(&decision.target_dir)?);

    if listing.info.is_compound_tar {
        let stage1 = vec![
            "x".to_string(),
            "-so".to_string(),
            "-y".to_string(),
            password_switch(password_non_empty),
            "--".to_string(),
            path_to_string(archive_path)?,
        ];
        let mut stage2 = vec![
            cmd_verb.to_string(),
            "-si".to_string(),
            "-ttar".to_string(),
            "-y".to_string(),
            "-bsp1".to_string(),
            "-sccUTF-8".to_string(),
            options.conflict_policy.seven_zip_flag().to_string(),
            target_flag,
        ];
        if options.exclude_macos_junk {
            stage2.extend(macos_junk_exclude_args());
        }
        if let Some(ref lf) = listfile {
            stage2.push("-scsUTF-8".to_string());
            stage2.push(format!("-i@{}", path_to_string(lf.path())?));
        }

        let (out1, out2) = engine.run_piped_streaming(
            &stage1,
            &stage2,
            ProgressPhase::Extracting,
            password_non_empty,
            on_progress.as_deref_mut(),
            cancel,
        )?;
        if !out1.status.success() {
            return Err(classify_7z_error(&out1, password_non_empty.is_some(), false));
        }
        if !out2.status.success() {
            return Err(classify_7z_error(&out2, password_non_empty.is_some(), false));
        }
    } else {
        let mut args = vec![
            cmd_verb.to_string(),
            "-y".to_string(),
            "-bsp1".to_string(),
            "-sccUTF-8".to_string(),
            options.conflict_policy.seven_zip_flag().to_string(),
            password_switch(password_non_empty),
            target_flag,
        ];
        if options.exclude_macos_junk {
            args.extend(macos_junk_exclude_args());
        }
        if let Some(ref lf) = listfile {
            args.push("-scsUTF-8".to_string());
            args.push(format!("-i@{}", path_to_string(lf.path())?));
        }
        args.push("--".to_string());
        args.push(path_to_string(archive_path)?);

        let output = engine.run_streaming(
            &args,
            ProgressPhase::Extracting,
            password_non_empty,
            on_progress.as_deref_mut(),
            cancel,
        )?;
        if !output.status.success() {
            return Err(classify_7z_error(
                &output,
                password_non_empty.is_some(),
                false,
            ));
        }
    }

    empty_dir_guard.disarm();

    if let Some(cb) = on_progress {
        cb(ProgressEvent {
            phase: ProgressPhase::Finalizing,
            percent: 100.0,
            current_file: None,
            processed_items: Some(listing.info.file_count as u64),
            message: Some("解压完成".to_string()),
        });
    }

    let created_subfolder = if decision.create_subfolder {
        Some(decision.target_dir.clone())
    } else {
        None
    };

    let output_dir = if decision.create_subfolder {
        decision.target_dir.clone()
    } else if let Some(ref root) = decision.single_root_folder {
        let candidate = decision.target_dir.join(root);
        if candidate.exists() {
            candidate
        } else {
            decision.target_dir.clone()
        }
    } else {
        decision.target_dir.clone()
    };

    let extracted_files = match &expanded_selection {
        Some(paths) => paths.len(),
        None => listing.info.file_count,
    };

    Ok(ExtractResult {
        output_dir,
        created_subfolder,
        extracted_files,
        smart_decision: Some(decision),
    })
}

/// Create a new archive in `.7z`, `.zip`, `.tar`, `.tar.gz`, `.tar.xz`, or `.tar.bz2` format.
pub fn create_archive(
    engine: &SevenZipEngine,
    sources: &[PathBuf],
    output_path: &Path,
    options: &CompressOptions,
    mut on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
    cancel: Option<&CancelToken>,
) -> Result<PathBuf, ArchiveError> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(ArchiveError::Cancelled);
    }
    if sources.is_empty() {
        return Err(ArchiveError::InvalidInput(
            "请至少选择一个源文件或文件夹".to_string(),
        ));
    }
    for src in sources {
        if !src.exists() {
            return Err(ArchiveError::InvalidInput(format!(
                "源路径不存在: {}",
                src.display()
            )));
        }
    }

    if !options.format.is_writable() {
        return Err(ArchiveError::UnsupportedFormat(format!(
            "不支持创建 {} 格式的压缩包",
            options.format.display_name()
        )));
    }

    let password_non_empty = options.password.as_deref().filter(|p| !p.is_empty());
    if password_non_empty.is_some() && !options.format.supports_encryption() {
        return Err(ArchiveError::UnsupportedFormat(format!(
            "{} 格式不支持密码加密（请使用 7Z 或 ZIP）",
            options.format.display_name()
        )));
    }

    let split_arg = match options.split_volume.as_deref().map(str::trim) {
        Some(v) if !v.is_empty() => {
            validate_split_volume(v)?;
            Some(format!("-v{v}"))
        }
        _ => None,
    };

    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    // Remove pre-existing target file (and stale split volumes) so `7zz a` creates a fresh archive.
    cleanup_partial_outputs(output_path, split_arg.is_some());

    let thread_flag = match options.threads {
        Some(n) if n > 0 => format!("-mmt{n}"),
        _ => "-mmt=on".to_string(),
    };

    if options.format.is_compound_tar() {
        let outer_flag = options.format.outer_compression_flag().ok_or_else(|| {
            ArchiveError::UnsupportedFormat(format!(
                "无法确定 {} 的外层压缩算法",
                options.format.display_name()
            ))
        })?;

        let tmp_dir = tempfile::tempdir()?;
        let tar_name = format!("{}.tar", archive_stem(output_path));
        let tmp_tar_path = tmp_dir.path().join(tar_name);

        // Step 1: pack into temporary `.tar`
        let mut tar_args = vec![
            "a".to_string(),
            "-y".to_string(),
            "-bsp1".to_string(),
            "-sccUTF-8".to_string(),
            "-ttar".to_string(),
        ];
        if options.store_symlinks {
            tar_args.push("-snl".to_string());
        }
        if options.exclude_macos_junk {
            tar_args.extend(macos_junk_exclude_args());
        }
        tar_args.push("--".to_string());
        tar_args.push(path_to_string(&tmp_tar_path)?);
        for src in sources {
            tar_args.push(path_to_string(src)?);
        }

        let mut step1_cb = |mut ev: ProgressEvent| {
            ev.percent *= 0.5;
            if let Some(cb) = on_progress.as_deref_mut() {
                cb(ev);
            }
        };

        let out1 = engine.run_streaming(
            &tar_args,
            ProgressPhase::Compressing,
            None,
            Some(&mut step1_cb),
            cancel,
        )?;
        if !out1.status.success() {
            return Err(classify_7z_error(&out1, false, false));
        }

        // Step 2: compress `.tar` -> `.tar.{gz,xz,bz2}`
        let mut comp_args = vec![
            "a".to_string(),
            "-y".to_string(),
            "-bsp1".to_string(),
            "-sccUTF-8".to_string(),
            format!("-t{outer_flag}"),
            format!("-mx{}", options.level.as_mx()),
            thread_flag,
        ];
        if let Some(ref vflag) = split_arg {
            comp_args.push(vflag.clone());
        }
        comp_args.push("--".to_string());
        comp_args.push(path_to_string(output_path)?);
        comp_args.push(path_to_string(&tmp_tar_path)?);

        let mut step2_cb = |mut ev: ProgressEvent| {
            ev.percent = 50.0 + ev.percent * 0.5;
            if let Some(cb) = on_progress.as_deref_mut() {
                cb(ev);
            }
        };

        let res2 = engine.run_streaming(
            &comp_args,
            ProgressPhase::Compressing,
            None,
            Some(&mut step2_cb),
            cancel,
        );
        match res2 {
            Ok(out2) if out2.status.success() => {}
            Ok(out2) => {
                cleanup_partial_outputs(output_path, split_arg.is_some());
                return Err(classify_7z_error(&out2, false, false));
            }
            Err(err) => {
                cleanup_partial_outputs(output_path, split_arg.is_some());
                return Err(err);
            }
        }
    } else {
        let type_flag = options.format.seven_zip_type_flag().ok_or_else(|| {
            ArchiveError::UnsupportedFormat(format!(
                "不支持写入格式 {}",
                options.format.display_name()
            ))
        })?;

        let mut args = vec![
            "a".to_string(),
            "-y".to_string(),
            "-bsp1".to_string(),
            "-sccUTF-8".to_string(),
            format!("-t{type_flag}"),
            format!("-mx{}", options.level.as_mx()),
            thread_flag,
        ];

        if options.format == ArchiveFormat::SevenZ {
            if let Some(solid) = options.solid {
                args.push(if solid {
                    "-ms=on".to_string()
                } else {
                    "-ms=off".to_string()
                });
            }
        }

        if options.store_symlinks {
            args.push("-snl".to_string());
        }

        if let Some(pw) = password_non_empty {
            args.push(format!("-p{pw}"));
            match options.format {
                ArchiveFormat::SevenZ if options.encrypt_headers => {
                    args.push("-mhe=on".to_string());
                }
                ArchiveFormat::Zip if options.use_aes256 => {
                    args.push("-mem=AES256".to_string());
                }
                _ => {}
            }
        }

        if let Some(ref vflag) = split_arg {
            args.push(vflag.clone());
        }

        if options.exclude_macos_junk {
            args.extend(macos_junk_exclude_args());
        }

        args.push("--".to_string());
        args.push(path_to_string(output_path)?);
        for src in sources {
            args.push(path_to_string(src)?);
        }

        let res = engine.run_streaming(
            &args,
            ProgressPhase::Compressing,
            password_non_empty,
            on_progress.as_deref_mut(),
            cancel,
        );
        match res {
            Ok(out) if out.status.success() => {}
            Ok(out) => {
                cleanup_partial_outputs(output_path, split_arg.is_some());
                return Err(classify_7z_error(&out, password_non_empty.is_some(), false));
            }
            Err(err) => {
                cleanup_partial_outputs(output_path, split_arg.is_some());
                return Err(err);
            }
        }
    }

    if let Some(cb) = on_progress {
        cb(ProgressEvent {
            phase: ProgressPhase::Finalizing,
            percent: 100.0,
            current_file: None,
            processed_items: None,
            message: Some("压缩完成".to_string()),
        });
    }

    // For split volumes, 7-Zip creates `<output_path>.001` instead of `<output_path>`.
    if split_arg.is_some() && !output_path.exists() {
        let first_vol = PathBuf::from(format!("{}.001", output_path.display()));
        if first_vol.exists() {
            return Ok(first_vol);
        }
    }

    Ok(output_path.to_path_buf())
}

/// Add files or folders into an existing writable archive (`.7z`, `.zip`, `.tar`).
pub fn add_entries(
    engine: &SevenZipEngine,
    archive_path: &Path,
    sources: &[PathBuf],
    password: Option<&str>,
    exclude_macos_junk: bool,
    mut on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
    cancel: Option<&CancelToken>,
) -> Result<(), ArchiveError> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(ArchiveError::Cancelled);
    }
    if !archive_path.exists() {
        return Err(ArchiveError::InvalidInput(format!(
            "压缩包不存在: {}",
            archive_path.display()
        )));
    }
    if sources.is_empty() {
        return Err(ArchiveError::InvalidInput(
            "未选择需要添加的文件".to_string(),
        ));
    }
    let format = ArchiveFormat::from_path(archive_path);
    if !format.supports_in_place_modify() {
        return Err(ArchiveError::UnsupportedFormat(format!(
            "{} 格式不支持直接向压缩包添加文件",
            format.display_name()
        )));
    }
    for src in sources {
        if !src.exists() {
            return Err(ArchiveError::InvalidInput(format!(
                "源路径不存在: {}",
                src.display()
            )));
        }
    }

    let password_non_empty = password.filter(|p| !p.is_empty());

    // Pre-check archive access so encrypted headers / wrong password return crisp domain errors
    // instead of 7-Zip prompting for a password on null stdin and exiting with code 255.
    let _ = list_archive(engine, archive_path, password_non_empty)?;

    let mut args = vec![
        "a".to_string(),
        "-y".to_string(),
        "-bsp1".to_string(),
        "-sccUTF-8".to_string(),
        "-mmt=on".to_string(),
    ];
    if let Some(pw) = password_non_empty {
        args.push(format!("-p{pw}"));
    }
    if exclude_macos_junk {
        args.extend(macos_junk_exclude_args());
    }
    args.push("--".to_string());
    args.push(path_to_string(archive_path)?);
    for src in sources {
        args.push(path_to_string(src)?);
    }

    let output = engine.run_streaming(
        &args,
        ProgressPhase::Updating,
        password_non_empty,
        on_progress.as_deref_mut(),
        cancel,
    )?;

    if !output.status.success() {
        return Err(classify_7z_error(
            &output,
            password_non_empty.is_some(),
            false,
        ));
    }

    if let Some(cb) = on_progress {
        cb(ProgressEvent {
            phase: ProgressPhase::Finalizing,
            percent: 100.0,
            current_file: None,
            processed_items: None,
            message: Some("添加完成".to_string()),
        });
    }

    Ok(())
}

/// Delete specific archive-relative paths from a writable archive (`.7z`, `.zip`, `.tar`).
pub fn delete_entries(
    engine: &SevenZipEngine,
    archive_path: &Path,
    entry_paths: &[String],
    password: Option<&str>,
    mut on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
    cancel: Option<&CancelToken>,
) -> Result<(), ArchiveError> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(ArchiveError::Cancelled);
    }
    if !archive_path.exists() {
        return Err(ArchiveError::InvalidInput(format!(
            "压缩包不存在: {}",
            archive_path.display()
        )));
    }
    if entry_paths.is_empty() {
        return Err(ArchiveError::InvalidInput(
            "未选择需要删除的条目".to_string(),
        ));
    }
    let format = ArchiveFormat::from_path(archive_path);
    if !format.supports_in_place_modify() {
        return Err(ArchiveError::UnsupportedFormat(format!(
            "{} 格式不支持直接删除压缩包内条目",
            format.display_name()
        )));
    }

    let password_non_empty = password.filter(|p| !p.is_empty());

    // Expand directories to include all nested children so folder deletion is complete.
    let listing = list_archive(engine, archive_path, password_non_empty)?;
    let mut expanded = Vec::new();
    for raw in entry_paths {
        let clean = validate_entry_path(raw)?;
        let prefix = format!("{clean}/");
        let mut matched = false;
        for entry in &listing.entries {
            if entry.path == clean || entry.path.starts_with(&prefix) {
                expanded.push(entry.path.clone());
                matched = true;
            }
        }
        if !matched {
            expanded.push(clean);
        }
    }
    expanded.sort();
    expanded.dedup();

    let listfile = write_utf8_listfile(&expanded)?;
    let mut args = vec![
        "d".to_string(),
        "-y".to_string(),
        "-bsp1".to_string(),
        "-sccUTF-8".to_string(),
        "-scsUTF-8".to_string(),
        password_switch(password_non_empty),
        format!("-i@{}", path_to_string(listfile.path())?),
        "--".to_string(),
        path_to_string(archive_path)?,
    ];

    // If no password was provided on an unencrypted archive, omit `-p` on `d` so 7z doesn't treat it specially.
    if password_non_empty.is_none() {
        args.retain(|a| a != "-p");
    }

    let output = engine.run_streaming(
        &args,
        ProgressPhase::Deleting,
        password_non_empty,
        on_progress.as_deref_mut(),
        cancel,
    )?;

    if !output.status.success() {
        return Err(classify_7z_error(
            &output,
            password_non_empty.is_some(),
            false,
        ));
    }

    if let Some(cb) = on_progress {
        cb(ProgressEvent {
            phase: ProgressPhase::Finalizing,
            percent: 100.0,
            current_file: None,
            processed_items: None,
            message: Some("删除完成".to_string()),
        });
    }

    Ok(())
}

/// Test archive integrity (`7zz t`).
///
/// Returns `Err(WrongPassword | EncryptedHeaderNeedsPassword)` if password authentication fails,
/// and `Ok(TestResult { ok: false, errors, .. })` when archive corruption / CRC errors are detected.
pub fn test_archive(
    engine: &SevenZipEngine,
    archive_path: &Path,
    password: Option<&str>,
    mut on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
    cancel: Option<&CancelToken>,
) -> Result<TestResult, ArchiveError> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(ArchiveError::Cancelled);
    }
    if !archive_path.exists() {
        return Err(ArchiveError::InvalidInput(format!(
            "压缩包不存在: {}",
            archive_path.display()
        )));
    }

    let password_non_empty = password.filter(|p| !p.is_empty());
    let args = vec![
        "t".to_string(),
        "-y".to_string(),
        "-bsp1".to_string(),
        "-sccUTF-8".to_string(),
        password_switch(password_non_empty),
        "--".to_string(),
        path_to_string(archive_path)?,
    ];

    let output = engine.run_streaming(
        &args,
        ProgressPhase::Testing,
        password_non_empty,
        on_progress.as_deref_mut(),
        cancel,
    )?;

    if !output.status.success() {
        let classified = classify_7z_error(&output, password_non_empty.is_some(), false);
        match classified {
            ArchiveError::WrongPassword | ArchiveError::EncryptedHeaderNeedsPassword => {
                return Err(classified);
            }
            _ => {
                let errors = collect_test_errors(&output.stderr, &output.stdout);
                let summary = if errors.is_empty() {
                    extract_error_summary(&output.stderr, &output.stdout)
                } else {
                    errors[0].clone()
                };
                return Ok(TestResult {
                    archive_path: archive_path.to_path_buf(),
                    ok: false,
                    tested_files: parse_count_line(&output.stdout, "Files:").unwrap_or(0),
                    tested_folders: parse_count_line(&output.stdout, "Folders:").unwrap_or(0),
                    errors,
                    summary,
                });
            }
        }
    }

    let mut tested_files = parse_count_line(&output.stdout, "Files:").unwrap_or(0);
    let mut tested_folders = parse_count_line(&output.stdout, "Folders:").unwrap_or(0);

    // Also test inner tar stream for compound tar archives.
    if ArchiveFormat::from_path(archive_path).is_compound_tar() {
        let stage1 = vec![
            "x".to_string(),
            "-so".to_string(),
            "-y".to_string(),
            password_switch(password_non_empty),
            "--".to_string(),
            path_to_string(archive_path)?,
        ];
        let stage2 = vec![
            "t".to_string(),
            "-si".to_string(),
            "-ttar".to_string(),
            "-y".to_string(),
            "-bsp1".to_string(),
            "-sccUTF-8".to_string(),
        ];

        let (out1, out2) = engine.run_piped_streaming(
            &stage1,
            &stage2,
            ProgressPhase::Testing,
            password_non_empty,
            on_progress.as_deref_mut(),
            cancel,
        )?;

        if !out1.status.success() || !out2.status.success() {
            let mut errors = collect_test_errors(&out1.stderr, &out1.stdout);
            errors.extend(collect_test_errors(&out2.stderr, &out2.stdout));
            let summary = errors
                .first()
                .cloned()
                .unwrap_or_else(|| "内层 TAR 校验失败".to_string());
            return Ok(TestResult {
                archive_path: archive_path.to_path_buf(),
                ok: false,
                tested_files,
                tested_folders,
                errors,
                summary,
            });
        }
        tested_files = parse_count_line(&out2.stdout, "Files:").unwrap_or(tested_files);
        tested_folders = parse_count_line(&out2.stdout, "Folders:").unwrap_or(tested_folders);
    }

    if let Some(cb) = on_progress {
        cb(ProgressEvent {
            phase: ProgressPhase::Finalizing,
            percent: 100.0,
            current_file: None,
            processed_items: Some(tested_files as u64),
            message: Some("完整性校验通过".to_string()),
        });
    }

    Ok(TestResult {
        archive_path: archive_path.to_path_buf(),
        ok: true,
        tested_files,
        tested_folders,
        errors: Vec::new(),
        summary: "Everything is Ok — 压缩包完整无损".to_string(),
    })
}

/// Safely extract a single entry to a temporary file for Quick Preview with a configurable size cap
/// (default `DEFAULT_PREVIEW_MAX_BYTES` = 16 MiB).
pub fn extract_entry_for_preview(
    engine: &SevenZipEngine,
    archive_path: &Path,
    entry_path: &str,
    password: Option<&str>,
    max_bytes: Option<u64>,
    cancel: Option<&CancelToken>,
) -> Result<PreviewResult, ArchiveError> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(ArchiveError::Cancelled);
    }

    let cap = max_bytes.unwrap_or(DEFAULT_PREVIEW_MAX_BYTES);
    let clean_path = validate_entry_path(entry_path)?;
    let password_non_empty = password.filter(|p| !p.is_empty());

    let listing = list_archive(engine, archive_path, password_non_empty)?;
    let entry = listing
        .entries
        .iter()
        .find(|e| e.path == clean_path)
        .ok_or_else(|| {
            ArchiveError::InvalidInput(format!("压缩包中未找到条目: {clean_path}"))
        })?;

    if entry.is_dir {
        return Err(ArchiveError::InvalidInput(format!(
            "不能直接预览文件夹: {clean_path}"
        )));
    }
    if entry.is_symlink || entry.hardlink_target.is_some() {
        return Err(ArchiveError::UnsafePath {
            path: clean_path,
            reason: "出于安全考虑，禁止直接预览软链接或硬链接条目".to_string(),
        });
    }
    if entry.size > cap {
        return Err(ArchiveError::EntryTooLarge {
            path: clean_path,
            size: entry.size,
            max_bytes: cap,
        });
    }

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let preview_dir = std::env::temp_dir()
        .join("myzip-preview")
        .join(format!("{}-{nonce}", std::process::id()));
    fs::create_dir_all(&preview_dir)?;
    let mut preview_guard = TempDirGuard::new(preview_dir.clone());

    let listfile = write_utf8_listfile(std::slice::from_ref(&clean_path))?;
    let target_flag = format!("-o{}", path_to_string(&preview_dir)?);

    if listing.info.is_compound_tar {
        let stage1 = vec![
            "x".to_string(),
            "-so".to_string(),
            "-y".to_string(),
            password_switch(password_non_empty),
            "--".to_string(),
            path_to_string(archive_path)?,
        ];
        let stage2 = vec![
            "e".to_string(),
            "-si".to_string(),
            "-ttar".to_string(),
            "-y".to_string(),
            "-aoa".to_string(),
            "-sccUTF-8".to_string(),
            "-scsUTF-8".to_string(),
            target_flag,
            format!("-i@{}", path_to_string(listfile.path())?),
        ];
        let (out1, out2) = engine.run_piped_streaming(
            &stage1,
            &stage2,
            ProgressPhase::Extracting,
            password_non_empty,
            None,
            cancel,
        )?;
        if !out1.status.success() {
            return Err(classify_7z_error(&out1, password_non_empty.is_some(), false));
        }
        if !out2.status.success() {
            return Err(classify_7z_error(&out2, password_non_empty.is_some(), false));
        }
    } else {
        let args = vec![
            "e".to_string(),
            "-y".to_string(),
            "-aoa".to_string(),
            "-sccUTF-8".to_string(),
            "-scsUTF-8".to_string(),
            password_switch(password_non_empty),
            target_flag,
            format!("-i@{}", path_to_string(listfile.path())?),
            "--".to_string(),
            path_to_string(archive_path)?,
        ];
        let output = engine.run_streaming(
            &args,
            ProgressPhase::Extracting,
            password_non_empty,
            None,
            cancel,
        )?;
        if !output.status.success() {
            return Err(classify_7z_error(
                &output,
                password_non_empty.is_some(),
                false,
            ));
        }
    }

    let extracted_file = preview_dir.join(&entry.name);
    let temp_file = if extracted_file.exists() || fs::symlink_metadata(&extracted_file).is_ok() {
        extracted_file
    } else {
        // Fallback: locate the first regular file in preview_dir.
        find_first_file(&preview_dir).ok_or_else(|| ArchiveError::CommandFailed {
            exit_code: None,
            message: format!("预览文件未能成功解压: {clean_path}"),
        })?
    };

    // Defense-in-depth: never follow symlinks or read files outside preview_dir.
    let sym_meta = fs::symlink_metadata(&temp_file)?;
    if sym_meta.file_type().is_symlink() || !sym_meta.file_type().is_file() {
        return Err(ArchiveError::UnsafePath {
            path: clean_path,
            reason: "预览解压结果不是安全的普通文件".to_string(),
        });
    }
    let canonical_dir = preview_dir.canonicalize()?;
    let canonical_file = temp_file.canonicalize()?;
    if !canonical_file.starts_with(&canonical_dir) {
        return Err(ArchiveError::UnsafePath {
            path: clean_path,
            reason: "预览文件路径越出临时目录边界".to_string(),
        });
    }

    let actual_size = sym_meta.len();
    if actual_size > cap {
        return Err(ArchiveError::EntryTooLarge {
            path: clean_path,
            size: actual_size,
            max_bytes: cap,
        });
    }

    let (is_text, text_preview, truncated) = read_text_preview(&temp_file, actual_size)?;
    preview_guard.disarm();

    Ok(PreviewResult {
        entry_path: clean_path,
        temp_file,
        size: actual_size,
        is_text,
        text_preview,
        truncated,
    })
}

fn read_text_preview(
    path: &Path,
    actual_size: u64,
) -> Result<(bool, Option<String>, bool), ArchiveError> {
    use std::io::Read;
    let mut file = fs::File::open(path)?;
    let to_read = (actual_size as usize).min(MAX_INLINE_TEXT_PREVIEW_BYTES);
    let mut buf = vec![0u8; to_read];
    let n = file.read(&mut buf)?;
    buf.truncate(n);

    // Quick binary detection: NUL byte in sample -> treat as binary.
    if buf.iter().take(8192).any(|&b| b == 0) {
        return Ok((false, None, false));
    }

    let truncated = actual_size > MAX_INLINE_TEXT_PREVIEW_BYTES as u64;
    match std::str::from_utf8(&buf) {
        Ok(s) => Ok((true, Some(s.to_string()), truncated)),
        Err(err) => {
            // If truncated mid-UTF-8 multibyte char, accept the valid prefix.
            let valid_up_to = err.valid_up_to();
            if truncated && valid_up_to > 0 && (buf.len() - valid_up_to) < 4 {
                let s = std::str::from_utf8(&buf[..valid_up_to]).unwrap_or_default();
                Ok((true, Some(s.to_string()), true))
            } else {
                Ok((false, None, false))
            }
        }
    }
}

fn cleanup_partial_outputs(output_path: &Path, is_split: bool) {
    let _ = fs::remove_file(output_path);
    if is_split {
        for idx in 1u32..=999 {
            let vol = PathBuf::from(format!("{}.{:03}", output_path.display(), idx));
            if vol.exists() {
                let _ = fs::remove_file(vol);
            } else {
                break;
            }
        }
    }
}

fn find_first_file(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn write_utf8_listfile(paths: &[String]) -> Result<NamedTempFile, ArchiveError> {
    let mut file = NamedTempFile::new()?;
    for p in paths {
        writeln!(file, "{p}")?;
    }
    file.flush()?;
    Ok(file)
}

fn password_switch(password: Option<&str>) -> String {
    match password {
        Some(pw) if !pw.is_empty() => format!("-p{pw}"),
        // Pass empty `-p` so 7zz fails immediately rather than blocking on interactive stdin.
        _ => "-p".to_string(),
    }
}

fn path_to_string(path: &Path) -> Result<String, ArchiveError> {
    path.to_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| ArchiveError::InvalidInput(format!("路径不是有效 UTF-8: {}", path.display())))
}

fn validate_split_volume(raw: &str) -> Result<(), ArchiveError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let bytes = trimmed.as_bytes();
    let (digits, suffix) = match bytes.last() {
        Some(b'b' | b'B' | b'k' | b'K' | b'm' | b'M' | b'g' | b'G') => {
            (&trimmed[..trimmed.len() - 1], true)
        }
        _ => (trimmed, false),
    };
    let _ = suffix;
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(ArchiveError::InvalidInput(format!(
            "无效的分卷大小格式: {raw}（示例: 10m, 100m, 700m, 4g）"
        )));
    }
    let val: u64 = digits.parse().unwrap_or(0);
    if val == 0 {
        return Err(ArchiveError::InvalidInput(
            "分卷大小必须大于 0".to_string(),
        ));
    }
    Ok(())
}

fn parse_count_line(stdout: &str, prefix: &str) -> Option<usize> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            if let Ok(n) = rest.trim().parse::<usize>() {
                return Some(n);
            }
        }
    }
    None
}

fn collect_test_errors(stderr: &str, stdout: &str) -> Vec<String> {
    stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim)
        .filter(|l| {
            !l.is_empty()
                && (l.starts_with("ERROR:")
                    || l.starts_with("Error:")
                    || l.contains("CRC Failed")
                    || l.contains("Data Error")
                    || l.contains("Headers Error")
                    || l.contains("Unexpected end")
                    || l.contains("Sub items Errors"))
        })
        .map(ToOwned::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_dir_guard_cleans_up_unless_disarmed() {
        let base = tempfile::tempdir().unwrap();
        let leaked = base.path().join("should_cleanup");
        fs::create_dir_all(&leaked).unwrap();
        fs::write(leaked.join("partial.tmp"), b"x").unwrap();
        {
            let _guard = TempDirGuard::new(leaked.clone());
        }
        assert!(!leaked.exists());

        let kept = base.path().join("should_keep");
        fs::create_dir_all(&kept).unwrap();
        {
            let mut guard = TempDirGuard::new(kept.clone());
            guard.disarm();
        }
        assert!(kept.exists());
    }
}
