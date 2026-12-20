use crate::models::{
    ArchiveError, CancelToken, EngineVersionInfo, ProgressEvent, ProgressPhase,
};
use crate::security::sanitize_error_text;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Raw output returned from a completed 7-Zip process.
#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

/// Handle to the official 7-Zip (`7zz`) CLI engine.
#[derive(Debug, Clone)]
pub struct SevenZipEngine {
    binary_path: PathBuf,
    version_info: EngineVersionInfo,
}

impl SevenZipEngine {
    /// Discover the `7zz` binary in priority order:
    /// 1. `MYZIP_7ZZ_PATH` environment variable
    /// 2. Bundled macOS app path: `<exe_dir>/../Resources/bin/7zz`
    /// 3. Development vendor path: `vendor/7z/7zz` (relative to manifest dir, cwd, or exe ancestors)
    /// 4. System `PATH` (`7zz`, then `7z`)
    pub fn discover() -> Result<Self, ArchiveError> {
        let mut candidates: Vec<PathBuf> = Vec::new();

        if let Ok(env_path) = std::env::var("MYZIP_7ZZ_PATH") {
            let trimmed = env_path.trim();
            if !trimmed.is_empty() {
                candidates.push(PathBuf::from(trimmed));
            }
        }

        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                // Inside MyZip.app/Contents/MacOS/myzip -> MyZip.app/Contents/Resources/bin/7zz
                candidates.push(exe_dir.join("../Resources/bin/7zz"));
                candidates.push(exe_dir.join("7zz"));
            }
            for ancestor in exe.ancestors().take(6) {
                candidates.push(ancestor.join("vendor/7z/7zz"));
            }
        }

        // Compile-time crate manifest directory -> workspace root/vendor/7z/7zz
        let manifest_vendor = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/7z/7zz");
        candidates.push(manifest_vendor);

        if let Ok(cwd) = std::env::current_dir() {
            for ancestor in cwd.ancestors().take(5) {
                candidates.push(ancestor.join("vendor/7z/7zz"));
            }
        }

        // System PATH fallback
        if let Ok(path_env) = std::env::var("PATH") {
            for dir in std::env::split_paths(&path_env) {
                candidates.push(dir.join("7zz"));
                candidates.push(dir.join("7z"));
            }
        }

        for candidate in candidates {
            if is_executable_file(&candidate) {
                if let Ok(canonical) = candidate.canonicalize() {
                    if let Ok(engine) = Self::from_path(canonical) {
                        return Ok(engine);
                    }
                } else if let Ok(engine) = Self::from_path(candidate) {
                    return Ok(engine);
                }
            }
        }

        Err(ArchiveError::EngineNotFound(
            "未能在 MYZIP_7ZZ_PATH、应用包 Resources/bin/7zz、vendor/7z/7zz 或 PATH 中找到可执行的 7zz"
                .to_string(),
        ))
    }

    /// Create an engine instance from an explicit `7zz` binary path and verify its version.
    pub fn from_path(path: impl Into<PathBuf>) -> Result<Self, ArchiveError> {
        let binary_path = path.into();
        if !is_executable_file(&binary_path) {
            return Err(ArchiveError::EngineNotFound(format!(
                "路径不可执行或不存在: {}",
                binary_path.display()
            )));
        }

        let version_info = detect_version(&binary_path)?;
        Ok(Self {
            binary_path,
            version_info,
        })
    }

    pub fn binary_path(&self) -> &Path {
        &self.binary_path
    }

    pub fn version(&self) -> &EngineVersionInfo {
        &self.version_info
    }

    /// Execute `7zz` with real-time progress streaming and cooperative cancellation.
    ///
    /// Passwords passed via `-p...` are never logged and are scrubbed from error strings.
    pub fn run_streaming(
        &self,
        args: &[String],
        phase: ProgressPhase,
        password_for_redaction: Option<&str>,
        mut on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
        cancel: Option<&CancelToken>,
    ) -> Result<CommandOutput, ArchiveError> {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(ArchiveError::Cancelled);
        }

        let mut cmd = Command::new(&self.binary_path);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            ArchiveError::CommandFailed {
                exit_code: None,
                message: format!("无法启动 7zz 进程: {e}"),
            }
        })?;

        let stdout_pipe = child.stdout.take().expect("stdout piped");
        let stderr_pipe = child.stderr.take().expect("stderr piped");

        let (prog_tx, prog_rx) = mpsc::channel::<ProgressEvent>();

        let stdout_handle = thread::spawn(move || read_stdout_with_progress(stdout_pipe, phase, prog_tx));
        let stderr_handle = thread::spawn(move || read_all_lossy(stderr_pipe));

        let status = loop {
            while let Ok(ev) = prog_rx.try_recv() {
                if let Some(cb) = on_progress.as_deref_mut() {
                    cb(ev);
                }
            }

            if cancel.is_some_and(CancelToken::is_cancelled) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(ArchiveError::Cancelled);
            }

            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => thread::sleep(Duration::from_millis(15)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_handle.join();
                    let _ = stderr_handle.join();
                    return Err(ArchiveError::Io(e));
                }
            }
        };

        let stdout = stdout_handle.join().unwrap_or_default();
        let stderr = stderr_handle.join().unwrap_or_default();

        while let Ok(ev) = prog_rx.try_recv() {
            if let Some(cb) = on_progress.as_deref_mut() {
                cb(ev);
            }
        }

        let clean_stderr = sanitize_error_text(&stderr, password_for_redaction);
        let clean_stdout = sanitize_error_text(&stdout, password_for_redaction);

        Ok(CommandOutput {
            status,
            stdout: clean_stdout,
            stderr: clean_stderr,
        })
    }

    /// Execute a two-stage pipeline `7zz <stage1_args> | 7zz <stage2_args>` (e.g. for `.tar.gz`
    /// streaming list/extract/test) with clean cancellation of both processes.
    pub fn run_piped_streaming(
        &self,
        stage1_args: &[String],
        stage2_args: &[String],
        phase: ProgressPhase,
        password_for_redaction: Option<&str>,
        mut on_progress: Option<&mut (dyn FnMut(ProgressEvent) + '_)>,
        cancel: Option<&CancelToken>,
    ) -> Result<(CommandOutput, CommandOutput), ArchiveError> {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(ArchiveError::Cancelled);
        }

        let mut child1 = Command::new(&self.binary_path)
            .args(stage1_args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let stage1_stdout = child1.stdout.take().expect("stage1 stdout piped");
        let stage1_stderr = child1.stderr.take().expect("stage1 stderr piped");

        let mut child2 = match Command::new(&self.binary_path)
            .args(stage2_args)
            .stdin(Stdio::from(stage1_stdout))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                let _ = child1.kill();
                let _ = child1.wait();
                return Err(ArchiveError::Io(e));
            }
        };

        let stage2_stdout = child2.stdout.take().expect("stage2 stdout piped");
        let stage2_stderr = child2.stderr.take().expect("stage2 stderr piped");

        let (prog_tx, prog_rx) = mpsc::channel::<ProgressEvent>();

        let h1_err = thread::spawn(move || read_all_lossy(stage1_stderr));
        let h2_out = thread::spawn(move || read_stdout_with_progress(stage2_stdout, phase, prog_tx));
        let h2_err = thread::spawn(move || read_all_lossy(stage2_stderr));

        let mut status1: Option<ExitStatus> = None;
        let mut status2: Option<ExitStatus> = None;

        while status1.is_none() || status2.is_none() {
            while let Ok(ev) = prog_rx.try_recv() {
                if let Some(cb) = on_progress.as_deref_mut() {
                    cb(ev);
                }
            }

            if cancel.is_some_and(CancelToken::is_cancelled) {
                let _ = child1.kill();
                let _ = child2.kill();
                let _ = child1.wait();
                let _ = child2.wait();
                let _ = h1_err.join();
                let _ = h2_out.join();
                let _ = h2_err.join();
                return Err(ArchiveError::Cancelled);
            }

            if status1.is_none() {
                status1 = child1.try_wait()?;
            }
            if status2.is_none() {
                status2 = child2.try_wait()?;
            }

            if status1.is_none() || status2.is_none() {
                thread::sleep(Duration::from_millis(15));
            }
        }

        let err1 = sanitize_error_text(&h1_err.join().unwrap_or_default(), password_for_redaction);
        let out2 = sanitize_error_text(&h2_out.join().unwrap_or_default(), password_for_redaction);
        let err2 = sanitize_error_text(&h2_err.join().unwrap_or_default(), password_for_redaction);

        while let Ok(ev) = prog_rx.try_recv() {
            if let Some(cb) = on_progress.as_deref_mut() {
                cb(ev);
            }
        }

        Ok((
            CommandOutput {
                status: status1.unwrap(),
                stdout: String::new(),
                stderr: err1,
            },
            CommandOutput {
                status: status2.unwrap(),
                stdout: out2,
                stderr: err2,
            },
        ))
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn detect_version(binary_path: &Path) -> Result<EngineVersionInfo, ArchiveError> {
    let output = Command::new(binary_path)
        .arg("i")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| ArchiveError::EngineNotFound(format!("无法执行 7zz i: {e}")))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let banner = stdout
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("7-Zip"))
        .unwrap_or("7-Zip (unknown)")
        .to_string();

    let version = parse_version_from_banner(&banner).unwrap_or_else(|| "unknown".to_string());
    let arch = parse_arch_from_banner(&banner);
    let release_date = banner
        .rsplit_once(':')
        .map(|(_, d)| d.trim().to_string())
        .filter(|d| d.len() == 10 && d.chars().filter(|&c| c == '-').count() == 2);

    Ok(EngineVersionInfo {
        version,
        raw_banner: banner,
        arch,
        release_date,
        binary_path: binary_path.to_path_buf(),
    })
}

fn parse_version_from_banner(banner: &str) -> Option<String> {
    // Example: "7-Zip (z) 26.06 (arm64) : Copyright (c) 1999-2026 Igor Pavlov : 2026-11-06"
    for token in banner.split_whitespace() {
        let mut chars = token.chars();
        if let Some(first) = chars.next() {
            if first.is_ascii_digit() && token.contains('.') {
                return Some(token.to_string());
            }
        }
    }
    None
}

fn parse_arch_from_banner(banner: &str) -> Option<String> {
    for part in banner.split('(').skip(1) {
        if let Some((inside, _)) = part.split_once(')') {
            let candidate = inside.trim();
            if matches!(candidate, "arm64" | "x64" | "x86" | "aarch64" | "arm") {
                return Some(candidate.to_string());
            }
        }
    }
    None
}

fn read_all_lossy<R: Read>(mut reader: R) -> String {
    let mut buf = Vec::new();
    let _ = reader.read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Read stdout incrementally, forwarding parsed `-bsp1` progress events while accumulating
/// full stdout for callers that need to parse command output.
fn read_stdout_with_progress<R: Read>(
    mut reader: R,
    phase: ProgressPhase,
    tx: mpsc::Sender<ProgressEvent>,
) -> String {
    let mut full = Vec::new();
    let mut line_buf = Vec::new();
    let mut chunk = [0u8; 4096];

    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let slice = &chunk[..n];
                full.extend_from_slice(slice);

                for &b in slice {
                    if b == b'\n' || b == b'\r' || b == 0x08 {
                        if !line_buf.is_empty() {
                            let seg = String::from_utf8_lossy(&line_buf);
                            if let Some(ev) = parse_progress_segment(&seg, phase) {
                                let _ = tx.send(ev);
                            }
                            line_buf.clear();
                        }
                    } else {
                        line_buf.push(b);
                    }
                }
            }
            Err(_) => break,
        }
    }

    if !line_buf.is_empty() {
        let seg = String::from_utf8_lossy(&line_buf);
        if let Some(ev) = parse_progress_segment(&seg, phase) {
            let _ = tx.send(ev);
        }
    }

    String::from_utf8_lossy(&full).into_owned()
}

/// Parse a single `-bsp1` progress segment emitted by 7-Zip.
///
/// Examples:
/// - `" 42%"`
/// - `" 42% 3 - dir/file.txt"`
/// - `" 85% + src/main.rs"`
/// - `" 12% T archive/data.bin"`
pub fn parse_progress_segment(segment: &str, phase: ProgressPhase) -> Option<ProgressEvent> {
    let trimmed = segment.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Look for `<digits>%` at the start of the trimmed segment.
    let pct_idx = trimmed.find('%')?;
    let num_str = trimmed[..pct_idx].trim();
    if num_str.is_empty() || !num_str.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let percent_u32: u32 = num_str.parse().ok()?;
    let percent = (percent_u32.min(100)) as f32;

    let rest = trimmed[pct_idx + 1..].trim();
    let mut processed_items: Option<u64> = None;
    let mut current_file: Option<String> = None;

    if !rest.is_empty() {
        // Possible forms:
        // "3 - path/to/file"
        // "+ path/to/file"
        // "- path/to/file"
        // "U path/to/file"
        // "T path/to/file"
        // "path/to/file"
        let mut parts = rest.splitn(3, ' ');
        let first = parts.next().unwrap_or("");
        if let Ok(count) = first.parse::<u64>() {
            processed_items = Some(count);
            let second = parts.next().unwrap_or("");
            let third = parts.next().unwrap_or("");
            if matches!(second, "+" | "-" | "U" | "T" | "." | "=") && !third.is_empty() {
                current_file = Some(third.trim().to_string());
            } else if !second.is_empty() {
                let joined = if third.is_empty() {
                    second.to_string()
                } else {
                    format!("{second} {third}")
                };
                current_file = Some(joined.trim().to_string());
            }
        } else if matches!(first, "+" | "-" | "U" | "T" | "." | "=") {
            let remainder = rest[first.len()..].trim();
            if !remainder.is_empty() {
                current_file = Some(remainder.to_string());
            }
        } else {
            current_file = Some(rest.to_string());
        }
    }

    Some(ProgressEvent {
        phase,
        percent,
        current_file,
        processed_items,
        message: None,
    })
}

/// Classify a non-zero 7-Zip exit into a domain `ArchiveError`.
pub fn classify_7z_error(
    output: &CommandOutput,
    password_provided: bool,
    is_listing: bool,
) -> ArchiveError {
    let combined = format!("{}\n{}", output.stderr, output.stdout);
    let lower = combined.to_ascii_lowercase();

    let is_encrypted_header_err = lower.contains("cannot open encrypted archive")
        || lower.contains("can not open encrypted archive")
        || lower.contains("enter password");

    let is_password_err = is_encrypted_header_err
        || lower.contains("wrong password")
        || lower.contains("data error in encrypted file")
        || lower.contains("crc failed in encrypted file")
        || (lower.contains("encrypted") && lower.contains("password"));

    if is_password_err {
        if !password_provided && (is_encrypted_header_err || is_listing) {
            return ArchiveError::EncryptedHeaderNeedsPassword;
        }
        return ArchiveError::WrongPassword;
    }

    let is_corrupt = lower.contains("is not archive")
        || lower.contains("can not open the file as archive")
        || lower.contains("cannot open the file as archive")
        || lower.contains("headers error")
        || lower.contains("unexpected end of archive")
        || lower.contains("data error")
        || lower.contains("crc failed")
        || lower.contains("unavailable data")
        || lower.contains("corrupted")
        || lower.contains("unsupported method");

    let summary = extract_error_summary(&output.stderr, &output.stdout);

    if is_corrupt {
        return ArchiveError::CorruptedArchive(summary);
    }

    ArchiveError::CommandFailed {
        exit_code: output.status.code(),
        message: summary,
    }
}

/// Extract concise human-readable error lines from 7-Zip stderr/stdout.
pub fn extract_error_summary(stderr: &str, stdout: &str) -> String {
    let err_lines: Vec<&str> = stderr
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
                    || l.contains("Cannot open")
                    || l.contains("Can not open")
                    || l.contains("Unsupported"))
        })
        .take(5)
        .collect();

    if !err_lines.is_empty() {
        err_lines.join(" | ")
    } else if !stderr.trim().is_empty() {
        stderr.trim().lines().take(3).collect::<Vec<_>>().join(" | ")
    } else {
        stdout
            .trim()
            .lines()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_banner_version_and_arch() {
        let banner = "7-Zip (z) 26.06 (arm64) : Copyright (c) 1999-2026 Igor Pavlov : 2026-11-06";
        assert_eq!(parse_version_from_banner(banner).as_deref(), Some("26.06"));
        assert_eq!(parse_arch_from_banner(banner).as_deref(), Some("arm64"));
    }

    #[test]
    fn parses_bsp1_progress_segments() {
        let ev1 = parse_progress_segment(" 42% 3 - src/main.rs", ProgressPhase::Extracting).unwrap();
        assert_eq!(ev1.percent, 42.0);
        assert_eq!(ev1.processed_items, Some(3));
        assert_eq!(ev1.current_file.as_deref(), Some("src/main.rs"));

        let ev2 = parse_progress_segment(" 85% + docs/readme.md", ProgressPhase::Compressing).unwrap();
        assert_eq!(ev2.percent, 85.0);
        assert_eq!(ev2.current_file.as_deref(), Some("docs/readme.md"));

        let ev3 = parse_progress_segment("100%", ProgressPhase::Testing).unwrap();
        assert_eq!(ev3.percent, 100.0);
        assert!(ev3.current_file.is_none());

        assert!(parse_progress_segment("Everything is Ok", ProgressPhase::Testing).is_none());
    }
}
