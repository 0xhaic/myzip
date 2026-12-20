use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use thiserror::Error;

/// Cooperative cancellation token backed by an `Arc<AtomicBool>`.
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn from_atomic(flag: Arc<AtomicBool>) -> Self {
        Self { flag }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    pub fn as_atomic(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }
}

impl From<Arc<AtomicBool>> for CancelToken {
    fn from(flag: Arc<AtomicBool>) -> Self {
        Self { flag }
    }
}

/// Supported archive formats recognized by MyZip and 7-Zip.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArchiveFormat {
    SevenZ,
    Zip,
    Tar,
    TarGz,
    TarXz,
    TarBz2,
    TarZst,
    Rar,
    Gzip,
    Bzip2,
    Xz,
    Zstd,
    Iso,
    Dmg,
    Cab,
    Wim,
    Arj,
    Lzh,
    Unknown(String),
}

impl ArchiveFormat {
    /// Formats supported for creating new archives in MyZip.
    pub fn writable_formats() -> &'static [ArchiveFormat] {
        &[
            ArchiveFormat::SevenZ,
            ArchiveFormat::Zip,
            ArchiveFormat::Tar,
            ArchiveFormat::TarGz,
            ArchiveFormat::TarXz,
            ArchiveFormat::TarBz2,
        ]
    }

    /// Infer archive format from a file path's extensions (handles compound `.tar.*` and split `.001`).
    pub fn from_path(path: &Path) -> Self {
        let mut lower = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();

        // Strip split-volume numeric suffix like `.001` when inspecting format.
        if let Some((base, suffix)) = lower.rsplit_once('.') {
            if suffix.len() == 3 && suffix.chars().all(|c| c.is_ascii_digit()) && base.contains('.') {
                lower = base.to_string();
            }
        }

        if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
            return Self::TarGz;
        }
        if lower.ends_with(".tar.xz") || lower.ends_with(".txz") {
            return Self::TarXz;
        }
        if lower.ends_with(".tar.bz2") || lower.ends_with(".tbz2") || lower.ends_with(".tbz") {
            return Self::TarBz2;
        }
        if lower.ends_with(".tar.zst") || lower.ends_with(".tzst") {
            return Self::TarZst;
        }

        let ext = lower
            .rsplit_once('.')
            .map(|(_, e)| e)
            .unwrap_or_default();

        match ext {
            "7z" => Self::SevenZ,
            "zip" | "jar" | "war" | "ear" | "ipa" | "apk" | "epub" | "cbz" => Self::Zip,
            "tar" => Self::Tar,
            "rar" | "cbr" => Self::Rar,
            "gz" | "gzip" => Self::Gzip,
            "bz2" | "bzip2" => Self::Bzip2,
            "xz" => Self::Xz,
            "zst" | "zstd" => Self::Zstd,
            "iso" | "udf" => Self::Iso,
            "dmg" => Self::Dmg,
            "cab" => Self::Cab,
            "wim" | "esd" | "swm" => Self::Wim,
            "arj" => Self::Arj,
            "lzh" | "lha" => Self::Lzh,
            "" => Self::Unknown("unknown".to_string()),
            other => Self::Unknown(other.to_string()),
        }
    }

    /// Map 7-Zip's reported `Type = ...` field (with optional path hint for compound `.tar.*`).
    pub fn from_7z_type(raw_type: &str, path_hint: Option<&Path>) -> Self {
        if let Some(p) = path_hint {
            let by_path = Self::from_path(p);
            if by_path.is_compound_tar() {
                return by_path;
            }
        }

        match raw_type.trim().to_ascii_lowercase().as_str() {
            "7z" => Self::SevenZ,
            "zip" => Self::Zip,
            "tar" => Self::Tar,
            "rar" | "rar5" => Self::Rar,
            "gzip" | "gz" => Self::Gzip,
            "bzip2" | "bz2" => Self::Bzip2,
            "xz" => Self::Xz,
            "zstd" | "zst" => Self::Zstd,
            "iso" | "udf" => Self::Iso,
            "dmg" => Self::Dmg,
            "cab" => Self::Cab,
            "wim" => Self::Wim,
            "arj" => Self::Arj,
            "lzh" => Self::Lzh,
            "" => path_hint.map(Self::from_path).unwrap_or_else(|| Self::Unknown("unknown".into())),
            other => Self::Unknown(other.to_string()),
        }
    }

    pub fn display_name(&self) -> &str {
        match self {
            Self::SevenZ => "7Z",
            Self::Zip => "ZIP",
            Self::Tar => "TAR",
            Self::TarGz => "TAR.GZ",
            Self::TarXz => "TAR.XZ",
            Self::TarBz2 => "TAR.BZ2",
            Self::TarZst => "TAR.ZST",
            Self::Rar => "RAR",
            Self::Gzip => "GZIP",
            Self::Bzip2 => "BZIP2",
            Self::Xz => "XZ",
            Self::Zstd => "ZSTD",
            Self::Iso => "ISO",
            Self::Dmg => "DMG",
            Self::Cab => "CAB",
            Self::Wim => "WIM",
            Self::Arj => "ARJ",
            Self::Lzh => "LZH",
            Self::Unknown(s) => s.as_str(),
        }
    }

    pub fn extension(&self) -> &str {
        match self {
            Self::SevenZ => "7z",
            Self::Zip => "zip",
            Self::Tar => "tar",
            Self::TarGz => "tar.gz",
            Self::TarXz => "tar.xz",
            Self::TarBz2 => "tar.bz2",
            Self::TarZst => "tar.zst",
            Self::Rar => "rar",
            Self::Gzip => "gz",
            Self::Bzip2 => "bz2",
            Self::Xz => "xz",
            Self::Zstd => "zst",
            Self::Iso => "iso",
            Self::Dmg => "dmg",
            Self::Cab => "cab",
            Self::Wim => "wim",
            Self::Arj => "arj",
            Self::Lzh => "lzh",
            Self::Unknown(s) => s.as_str(),
        }
    }

    pub fn is_writable(&self) -> bool {
        matches!(
            self,
            Self::SevenZ | Self::Zip | Self::Tar | Self::TarGz | Self::TarXz | Self::TarBz2
        )
    }

    /// Whether the archive supports in-place `add_entries` / `delete_entries` directly via 7zz.
    pub fn supports_in_place_modify(&self) -> bool {
        matches!(self, Self::SevenZ | Self::Zip | Self::Tar)
    }

    pub fn is_compound_tar(&self) -> bool {
        matches!(self, Self::TarGz | Self::TarXz | Self::TarBz2 | Self::TarZst)
    }

    pub fn supports_encryption(&self) -> bool {
        matches!(self, Self::SevenZ | Self::Zip)
    }

    pub fn supports_header_encryption(&self) -> bool {
        matches!(self, Self::SevenZ)
    }

    /// Direct 7-Zip `-t<type>` flag for single-stage formats.
    pub fn seven_zip_type_flag(&self) -> Option<&'static str> {
        match self {
            Self::SevenZ => Some("7z"),
            Self::Zip => Some("zip"),
            Self::Tar => Some("tar"),
            Self::Gzip => Some("gzip"),
            Self::Bzip2 => Some("bzip2"),
            Self::Xz => Some("xz"),
            Self::Zstd => Some("zstd"),
            Self::Wim => Some("wim"),
            _ => None,
        }
    }

    /// Outer compression `-t<type>` flag for compound tar archives.
    pub fn outer_compression_flag(&self) -> Option<&'static str> {
        match self {
            Self::TarGz => Some("gzip"),
            Self::TarXz => Some("xz"),
            Self::TarBz2 => Some("bzip2"),
            Self::TarZst => Some("zstd"),
            _ => None,
        }
    }
}

/// Standard 7-Zip compression levels (`-mx0` through `-mx9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CompressionLevel {
    Store = 0,
    Fastest = 1,
    Fast = 3,
    #[default]
    Normal = 5,
    Maximum = 7,
    Ultra = 9,
}

impl CompressionLevel {
    pub fn all() -> &'static [CompressionLevel] {
        &[
            Self::Store,
            Self::Fastest,
            Self::Fast,
            Self::Normal,
            Self::Maximum,
            Self::Ultra,
        ]
    }

    pub fn as_mx(&self) -> u8 {
        *self as u8
    }

    pub fn from_mx(level: u8) -> Self {
        match level {
            0 => Self::Store,
            1 | 2 => Self::Fastest,
            3 | 4 => Self::Fast,
            5 | 6 => Self::Normal,
            7 | 8 => Self::Maximum,
            _ => Self::Ultra,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Store => "仅存储 (0)",
            Self::Fastest => "最快 (1)",
            Self::Fast => "快速 (3)",
            Self::Normal => "标准 (5)",
            Self::Maximum => "最大 (7)",
            Self::Ultra => "极限 (9)",
        }
    }
}

/// Archive-level metadata parsed from 7-Zip technical listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveInfo {
    pub path: PathBuf,
    pub format: ArchiveFormat,
    pub raw_type: String,
    pub physical_size: u64,
    pub headers_size: Option<u64>,
    pub uncompressed_size: u64,
    pub packed_size: u64,
    pub file_count: usize,
    pub folder_count: usize,
    pub solid: bool,
    pub blocks: Option<u32>,
    pub method: Option<String>,
    pub is_encrypted: bool,
    pub headers_encrypted: bool,
    pub is_compound_tar: bool,
    pub comment: Option<String>,
}

impl ArchiveInfo {
    /// Compression ratio as `packed_size / uncompressed_size` (e.g. `0.42` = 42% of original).
    pub fn compression_ratio(&self) -> f64 {
        if self.uncompressed_size == 0 {
            return 0.0;
        }
        let packed = if self.packed_size > 0 {
            self.packed_size
        } else {
            self.physical_size
        };
        packed as f64 / self.uncompressed_size as f64
    }

    /// Space saved percentage (`(1 - packed/uncompressed) * 100.0`).
    pub fn space_savings_percent(&self) -> f64 {
        if self.uncompressed_size == 0 {
            return 0.0;
        }
        (1.0 - self.compression_ratio()) * 100.0
    }
}

/// Single entry inside an archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveEntry {
    /// Normalized forward-slash path relative to archive root (no leading or trailing `/`).
    pub path: String,
    /// File or directory name (final path segment).
    pub name: String,
    /// Normalized parent directory path (`""` for top-level entries).
    pub parent_path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub symlink_target: Option<String>,
    #[serde(default)]
    pub hardlink_target: Option<String>,
    pub size: u64,
    pub packed_size: Option<u64>,
    pub modified: Option<String>,
    pub crc: Option<String>,
    pub attributes: Option<String>,
    pub method: Option<String>,
    pub encrypted: bool,
    pub block: Option<u32>,
    pub extension: Option<String>,
}

impl ArchiveEntry {
    /// Entry compression ratio (`packed / size`), if both sizes are known and non-zero.
    pub fn compression_ratio(&self) -> Option<f64> {
        if self.is_dir || self.size == 0 {
            return None;
        }
        self.packed_size.map(|p| p as f64 / self.size as f64)
    }
}

/// Full result of listing an archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveListing {
    pub info: ArchiveInfo,
    pub entries: Vec<ArchiveEntry>,
}

/// Bandizip-style extraction target mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ExtractMode {
    /// Smart Auto-Extract: single root folder -> extract directly;
    /// multiple top-level entries or single root file -> create `<archive_stem>` folder.
    #[default]
    SmartAuto,
    /// Always create a `<archive_stem>` folder under the destination directory.
    AlwaysCreateFolder,
    /// Always extract directly into the destination directory.
    Direct,
}

/// File overwrite / collision handling policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ConflictPolicy {
    #[default]
    Overwrite,
    Skip,
    AutoRename,
}

impl ConflictPolicy {
    /// Corresponding 7-Zip `-ao*` switch.
    pub fn seven_zip_flag(&self) -> &'static str {
        match self {
            Self::Overwrite => "-aoa",
            Self::Skip => "-aos",
            Self::AutoRename => "-aou",
        }
    }
}

/// Options for extracting an archive or a subset of entries.
#[derive(Clone, Serialize, Deserialize)]
pub struct ExtractOptions {
    pub destination: PathBuf,
    pub mode: ExtractMode,
    pub conflict_policy: ConflictPolicy,
    /// Specific archive-relative paths to extract (`None` = extract all).
    pub selected_paths: Option<Vec<String>>,
    pub password: Option<String>,
    pub exclude_macos_junk: bool,
    /// When `true` uses `7zz x` (full paths); when `false` uses `7zz e` (flat).
    pub preserve_paths: bool,
    /// Validate every entry against Zip Slip & dangerous symlinks before extracting.
    pub validate_paths: bool,
}

impl fmt::Debug for ExtractOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtractOptions")
            .field("destination", &self.destination)
            .field("mode", &self.mode)
            .field("conflict_policy", &self.conflict_policy)
            .field("selected_paths", &self.selected_paths)
            .field("password", &self.password.as_ref().map(|_| "***"))
            .field("exclude_macos_junk", &self.exclude_macos_junk)
            .field("preserve_paths", &self.preserve_paths)
            .field("validate_paths", &self.validate_paths)
            .finish()
    }
}

impl ExtractOptions {
    pub fn smart_to(destination: impl Into<PathBuf>) -> Self {
        Self {
            destination: destination.into(),
            mode: ExtractMode::SmartAuto,
            conflict_policy: ConflictPolicy::Overwrite,
            selected_paths: None,
            password: None,
            exclude_macos_junk: true,
            preserve_paths: true,
            validate_paths: true,
        }
    }
}

/// Why `analyze_smart_extract` chose a particular target directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SmartExtractReason {
    SingleRootFolder,
    SingleRootFile,
    MultipleTopLevelEntries,
    EmptyArchive,
    ForcedAlwaysFolder,
    ForcedDirect,
}

/// Output of the Bandizip Smart Extract planner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartExtractDecision {
    /// Directory passed to 7-Zip `-o<target_dir>`.
    pub target_dir: PathBuf,
    /// Whether a new `<archive_stem>` subfolder is created for extraction.
    pub create_subfolder: bool,
    /// Name of the created subfolder, if any.
    pub subfolder_name: Option<String>,
    /// Name of the archive's single top-level root folder, if applicable.
    pub single_root_folder: Option<String>,
    pub reason: SmartExtractReason,
}

/// Existing file/symlink conflict detected prior to extracting an archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractConflict {
    pub entry_path: String,
    pub target_path: PathBuf,
    pub archive_size: u64,
    pub existing_size: Option<u64>,
}

/// Final outcome of an extraction operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractResult {
    /// Final directory to open/reveal in Finder.
    pub output_dir: PathBuf,
    /// Subfolder created under `destination`, if any.
    pub created_subfolder: Option<PathBuf>,
    pub extracted_files: usize,
    pub smart_decision: Option<SmartExtractDecision>,
}

/// Options for creating a new archive.
#[derive(Clone, Serialize, Deserialize)]
pub struct CompressOptions {
    pub format: ArchiveFormat,
    pub level: CompressionLevel,
    pub password: Option<String>,
    /// Encrypt archive headers (`-mhe=on`, supported for `.7z`).
    pub encrypt_headers: bool,
    /// Use AES-256 encryption (`-mem=AES256` for `.zip`; `.7z` uses AES-256 natively).
    pub use_aes256: bool,
    /// Optional split volume size string accepted by 7-Zip, e.g. `"10m"`, `"100m"`, `"700m"`, `"4g"`.
    pub split_volume: Option<String>,
    /// Exclude `.DS_Store`, `._*`, and `__MACOSX` entries.
    pub exclude_macos_junk: bool,
    /// Thread count (`None` = `-mmt=on` auto-detect all cores).
    pub threads: Option<u32>,
    /// Optional solid archive mode for `.7z`.
    pub solid: Option<bool>,
    /// Store symbolic links as links (`-snl`) instead of following them.
    pub store_symlinks: bool,
}

impl fmt::Debug for CompressOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompressOptions")
            .field("format", &self.format)
            .field("level", &self.level)
            .field("password", &self.password.as_ref().map(|_| "***"))
            .field("encrypt_headers", &self.encrypt_headers)
            .field("use_aes256", &self.use_aes256)
            .field("split_volume", &self.split_volume)
            .field("exclude_macos_junk", &self.exclude_macos_junk)
            .field("threads", &self.threads)
            .field("solid", &self.solid)
            .field("store_symlinks", &self.store_symlinks)
            .finish()
    }
}

impl Default for CompressOptions {
    fn default() -> Self {
        Self {
            format: ArchiveFormat::SevenZ,
            level: CompressionLevel::Normal,
            password: None,
            encrypt_headers: false,
            use_aes256: true,
            split_volume: None,
            exclude_macos_junk: true,
            threads: None,
            solid: None,
            store_symlinks: false,
        }
    }
}

/// High-level phase for progress reporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProgressPhase {
    Scanning,
    Listing,
    Extracting,
    Compressing,
    Testing,
    Updating,
    Deleting,
    Finalizing,
}

/// Streaming progress update emitted during 7-Zip operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub phase: ProgressPhase,
    pub percent: f32,
    pub current_file: Option<String>,
    pub processed_items: Option<u64>,
    pub message: Option<String>,
}

/// Result of running an archive integrity test (`7zz t`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestResult {
    pub archive_path: PathBuf,
    pub ok: bool,
    pub tested_files: usize,
    pub tested_folders: usize,
    pub errors: Vec<String>,
    pub summary: String,
}

/// Result of extracting a single entry to a safe temporary location for Quick Preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewResult {
    pub entry_path: String,
    pub temp_file: PathBuf,
    pub size: u64,
    pub is_text: bool,
    pub text_preview: Option<String>,
    pub truncated: bool,
}

/// Sort columns for the archive file browser table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SortColumn {
    #[default]
    Name,
    Size,
    PackedSize,
    Ratio,
    Modified,
    Kind,
}

/// Sort order direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SortDirection {
    #[default]
    Ascending,
    Descending,
}

impl SortDirection {
    pub fn toggled(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

/// Metadata describing the located `7zz` binary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineVersionInfo {
    pub version: String,
    pub raw_banner: String,
    pub arch: Option<String>,
    pub release_date: Option<String>,
    pub binary_path: PathBuf,
}

/// Strongly typed errors returned by `myzip-core`.
#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("未找到 7-Zip 引擎: {0}")]
    EngineNotFound(String),

    #[error("密码错误，请重新输入")]
    WrongPassword,

    #[error("该压缩包已加密文件头，需要输入密码才能打开")]
    EncryptedHeaderNeedsPassword,

    #[error("操作已取消")]
    Cancelled,

    #[error("检测到不安全的路径 ({path}): {reason}")]
    UnsafePath { path: String, reason: String },

    #[error("压缩包已损坏或无法读取: {0}")]
    CorruptedArchive(String),

    #[error("不支持的压缩包格式或操作: {0}")]
    UnsupportedFormat(String),

    #[error("文件过大无法预览 ({path}: {size} 字节，上限 {max_bytes} 字节)")]
    EntryTooLarge {
        path: String,
        size: u64,
        max_bytes: u64,
    },

    #[error("无效的输入参数: {0}")]
    InvalidInput(String),

    #[error("7-Zip 命令执行失败 (退出码: {exit_code:?}): {message}")]
    CommandFailed {
        exit_code: Option<i32>,
        message: String,
    },

    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
}
