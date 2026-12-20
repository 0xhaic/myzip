use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Local, TimeZone};
use gpui::{Pixels, Point};
use myzip_core::{
    ArchiveEntry, ArchiveError, ArchiveFormat, ArchiveInfo, ArchiveListing, ArchiveTree,
    CancelToken, CompressionLevel, ConflictPolicy, ExtractMode, ExtractOptions, PreviewResult,
    ProgressPhase, SortColumn, SortDirection, TestResult, TreeNode, analyze_smart_extract,
    archive_stem,
};
use serde::{Deserialize, Serialize};

use crate::theme::ThemeMode;

/// Maximum number of recent archives retained in `settings.json`.
pub const MAX_RECENT_ARCHIVES: usize = 8;

/// Primary bundle identifier of the MyZip app.
pub const MYZIP_BUNDLE_ID: &str = "com.myzip.app";

/// Bundle identifier of the embedded background document-handler helper app
/// (`MyZip.app/Contents/Library/LoginItems/MyZipHelper.app`).
pub const MYZIP_HELPER_BUNDLE_ID: &str = "com.myzip.app.helper";

/// Atomically write `content` to `path` via a sibling temporary file, `sync_all`, and `rename`.
fn write_file_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{pid}"));
    let write_res = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

/// Top-level view mode of the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppView {
    Home,
    ArchiveBrowser,
}

/// File table browsing mode inside an open archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BrowseViewMode {
    #[default]
    Tree,
    Flat,
}

/// Identifies every keyboard-editable text field across the app and modals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextFieldId {
    Search,
    PasswordDialog,
    ExtractDestination,
    ExtractPassword,
    CompressOutputDir,
    CompressOutputName,
    CompressPassword,
    CompressPasswordConfirm,
    CompressCustomSplit,
}

impl TextFieldId {
    pub fn is_masked_password(self) -> bool {
        matches!(
            self,
            Self::PasswordDialog
                | Self::ExtractPassword
                | Self::CompressPassword
                | Self::CompressPasswordConfirm
        )
    }
}

/// A recently opened archive record persisted in `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentArchive {
    pub path: PathBuf,
    pub format_label: String,
    pub size_bytes: u64,
    pub opened_at_unix: i64,
}

impl RecentArchive {
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive")
            .to_string()
    }

    pub fn parent_display(&self) -> String {
        self.path
            .parent()
            .map(shorten_home_path)
            .unwrap_or_default()
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }
}

/// Finder Sync Extension bundle identifier (`finder-extension/Info.plist`).
pub const FINDER_EXTENSION_BUNDLE_ID: &str = "com.myzip.app.FinderSync";

/// Logical group for Finder right-click submenu items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FinderMenuGroup {
    Compress,
    Extract,
}

/// Canonical 10 action IDs shared between MyZip Settings and `MyZipFinderSync.appex`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinderMenuItemId {
    CompressDialog,
    #[serde(rename = "compress_7z")]
    Compress7z,
    CompressZip,
    CompressTarGz,
    CompressEncrypted,
    SmartExtract,
    ExtractToFolder,
    ExtractDialog,
    BrowseArchive,
    TestArchive,
}

impl FinderMenuItemId {
    pub const fn all() -> &'static [Self] {
        &[
            Self::CompressDialog,
            Self::Compress7z,
            Self::CompressZip,
            Self::CompressTarGz,
            Self::CompressEncrypted,
            Self::SmartExtract,
            Self::ExtractToFolder,
            Self::ExtractDialog,
            Self::BrowseArchive,
            Self::TestArchive,
        ]
    }

    pub const fn compress_items() -> &'static [Self] {
        &[
            Self::CompressDialog,
            Self::Compress7z,
            Self::CompressZip,
            Self::CompressTarGz,
            Self::CompressEncrypted,
        ]
    }

    pub const fn extract_items() -> &'static [Self] {
        &[
            Self::SmartExtract,
            Self::ExtractToFolder,
            Self::ExtractDialog,
            Self::BrowseArchive,
            Self::TestArchive,
        ]
    }

    pub const fn default_enabled() -> &'static [Self] {
        &[
            Self::CompressDialog,
            Self::Compress7z,
            Self::CompressZip,
            Self::CompressEncrypted,
            Self::SmartExtract,
            Self::ExtractToFolder,
            Self::ExtractDialog,
            Self::BrowseArchive,
        ]
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::CompressDialog => "compress_dialog",
            Self::Compress7z => "compress_7z",
            Self::CompressZip => "compress_zip",
            Self::CompressTarGz => "compress_tar_gz",
            Self::CompressEncrypted => "compress_encrypted",
            Self::SmartExtract => "smart_extract",
            Self::ExtractToFolder => "extract_to_folder",
            Self::ExtractDialog => "extract_dialog",
            Self::BrowseArchive => "browse_archive",
            Self::TestArchive => "test_archive",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim() {
            "compress_dialog" => Some(Self::CompressDialog),
            "compress_7z" => Some(Self::Compress7z),
            "compress_zip" => Some(Self::CompressZip),
            "compress_tar_gz" => Some(Self::CompressTarGz),
            "compress_encrypted" => Some(Self::CompressEncrypted),
            "smart_extract" => Some(Self::SmartExtract),
            "extract_to_folder" => Some(Self::ExtractToFolder),
            "extract_dialog" => Some(Self::ExtractDialog),
            "browse_archive" => Some(Self::BrowseArchive),
            "test_archive" => Some(Self::TestArchive),
            _ => None,
        }
    }

    pub const fn group(self) -> FinderMenuGroup {
        match self {
            Self::CompressDialog
            | Self::Compress7z
            | Self::CompressZip
            | Self::CompressTarGz
            | Self::CompressEncrypted => FinderMenuGroup::Compress,
            Self::SmartExtract
            | Self::ExtractToFolder
            | Self::ExtractDialog
            | Self::BrowseArchive
            | Self::TestArchive => FinderMenuGroup::Extract,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::CompressDialog => "压缩为…",
            Self::Compress7z => "快速压缩为 .7z",
            Self::CompressZip => "快速压缩为 .zip",
            Self::CompressTarGz => "快速压缩为 .tar.gz",
            Self::CompressEncrypted => "加密压缩…",
            Self::SmartExtract => "智能解压到当前位置",
            Self::ExtractToFolder => "解压到同名文件夹",
            Self::ExtractDialog => "解压到…",
            Self::BrowseArchive => "用 MyZip 浏览",
            Self::TestArchive => "测试压缩包完整性",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::CompressDialog => "打开新建压缩包弹窗，自定义格式、级别与加密",
            Self::Compress7z => "直接将所选项目打包为 .7z 文件",
            Self::CompressZip => "直接将所选项目打包为通用 .zip 文件",
            Self::CompressTarGz => "直接将所选项目打包为 .tar.gz 归档",
            Self::CompressEncrypted => "打开新建弹窗并聚焦密码框，使用 AES-256 加密",
            Self::SmartExtract => "单文件夹直接解压，多项目自动新建目录避免套娃",
            Self::ExtractToFolder => "始终创建以压缩包命名的子文件夹并解压",
            Self::ExtractDialog => "打开解压设置弹窗，自定义目标目录与冲突策略",
            Self::BrowseArchive => "在 MyZip 主窗口中预览与管理压缩包内容",
            Self::TestArchive => "快速校验压缩包数据与 CRC 完整性",
        }
    }
}

/// User-selected items displayed inside Finder's "MyZip ▸" right-click submenu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FinderMenuConfig {
    pub enabled: Vec<FinderMenuItemId>,
}

impl Default for FinderMenuConfig {
    fn default() -> Self {
        Self {
            enabled: FinderMenuItemId::default_enabled().to_vec(),
        }
    }
}

#[derive(Serialize)]
struct FinderExtensionConfigPayload<'a> {
    version: u32,
    enabled: Vec<&'a str>,
}

impl FinderMenuConfig {
    pub fn is_enabled(&self, id: FinderMenuItemId) -> bool {
        self.enabled.contains(&id)
    }

    pub fn toggle(&mut self, id: FinderMenuItemId) {
        if let Some(pos) = self.enabled.iter().position(|x| *x == id) {
            self.enabled.remove(pos);
        } else {
            self.enabled.push(id);
            self.normalize_order();
        }
    }

    pub fn set_all(&mut self, enable: bool) {
        if enable {
            self.enabled = FinderMenuItemId::all().to_vec();
        } else {
            self.enabled.clear();
        }
    }

    pub fn reset_defaults(&mut self) {
        self.enabled = FinderMenuItemId::default_enabled().to_vec();
    }

    pub fn enabled_count(&self) -> usize {
        self.enabled.len()
    }

    fn normalize_order(&mut self) {
        let mut ordered = Vec::with_capacity(self.enabled.len());
        for item in FinderMenuItemId::all() {
            if self.enabled.contains(item) {
                ordered.push(*item);
            }
        }
        self.enabled = ordered;
    }

    /// Path readable by the sandboxed `com.myzip.app.FinderSync` extension.
    pub fn extension_config_path() -> PathBuf {
        if let Ok(custom) = std::env::var("MYZIP_FINDER_MENU_PATH") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        PathBuf::from(home)
            .join("Library")
            .join("Containers")
            .join(FINDER_EXTENSION_BUNDLE_ID)
            .join("Data")
            .join("Library")
            .join("Application Support")
            .join("MyZip")
            .join("finder_menu.json")
    }

    /// Persist `finder_menu.json` into the Finder Sync Extension's container directory
    /// so right-click menu edits take effect immediately in Finder.
    pub fn sync_to_extension(&self) {
        let path = Self::extension_config_path();
        let payload = FinderExtensionConfigPayload {
            version: 1,
            enabled: FinderMenuItemId::all()
                .iter()
                .filter(|id| self.is_enabled(**id))
                .map(|id| id.id())
                .collect(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&payload) {
            let _ = write_file_atomic(&path, &json);
        }
    }
}

/// Registration/enablement state of `MyZipFinderSync.appex` detected via `pluginkit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinderExtensionState {
    Enabled,
    Disabled,
    NotRegistered,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct FinderExtensionStatus {
    pub state: FinderExtensionState,
    pub detail: String,
}

impl Default for FinderExtensionStatus {
    fn default() -> Self {
        Self {
            state: FinderExtensionState::Unknown,
            detail: "尚未检测访达扩展状态".to_string(),
        }
    }
}

impl FinderExtensionStatus {
    pub fn detect() -> Self {
        let output = std::process::Command::new("/usr/bin/pluginkit")
            .args(["-m", "-v", "-i", FINDER_EXTENSION_BUNDLE_ID])
            .output();
        match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                Self::parse_pluginkit_output(&stdout)
            }
            Err(e) => Self {
                state: FinderExtensionState::Unknown,
                detail: format!("无法查询扩展状态：{e}"),
            },
        }
    }

    pub fn parse_pluginkit_output(stdout: &str) -> Self {
        let mut saw_enabled = false;
        let mut saw_disabled = false;
        let mut saw_entry = false;
        for line in stdout.lines() {
            let trimmed = line.trim_start();
            if !trimmed.contains(FINDER_EXTENSION_BUNDLE_ID) {
                continue;
            }
            saw_entry = true;
            if trimmed.starts_with('+') {
                saw_enabled = true;
            } else if trimmed.starts_with('-') {
                saw_disabled = true;
            }
        }
        if saw_enabled {
            Self {
                state: FinderExtensionState::Enabled,
                detail: "访达扩展已启用，右键点击文件/文件夹即可看到「MyZip ▸」菜单。".to_string(),
            }
        } else if saw_disabled || saw_entry {
            Self {
                state: FinderExtensionState::Disabled,
                detail: "访达扩展已注册但尚未启用，点击「启用扩展」或在系统设置中勾选开启。"
                    .to_string(),
            }
        } else {
            Self {
                state: FinderExtensionState::NotRegistered,
                detail: "未检测到已注册的访达扩展（请通过 MyZip.app 启动，或点击「启用扩展」注册）。"
                    .to_string(),
            }
        }
    }
}

/// Read-only snapshot of whether MyZip (main app or embedded background helper) is the
/// system default handler for common archive formats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultArchiveToolStatus {
    /// True when every checked archive UTI resolves to MyZip or its embedded helper.
    pub is_default: bool,
    /// True when every checked archive UTI resolves specifically to the embedded helper.
    pub uses_helper: bool,
    /// Current default handler bundle identifier for `public.zip-archive`, if known.
    pub zip_handler: Option<String>,
    /// Number of checked archive UTIs that resolve to MyZip or its helper.
    pub matched_utis: usize,
    /// Number of archive UTIs checked.
    pub total_utis: usize,
}

impl Default for DefaultArchiveToolStatus {
    fn default() -> Self {
        Self {
            is_default: false,
            uses_helper: false,
            zip_handler: None,
            matched_utis: 0,
            total_utis: COMMON_ARCHIVE_UTIS.len(),
        }
    }
}

impl DefaultArchiveToolStatus {
    /// Read-only check across `COMMON_ARCHIVE_UTIS`; never modifies LaunchServices.
    pub fn detect() -> Self {
        let mut matched_utis = 0usize;
        let mut helper_matched_utis = 0usize;
        let mut zip_handler: Option<String> = None;
        let mut total_utis = 0usize;
        for uti in COMMON_ARCHIVE_UTIS {
            total_utis += 1;
            let handler = default_handler_bundle_id_for_content_type(uti);
            if *uti == "public.zip-archive" {
                zip_handler = handler.clone();
            }
            if let Some(id) = handler.as_deref()
                && (id.eq_ignore_ascii_case(MYZIP_BUNDLE_ID)
                    || id.eq_ignore_ascii_case(MYZIP_HELPER_BUNDLE_ID))
            {
                matched_utis += 1;
                if id.eq_ignore_ascii_case(MYZIP_HELPER_BUNDLE_ID) {
                    helper_matched_utis += 1;
                }
            }
        }
        Self {
            is_default: total_utis > 0 && matched_utis == total_utis,
            uses_helper: total_utis > 0 && helper_matched_utis == total_utis,
            zip_handler,
            matched_utis,
            total_utis,
        }
    }

    pub fn label(&self) -> &'static str {
        if self.is_default {
            "已是默认压缩工具"
        } else {
            "尚未设为默认"
        }
    }
}

/// Action dispatched into MyZip from the Finder Sync Extension via `myzip://finder?...`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinderActionRequest {
    pub action: FinderMenuItemId,
    pub paths: Vec<PathBuf>,
}

/// Initial launch payload parsed from CLI args or macOS `on_open_urls`.
#[derive(Debug, Clone)]
pub enum InitialLaunchEvent {
    OpenPath(PathBuf),
    FinderAction(FinderActionRequest),
    /// Dispatched by the embedded `MyZipHelper.app` via `myzip://double-click?path=...`.
    DoubleClickArchive(PathBuf),
}

/// Default action when double-clicking an archive in Finder or opening it from the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DoubleClickArchiveAction {
    /// Open the archive in MyZip's browser window (default behavior).
    #[default]
    OpenInMyZip,
    /// Immediately run Bandizip Smart Auto-Extract without opening the browser window.
    SmartExtract,
}

impl DoubleClickArchiveAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenInMyZip => "用 MyZip 打开",
            Self::SmartExtract => "智能解压",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::OpenInMyZip => "在 MyZip 窗口中浏览压缩包内容",
            Self::SmartExtract => {
                "不打开浏览窗口，按智能解压规则直接解压到压缩包所在目录"
            }
        }
    }
}

/// Persistent user preferences saved at `~/Library/Application Support/MyZip/settings.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UserPreferences {
    pub default_extract_mode: ExtractMode,
    pub default_conflict_policy: ConflictPolicy,
    /// When `true`, clicking toolbar "智能解压" immediately extracts to the archive's parent directory.
    /// When `false`, opens the Extract Settings dialog pre-selected to SmartAuto.
    pub smart_extract_direct: bool,
    pub reveal_after_extract: bool,
    pub default_compress_format: ArchiveFormat,
    pub default_compress_level: CompressionLevel,
    pub exclude_macos_junk: bool,
    pub theme_mode: ThemeMode,
    pub recent_archives: Vec<RecentArchive>,
    pub finder_menu: FinderMenuConfig,
    pub double_click_archive_action: DoubleClickArchiveAction,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            default_extract_mode: ExtractMode::SmartAuto,
            default_conflict_policy: ConflictPolicy::AutoRename,
            smart_extract_direct: true,
            reveal_after_extract: true,
            default_compress_format: ArchiveFormat::SevenZ,
            default_compress_level: CompressionLevel::Normal,
            exclude_macos_junk: true,
            theme_mode: ThemeMode::System,
            recent_archives: Vec::new(),
            finder_menu: FinderMenuConfig::default(),
            double_click_archive_action: DoubleClickArchiveAction::OpenInMyZip,
        }
    }
}

impl UserPreferences {
    pub fn settings_path() -> PathBuf {
        if let Ok(custom) = std::env::var("MYZIP_SETTINGS_PATH") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("MyZip")
            .join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::settings_path();
        let prefs = Self::load_from_path(&path);
        prefs.finder_menu.sync_to_extension();
        prefs
    }

    /// Read preferences without side effects (no backup writes, no extension sync).
    /// Suitable for lightweight read-only classification checks.
    pub fn peek() -> Self {
        Self::peek_from_path(&Self::settings_path())
    }

    pub fn peek_from_path(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str::<Self>(&raw)
                .unwrap_or_else(|_| Self::salvage_from_json(&raw)),
            Err(_) => Self::default(),
        }
    }

    /// Load preferences from `path` with field-level fault tolerance.
    ///
    /// - Missing file -> defaults.
    /// - Valid JSON -> full parse.
    /// - Invalid JSON -> backs up raw content to `<path>.bak`, then salvages every valid field
    ///   individually so a single corrupted field never resets unrelated settings.
    pub fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        if let Ok(prefs) = serde_json::from_str::<Self>(&raw) {
            return prefs;
        }

        let mut backup_os = path.as_os_str().to_os_string();
        backup_os.push(".bak");
        let _ = write_file_atomic(Path::new(&backup_os), &raw);

        Self::salvage_from_json(&raw)
    }

    fn salvage_from_json(raw: &str) -> Self {
        let mut prefs = Self::default();
        let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw)
        else {
            return prefs;
        };

        fn take<T: serde::de::DeserializeOwned>(
            map: &serde_json::Map<String, serde_json::Value>,
            key: &str,
            target: &mut T,
        ) {
            if let Some(value) = map.get(key)
                && let Ok(parsed) = serde_json::from_value::<T>(value.clone())
            {
                *target = parsed;
            }
        }

        take(&map, "default_extract_mode", &mut prefs.default_extract_mode);
        take(
            &map,
            "default_conflict_policy",
            &mut prefs.default_conflict_policy,
        );
        take(&map, "smart_extract_direct", &mut prefs.smart_extract_direct);
        take(
            &map,
            "reveal_after_extract",
            &mut prefs.reveal_after_extract,
        );
        take(
            &map,
            "default_compress_format",
            &mut prefs.default_compress_format,
        );
        take(
            &map,
            "default_compress_level",
            &mut prefs.default_compress_level,
        );
        take(
            &map,
            "exclude_macos_junk",
            &mut prefs.exclude_macos_junk,
        );
        take(&map, "theme_mode", &mut prefs.theme_mode);
        take(&map, "recent_archives", &mut prefs.recent_archives);
        take(&map, "finder_menu", &mut prefs.finder_menu);
        take(
            &map,
            "double_click_archive_action",
            &mut prefs.double_click_archive_action,
        );
        prefs
    }

    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        write_file_atomic(path, &json)
    }

    pub fn save(&self) {
        let path = Self::settings_path();
        let _ = self.save_to_path(&path);
        self.finder_menu.sync_to_extension();
    }

    pub fn record_recent(&mut self, path: &Path, info: &ArchiveInfo) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let size_bytes = if info.physical_size > 0 {
            info.physical_size
        } else {
            fs::metadata(path).map(|m| m.len()).unwrap_or(0)
        };
        let entry = RecentArchive {
            path: path.to_path_buf(),
            format_label: info.format.display_name().to_string(),
            size_bytes,
            opened_at_unix: now,
        };
        self.recent_archives.retain(|item| item.path != entry.path);
        self.recent_archives.insert(0, entry);
        self.recent_archives.truncate(MAX_RECENT_ARCHIVES);
        self.save();
    }
}

/// Pure check for silent Smart Extract launch: opening a known archive externally while the
/// user has configured double-click to run Smart Extract directly AND MyZip is that file
/// type's system default handler.
pub fn should_silent_launch(
    event: Option<&InitialLaunchEvent>,
    prefs: &UserPreferences,
) -> bool {
    should_silent_launch_with_handler(event, prefs, is_myzip_default_handler_for_path)
}

#[cfg(target_os = "macos")]
mod launch_services {
    use std::ffi::{CStr, c_char, c_long, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    type CFAllocatorRef = *const c_void;
    type CFBundleRef = *const c_void;
    type CFErrorRef = *const c_void;
    type CFIndex = c_long;
    type CFStringEncoding = u32;
    type CFStringRef = *const c_void;
    type CFTypeRef = *const c_void;
    type CFURLRef = *const c_void;
    type Boolean = u8;
    type LSRolesMask = u32;
    type OSStatus = i32;

    const CF_STRING_ENCODING_UTF8: CFStringEncoding = 0x0800_0100;
    const LS_ROLES_ALL: LSRolesMask = 0xFFFF_FFFF;
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(
            allocator: CFAllocatorRef,
            buffer: *const u8,
            buf_len: CFIndex,
            is_directory: Boolean,
        ) -> CFURLRef;
        fn CFBundleCreate(allocator: CFAllocatorRef, bundle_url: CFURLRef) -> CFBundleRef;
        fn CFBundleGetIdentifier(bundle: CFBundleRef) -> CFStringRef;
        fn CFBundleGetMainBundle() -> CFBundleRef;
        fn CFStringGetCString(
            string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: CFIndex,
            encoding: CFStringEncoding,
        ) -> Boolean;
        fn CFStringCreateWithBytes(
            allocator: CFAllocatorRef,
            bytes: *const u8,
            num_bytes: CFIndex,
            encoding: CFStringEncoding,
            is_external_representation: Boolean,
        ) -> CFStringRef;
        fn CFRelease(cf: CFTypeRef);
    }

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn LSGetApplicationForURL(
            in_url: CFURLRef,
            in_role_mask: LSRolesMask,
            out_app_ref: *mut c_void,
            out_app_url: *mut CFURLRef,
        ) -> OSStatus;
        fn LSSetDefaultRoleHandlerForContentType(
            in_content_type: CFStringRef,
            in_role: LSRolesMask,
            in_handler_bundle_id: CFStringRef,
        ) -> OSStatus;
        fn LSCopyDefaultRoleHandlerForContentType(
            in_content_type: CFStringRef,
            in_role: LSRolesMask,
        ) -> CFStringRef;
        fn LSCopyApplicationURLsForBundleIdentifier(
            in_bundle_identifier: CFStringRef,
            out_error: *mut CFErrorRef,
        ) -> *const c_void;
    }

    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    type LsCopyDefaultApplicationUrlFn = unsafe extern "C" fn(
        in_url: CFURLRef,
        in_role_mask: LSRolesMask,
        out_error: *mut CFErrorRef,
    ) -> CFURLRef;

    fn cf_string_to_utf8(string: CFStringRef) -> Option<String> {
        if string.is_null() {
            return None;
        }
        let mut buf = [0 as c_char; 1024];
        // SAFETY: `string` is a valid CFStringRef and `buf` is valid for 1024 bytes.
        let ok = unsafe {
            CFStringGetCString(
                string,
                buf.as_mut_ptr(),
                buf.len() as CFIndex,
                CF_STRING_ENCODING_UTF8,
            )
        };
        if ok == 0 {
            return None;
        }
        // SAFETY: `CFStringGetCString` NUL-terminated the buffer on success.
        let text = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().ok()?;
        Some(text.to_string())
    }

    fn copy_default_application_url(file_url: CFURLRef) -> CFURLRef {
        // Prefer modern `LSCopyDefaultApplicationURLForURL` when exported; fall back to
        // `LSGetApplicationForURL` otherwise.
        // SAFETY: `RTLD_DEFAULT` + static NUL-terminated symbol name.
        let sym = unsafe { dlsym(RTLD_DEFAULT, c"LSCopyDefaultApplicationURLForURL".as_ptr()) };
        if !sym.is_null() {
            // SAFETY: symbol has the documented C signature of
            // `LSCopyDefaultApplicationURLForURL` when present in LaunchServices.
            let func: LsCopyDefaultApplicationUrlFn = unsafe { std::mem::transmute(sym) };
            // SAFETY: `file_url` is valid; outError is NULL.
            let url = unsafe { func(file_url, LS_ROLES_ALL, std::ptr::null_mut()) };
            if !url.is_null() {
                return url;
            }
        }
        let mut app_url: CFURLRef = std::ptr::null();
        // SAFETY: `file_url` is valid; `app_url` is a valid out-pointer; outAppRef is NULL.
        let status = unsafe {
            LSGetApplicationForURL(file_url, LS_ROLES_ALL, std::ptr::null_mut(), &mut app_url)
        };
        if status == 0 { app_url } else { std::ptr::null() }
    }

    pub(super) fn default_handler_bundle_id_for_path(path: &Path) -> Option<String> {
        let bytes = path.as_os_str().as_bytes();
        if bytes.is_empty() {
            return None;
        }
        // SAFETY: `bytes` is a valid path buffer; returns +1 retained CFURLRef or NULL.
        let file_url = unsafe {
            CFURLCreateFromFileSystemRepresentation(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as CFIndex,
                path.is_dir() as Boolean,
            )
        };
        if file_url.is_null() {
            return None;
        }
        let app_url = copy_default_application_url(file_url);
        // SAFETY: `file_url` was created above and is owned here.
        unsafe { CFRelease(file_url) };
        if app_url.is_null() {
            return None;
        }
        // SAFETY: `app_url` is a +1 retained CFURLRef.
        let bundle = unsafe { CFBundleCreate(std::ptr::null(), app_url) };
        // SAFETY: `app_url` is owned here and no longer needed after CFBundleCreate.
        unsafe { CFRelease(app_url) };
        if bundle.is_null() {
            return None;
        }
        // SAFETY: `bundle` is a valid CFBundleRef; the returned identifier is not owned.
        let id = cf_string_to_utf8(unsafe { CFBundleGetIdentifier(bundle) });
        // SAFETY: `bundle` was created via CFBundleCreate and is owned here.
        unsafe { CFRelease(bundle) };
        id
    }

    pub(super) fn current_bundle_identifier() -> Option<String> {
        // SAFETY: `CFBundleGetMainBundle` returns a non-owned CFBundleRef (or NULL).
        let bundle = unsafe { CFBundleGetMainBundle() };
        if bundle.is_null() {
            return None;
        }
        // SAFETY: `bundle` is valid for process lifetime; identifier is not owned.
        cf_string_to_utf8(unsafe { CFBundleGetIdentifier(bundle) })
    }

    fn cf_string_from_str(text: &str) -> CFStringRef {
        // SAFETY: `text.as_ptr()` is valid for `text.len()` bytes; CFString copies them.
        unsafe {
            CFStringCreateWithBytes(
                std::ptr::null(),
                text.as_ptr(),
                text.len() as CFIndex,
                CF_STRING_ENCODING_UTF8,
                0,
            )
        }
    }

    pub(super) fn set_default_role_handler(content_type: &str, bundle_id: &str) -> OSStatus {
        // SAFETY: valid UTF-8 strings; all created CFStringRefs are released.
        unsafe {
            let uti_cf = cf_string_from_str(content_type);
            if uti_cf.is_null() {
                return -1;
            }
            let bundle_cf = cf_string_from_str(bundle_id);
            if bundle_cf.is_null() {
                CFRelease(uti_cf);
                return -1;
            }
            let status = LSSetDefaultRoleHandlerForContentType(uti_cf, LS_ROLES_ALL, bundle_cf);
            CFRelease(bundle_cf);
            CFRelease(uti_cf);
            status
        }
    }

    /// Returns `true` when LaunchServices knows about an application bundle with this identifier.
    pub(super) fn bundle_is_registered(bundle_id: &str) -> bool {
        // SAFETY: valid UTF-8 CFString; the returned +1 CFArrayRef (if any) is released.
        unsafe {
            let id_cf = cf_string_from_str(bundle_id);
            if id_cf.is_null() {
                return false;
            }
            let urls = LSCopyApplicationURLsForBundleIdentifier(id_cf, std::ptr::null_mut());
            CFRelease(id_cf);
            if urls.is_null() {
                return false;
            }
            CFRelease(urls);
            true
        }
    }

    pub(super) fn default_role_handler_for_content_type(content_type: &str) -> Option<String> {
        // SAFETY: valid UTF-8 string; created/received CF objects are released.
        unsafe {
            let uti_cf = cf_string_from_str(content_type);
            if uti_cf.is_null() {
                return None;
            }
            let handler_cf = LSCopyDefaultRoleHandlerForContentType(uti_cf, LS_ROLES_ALL);
            CFRelease(uti_cf);
            if handler_cf.is_null() {
                return None;
            }
            let id = cf_string_to_utf8(handler_cf);
            CFRelease(handler_cf);
            id
        }
    }
}

/// Return the bundle identifier of the system default application for `path`, if known.
pub fn default_handler_bundle_id_for_path(path: &Path) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        launch_services::default_handler_bundle_id_for_path(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        None
    }
}

/// Bundle identifier of the currently running MyZip app (falls back to `com.myzip.app`).
pub fn myzip_bundle_identifier() -> String {
    #[cfg(target_os = "macos")]
    {
        launch_services::current_bundle_identifier()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| MYZIP_BUNDLE_ID.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        MYZIP_BUNDLE_ID.to_string()
    }
}

/// Pure bundle-ID comparison helper.
pub fn bundle_ids_match(default_handler_id: Option<&str>, current_app_id: &str) -> bool {
    default_handler_id.is_some_and(|id| id.eq_ignore_ascii_case(current_app_id))
}

/// Returns `true` only when MyZip is the system default handler for `path`.
/// Any LaunchServices failure safely returns `false` (falling back to browse).
pub fn is_myzip_default_handler_for_path(path: &Path) -> bool {
    let default_id = default_handler_bundle_id_for_path(path);
    bundle_ids_match(default_id.as_deref(), &myzip_bundle_identifier())
}

/// Common archive UTIs associated with MyZip as the system default handler.
pub const COMMON_ARCHIVE_UTIS: &[&str] = &[
    "public.zip-archive",
    "com.pkware.zip-archive",
    "org.7-zip.7-zip-archive",
    "com.rarlab.rar-archive",
    "public.tar-archive",
    "org.gnu.gnu-zip-archive",
    "org.gnu.gnu-zip-tar-archive",
    "public.bzip2-archive",
    "public.tar-bzip2-archive",
    "org.bzip.bzip2-tar-archive",
    "org.tukaani.xz-archive",
    "org.tukaani.tar-xz-archive",
    "com.facebook.zstandard-archive",
    "com.facebook.zstandard-tar-archive",
];

/// Bundle identifier that should be registered as the default archive handler.
/// Prefers the embedded background document helper (`com.myzip.app.helper`) when
/// LaunchServices has it registered; otherwise falls back to the main MyZip app.
pub fn preferred_archive_handler_bundle_id() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        if launch_services::bundle_is_registered(MYZIP_HELPER_BUNDLE_ID) {
            return MYZIP_HELPER_BUNDLE_ID;
        }
    }
    MYZIP_BUNDLE_ID
}

/// Register `handler_bundle_id` as the default all-role handler for an explicit list of UTIs.
/// Used by `register_myzip_as_default_archive_handler` and for synthetic-UTI verification
/// without touching `COMMON_ARCHIVE_UTIS`.
pub fn register_default_handler_for_utis(
    utis: &[&str],
    handler_bundle_id: &str,
) -> Result<Vec<String>, String> {
    #[cfg(target_os = "macos")]
    {
        let mut registered = Vec::with_capacity(utis.len());
        for uti in utis {
            let status = launch_services::set_default_role_handler(uti, handler_bundle_id);
            if status != 0 {
                return Err(format!("设置默认打开程序失败：{uti} (OSStatus {status})"));
            }
            registered.push((*uti).to_string());
        }
        Ok(registered)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (utis, handler_bundle_id);
        Err("当前平台不支持 macOS LaunchServices 默认关联".to_string())
    }
}

/// Register MyZip (preferring its embedded background helper) as the default system open
/// handler for common archive UTIs.
pub fn register_myzip_as_default_archive_handler() -> Result<Vec<&'static str>, String> {
    let handler_bundle_id = preferred_archive_handler_bundle_id();
    register_default_handler_for_utis(COMMON_ARCHIVE_UTIS, handler_bundle_id)?;
    Ok(COMMON_ARCHIVE_UTIS.to_vec())
}

/// Query the bundle identifier currently registered as default handler for a UTI.
pub fn default_handler_bundle_id_for_content_type(content_type: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        launch_services::default_role_handler_for_content_type(content_type)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = content_type;
        None
    }
}

/// Returns `true` for Finder actions that require surfacing/activating the app window
/// (dialog, browser, or test-result UI). Silently handled actions (`compress_7z`, `compress_zip`,
/// `compress_tar_gz`, `smart_extract`, `extract_to_folder`) return `false`.
pub const fn finder_action_requires_ui(action: FinderMenuItemId) -> bool {
    matches!(
        action,
        FinderMenuItemId::CompressDialog
            | FinderMenuItemId::CompressEncrypted
            | FinderMenuItemId::ExtractDialog
            | FinderMenuItemId::BrowseArchive
            | FinderMenuItemId::TestArchive
    )
}

/// Returns `true` when externally opening `path` should run silently in the background
/// (default-handler archive + SmartExtract preference), without surfacing the window.
pub fn is_silent_external_file_open(path: &Path) -> bool {
    if !is_known_archive_path(path) {
        return false;
    }
    let prefs = UserPreferences::peek();
    prefs.double_click_archive_action == DoubleClickArchiveAction::SmartExtract
        && is_myzip_default_handler_for_path(path)
}

/// Returns `true` when a helper-dispatched double-click archive should stay silent
/// (Smart Extract preference configured for a known archive).
pub fn is_silent_double_click_archive(path: &Path) -> bool {
    is_known_archive_path(path)
        && UserPreferences::peek().double_click_archive_action
            == DoubleClickArchiveAction::SmartExtract
}

#[cfg(target_os = "macos")]
mod appkit_runtime {
    use std::ffi::{c_char, c_long, c_void};

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend(obj: *mut c_void, op: *mut c_void, ...) -> *mut c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithBytes(
            allocator: *const c_void,
            bytes: *const u8,
            num_bytes: c_long,
            encoding: u32,
            is_external_representation: u8,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    type ObjcMsgSendPtr = unsafe extern "C" fn(*mut c_void, *mut c_void, ...) -> *mut c_void;

    unsafe fn send_ptr0(obj: *mut c_void, sel: *mut c_void) -> *mut c_void {
        // SAFETY: caller supplies matching ObjC selector signature.
        unsafe {
            let raw: ObjcMsgSendPtr = objc_msgSend;
            let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(raw);
            f(obj, sel)
        }
    }

    unsafe fn send_ptr1(
        obj: *mut c_void,
        sel: *mut c_void,
        arg: *mut c_void,
    ) -> *mut c_void {
        // SAFETY: caller supplies matching ObjC selector signature.
        unsafe {
            let raw: ObjcMsgSendPtr = objc_msgSend;
            let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(raw);
            f(obj, sel, arg)
        }
    }

    unsafe fn send_void0(obj: *mut c_void, sel: *mut c_void) {
        // SAFETY: caller supplies matching ObjC selector signature.
        unsafe {
            let raw: ObjcMsgSendPtr = objc_msgSend;
            let f: unsafe extern "C" fn(*mut c_void, *mut c_void) = std::mem::transmute(raw);
            f(obj, sel);
        }
    }

    unsafe fn send_void1(obj: *mut c_void, sel: *mut c_void, arg: *mut c_void) {
        // SAFETY: caller supplies matching ObjC selector signature.
        unsafe {
            let raw: ObjcMsgSendPtr = objc_msgSend;
            let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) =
                std::mem::transmute(raw);
            f(obj, sel, arg);
        }
    }

    unsafe fn send_bool0(obj: *mut c_void, sel: *mut c_void) -> bool {
        // SAFETY: caller supplies matching ObjC selector signature.
        unsafe {
            let raw: ObjcMsgSendPtr = objc_msgSend;
            let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool =
                std::mem::transmute(raw);
            f(obj, sel)
        }
    }

    unsafe fn send_bool1_obj(obj: *mut c_void, sel: *mut c_void, arg: *mut c_void) -> bool {
        // SAFETY: caller supplies matching ObjC selector signature.
        unsafe {
            let raw: ObjcMsgSendPtr = objc_msgSend;
            let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> bool =
                std::mem::transmute(raw);
            f(obj, sel, arg)
        }
    }

    unsafe fn send_bool1_uint(obj: *mut c_void, sel: *mut c_void, arg: usize) -> bool {
        // SAFETY: caller supplies matching ObjC selector signature.
        unsafe {
            let raw: ObjcMsgSendPtr = objc_msgSend;
            let f: unsafe extern "C" fn(*mut c_void, *mut c_void, usize) -> bool =
                std::mem::transmute(raw);
            f(obj, sel, arg)
        }
    }

    unsafe fn send_bool2_obj_uint(
        obj: *mut c_void,
        sel: *mut c_void,
        arg1: *mut c_void,
        arg2: usize,
    ) -> bool {
        // SAFETY: caller supplies matching ObjC selector signature.
        unsafe {
            let raw: ObjcMsgSendPtr = objc_msgSend;
            let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, usize) -> bool =
                std::mem::transmute(raw);
            f(obj, sel, arg1, arg2)
        }
    }

    unsafe fn shared_application() -> Option<*mut c_void> {
        // SAFETY: ObjC runtime class/selector lookup and +[NSApplication sharedApplication].
        unsafe {
            let cls = objc_getClass(c"NSApplication".as_ptr());
            if cls.is_null() {
                return None;
            }
            let sel = sel_registerName(c"sharedApplication".as_ptr());
            let app = send_ptr0(cls, sel);
            if app.is_null() { None } else { Some(app) }
        }
    }

    pub(super) fn is_active() -> bool {
        // SAFETY: `-[NSApplication isActive]` returns BOOL.
        unsafe {
            let Some(app) = shared_application() else {
                return false;
            };
            let sel = sel_registerName(c"isActive".as_ptr());
            send_bool0(app, sel)
        }
    }

    /// Cooperative activation (macOS 14+): yield activation back to Finder and explicitly
    /// activate Finder's running application so focus returns even when LaunchServices
    /// activated MyZip for a file open.
    pub(super) fn return_focus_to_finder() {
        // SAFETY: All ObjC messages match documented AppKit signatures; CFString is released.
        unsafe {
            let Some(app) = shared_application() else {
                return;
            };

            let cf_bundle = CFStringCreateWithBytes(
                std::ptr::null(),
                b"com.apple.finder".as_ptr(),
                16,
                0x0800_0100,
                0,
            );
            if cf_bundle.is_null() {
                send_void0(app, sel_registerName(c"deactivate".as_ptr()));
                return;
            }
            let cls_running = objc_getClass(c"NSRunningApplication".as_ptr());
            let sel_running = sel_registerName(c"runningApplicationsWithBundleIdentifier:".as_ptr());
            let apps = if cls_running.is_null() {
                std::ptr::null_mut()
            } else {
                send_ptr1(cls_running, sel_running, cf_bundle.cast_mut())
            };
            CFRelease(cf_bundle);
            if apps.is_null() {
                send_void0(app, sel_registerName(c"deactivate".as_ptr()));
                return;
            }
            let finder = send_ptr0(apps, sel_registerName(c"firstObject".as_ptr()));
            if finder.is_null() {
                send_void0(app, sel_registerName(c"deactivate".as_ptr()));
                return;
            }

            let sel_responds = sel_registerName(c"respondsToSelector:".as_ptr());
            let sel_yield = sel_registerName(c"yieldActivationToApplication:".as_ptr());
            if send_bool1_obj(app, sel_responds, sel_yield) {
                send_void1(app, sel_yield, finder);
            }

            let sel_activate_coop = sel_registerName(c"activateFromApplication:options:".as_ptr());
            let my_app = if cls_running.is_null() {
                std::ptr::null_mut()
            } else {
                send_ptr0(
                    cls_running,
                    sel_registerName(c"currentApplication".as_ptr()),
                )
            };
            if !my_app.is_null() && send_bool1_obj(finder, sel_responds, sel_activate_coop) {
                // NSApplicationActivateAllWindows (1 << 0)
                send_bool2_obj_uint(finder, sel_activate_coop, my_app, 1usize << 0);
            } else {
                send_void0(app, sel_registerName(c"deactivate".as_ptr()));
                let sel_activate = sel_registerName(c"activateWithOptions:".as_ptr());
                // NSApplicationActivateAllWindows (1 << 0) | NSApplicationActivateIgnoringOtherApps (1 << 1)
                send_bool1_uint(finder, sel_activate, (1usize << 0) | (1usize << 1));
            }
        }
    }
}

/// If MyZip is currently active, return focus to Finder. Used only for running-window
/// external silent actions so a silent background job never keeps focus (or steals focus
/// from an unrelated frontmost app when macOS did not activate MyZip).
pub fn deactivate_myzip_app_if_active() {
    #[cfg(target_os = "macos")]
    {
        if appkit_runtime::is_active() {
            appkit_runtime::return_focus_to_finder();
        }
    }
}

/// Pure check for silent cold launch:
/// - Opening a known archive externally while the user configured double-click Smart Extract
///   AND MyZip is that file type's system default handler; or
/// - Finder quick compress actions (`compress_7z` / `compress_zip` / `compress_tar_gz`) with
///   at least one target path, which run fully in the background without flashing a window.
pub fn should_silent_launch_with_handler(
    event: Option<&InitialLaunchEvent>,
    prefs: &UserPreferences,
    is_default_handler: impl FnOnce(&Path) -> bool,
) -> bool {
    match event {
        Some(InitialLaunchEvent::OpenPath(path)) => {
            is_known_archive_path(path)
                && prefs.double_click_archive_action == DoubleClickArchiveAction::SmartExtract
                && is_default_handler(path)
        }
        Some(InitialLaunchEvent::FinderAction(req)) => {
            matches!(
                req.action,
                FinderMenuItemId::Compress7z
                    | FinderMenuItemId::CompressZip
                    | FinderMenuItemId::CompressTarGz
                    | FinderMenuItemId::SmartExtract
                    | FinderMenuItemId::ExtractToFolder
            ) && !req.paths.is_empty()
        }
        Some(InitialLaunchEvent::DoubleClickArchive(path)) => {
            is_known_archive_path(path)
                && prefs.double_click_archive_action == DoubleClickArchiveAction::SmartExtract
        }
        None => false,
    }
}

/// Returns `true` when the app is cold-launched to silently run a Smart Extract or quick
/// compress action without flashing the window.
pub fn is_silent_launch_event(event: Option<&InitialLaunchEvent>) -> bool {
    should_silent_launch(event, &UserPreferences::load())
}

/// Right-click context menu overlay state for the file table.
#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub position: Point<Pixels>,
    /// Archive-relative entry path under cursor, or `None` if clicked on empty space.
    pub target_path: Option<String>,
}

/// State of the right-hand Quick Preview drawer.
#[derive(Debug, Clone, Default)]
pub enum PreviewPaneState {
    #[default]
    Idle,
    Loading {
        entry_path: String,
    },
    Directory {
        node: TreeNode,
    },
    Encrypted {
        entry_path: String,
        node: TreeNode,
    },
    Loaded {
        node: TreeNode,
        preview: PreviewResult,
    },
    TooLargeOrBinary {
        node: TreeNode,
        reason: String,
    },
    Error {
        entry_path: String,
        message: String,
    },
}

/// State for an open archive in the main browser view.
#[derive(Clone)]
pub struct OpenArchiveState {
    pub path: PathBuf,
    pub info: ArchiveInfo,
    pub entries: Vec<ArchiveEntry>,
    pub tree: ArchiveTree,
    /// Session-only in-memory password (never written to disk or logs).
    pub cached_password: Option<String>,
    /// Current archive-relative directory (`""` = root).
    pub current_folder: String,
    pub nav_back: Vec<String>,
    pub nav_forward: Vec<String>,
    /// Expanded folder paths in the left sidebar directory tree.
    pub expanded_folders: HashSet<String>,
    /// Selected entry paths in the file table.
    pub selected_paths: HashSet<String>,
    /// Anchor path for Shift+Click range selection.
    pub selection_anchor: Option<String>,
    /// Focused row path for keyboard navigation.
    pub focused_path: Option<String>,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    pub view_mode: BrowseViewMode,
    pub search_query: String,
    pub sidebar_visible: bool,
    pub preview_visible: bool,
    pub preview_state: PreviewPaneState,
    pub context_menu: Option<ContextMenuState>,
}

impl OpenArchiveState {
    pub fn from_listing(
        path: PathBuf,
        listing: ArchiveListing,
        cached_password: Option<String>,
    ) -> Self {
        let tree = ArchiveTree::from_entries(&listing.entries);
        // Auto-expand top-level folders in the sidebar for immediate visibility.
        let mut expanded_folders = HashSet::new();
        for node in tree.top_level_nodes() {
            if node.is_dir {
                expanded_folders.insert(node.path.clone());
            }
        }
        Self {
            path,
            info: listing.info,
            entries: listing.entries,
            tree,
            cached_password,
            current_folder: String::new(),
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            expanded_folders,
            selected_paths: HashSet::new(),
            selection_anchor: None,
            focused_path: None,
            sort_column: SortColumn::Name,
            sort_direction: SortDirection::Ascending,
            view_mode: BrowseViewMode::Tree,
            search_query: String::new(),
            sidebar_visible: true,
            preview_visible: false,
            preview_state: PreviewPaneState::Idle,
            context_menu: None,
        }
    }

    pub fn archive_file_name(&self) -> String {
        self.path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive")
            .to_string()
    }

    pub fn can_modify_in_place(&self) -> bool {
        self.info.format.supports_in_place_modify()
    }

    pub fn can_go_back(&self) -> bool {
        !self.nav_back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.nav_forward.is_empty()
    }

    pub fn can_go_up(&self) -> bool {
        !self.current_folder.is_empty()
    }

    /// Returns the ordered rows currently displayed in the main file table.
    pub fn visible_rows(&self) -> Vec<&TreeNode> {
        let query = self.search_query.trim();
        if !query.is_empty() {
            self.tree
                .search(query, self.sort_column, self.sort_direction)
        } else {
            match self.view_mode {
                BrowseViewMode::Tree => self.tree.list_children_sorted(
                    &self.current_folder,
                    self.sort_column,
                    self.sort_direction,
                    true,
                ),
                BrowseViewMode::Flat => {
                    self.tree
                        .all_entries_flat(self.sort_column, self.sort_direction, true)
                }
            }
        }
    }

    pub fn selected_count(&self) -> usize {
        self.selected_paths.len()
    }

    pub fn selected_total_size(&self) -> u64 {
        self.selected_paths
            .iter()
            .filter_map(|p| self.tree.node(p))
            .map(|n| n.total_size)
            .sum()
    }

    pub fn selected_paths_sorted(&self) -> Vec<String> {
        let mut out: Vec<String> = self.selected_paths.iter().cloned().collect();
        out.sort();
        out
    }

    pub fn primary_selected_path(&self) -> Option<String> {
        if let Some(ref focused) = self.focused_path
            && self.selected_paths.contains(focused)
        {
            return Some(focused.clone());
        }
        self.selected_paths.iter().next().cloned()
    }
}

/// Split volume presets in the Compress dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SplitVolumePreset {
    #[default]
    None,
    Mb10,
    Mb100,
    Mb700,
    Gb4,
    Custom,
}

impl SplitVolumePreset {
    pub fn all() -> &'static [Self] {
        &[
            Self::None,
            Self::Mb10,
            Self::Mb100,
            Self::Mb700,
            Self::Gb4,
            Self::Custom,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "不分卷",
            Self::Mb10 => "10 MB",
            Self::Mb100 => "100 MB",
            Self::Mb700 => "700 MB (CD)",
            Self::Gb4 => "4 GB (FAT32)",
            Self::Custom => "自定义…",
        }
    }

    pub fn to_7z_value(self, custom: &str) -> Option<String> {
        match self {
            Self::None => None,
            Self::Mb10 => Some("10m".to_string()),
            Self::Mb100 => Some("100m".to_string()),
            Self::Mb700 => Some("700m".to_string()),
            Self::Gb4 => Some("4g".to_string()),
            Self::Custom => {
                let trimmed = custom.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
        }
    }
}

/// State for the Extract / Smart Extract modal dialog.
#[derive(Clone)]
pub struct ExtractDialogState {
    pub archive_path: PathBuf,
    pub archive_name: String,
    pub entries: Vec<ArchiveEntry>,
    pub destination: String,
    pub mode: ExtractMode,
    pub conflict_policy: ConflictPolicy,
    pub selected_only: bool,
    pub selected_paths: Vec<String>,
    pub total_entry_count: usize,
    pub password: String,
    pub show_password: bool,
    pub needs_password: bool,
    pub reveal_in_finder: bool,
    pub exclude_macos_junk: bool,
    pub error_message: Option<String>,
}

impl ExtractDialogState {
    /// Live Bandizip Smart Extract path preview for the dialog banner.
    pub fn preview_decision(&self) -> myzip_core::SmartExtractDecision {
        let dest = PathBuf::from(expand_tilde(&self.destination));
        analyze_smart_extract(&self.archive_path, &self.entries, &dest, self.mode)
    }
}

/// State for the Create New Archive modal dialog.
#[derive(Clone)]
pub struct CompressDialogState {
    pub sources: Vec<PathBuf>,
    pub output_dir: String,
    pub output_name: String,
    pub format: ArchiveFormat,
    pub level: CompressionLevel,
    pub password: String,
    pub password_confirm: String,
    pub show_password: bool,
    pub encrypt_headers: bool,
    pub split_preset: SplitVolumePreset,
    pub custom_split: String,
    pub exclude_macos_junk: bool,
    pub solid: bool,
    pub error_message: Option<String>,
}

impl CompressDialogState {
    pub fn new(initial_sources: Vec<PathBuf>, prefs: &UserPreferences) -> Self {
        let output_dir = initial_sources
            .first()
            .and_then(|p| p.parent())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(default_downloads_dir);

        let base_stem = if initial_sources.len() == 1 {
            initial_sources[0]
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Archive")
                .to_string()
        } else {
            "Archive".to_string()
        };

        let format = prefs.default_compress_format.clone();
        let output_name = format!("{}.{}", base_stem, format.extension());

        Self {
            sources: initial_sources,
            output_dir,
            output_name,
            format,
            level: prefs.default_compress_level,
            password: String::new(),
            password_confirm: String::new(),
            show_password: false,
            encrypt_headers: true,
            split_preset: SplitVolumePreset::None,
            custom_split: String::new(),
            exclude_macos_junk: prefs.exclude_macos_junk,
            solid: true,
            error_message: None,
        }
    }

    /// Update the output filename extension when the format changes.
    pub fn apply_format(&mut self, new_format: ArchiveFormat) {
        let current_path = PathBuf::from(&self.output_name);
        let stem = archive_stem(&current_path);
        let stem = if stem.is_empty() {
            "Archive".to_string()
        } else {
            stem
        };
        self.output_name = format!("{}.{}", stem, new_format.extension());
        self.format = new_format;
    }

    pub fn resolved_output_path(&self) -> PathBuf {
        let dir = PathBuf::from(expand_tilde(&self.output_dir));
        let name = self.output_name.trim();
        let file_name = if name.is_empty() {
            format!("Archive.{}", self.format.extension())
        } else {
            name.to_string()
        };
        dir.join(file_name)
    }

    pub fn passwords_mismatch(&self) -> bool {
        !self.password.is_empty() && self.password != self.password_confirm
    }
}

/// Operation waiting on a password from `PasswordDialogState`.
#[derive(Debug, Clone)]
pub enum PasswordPurpose {
    OpenArchive(PathBuf),
    ExtractArchive {
        archive_path: PathBuf,
        options: ExtractOptions,
        reveal_in_finder: bool,
        /// 若为 `true`，解锁后走静默后台解压通道，不弹出进度窗、不退出已有窗口。
        silent_background: bool,
    },
    TestArchive(PathBuf),
    PreviewEntry {
        archive_path: PathBuf,
        entry_path: String,
    },
    OpenEntryExternal {
        archive_path: PathBuf,
        entry_path: String,
    },
    /// 智能解压前需解锁（加密文件头）才能检测目标位置冲突。
    SmartExtractUnlock {
        archive_path: PathBuf,
        selected_paths: Option<Vec<String>>,
        reveal_in_finder: bool,
    },
    AddEntries {
        archive_path: PathBuf,
        sources: Vec<PathBuf>,
    },
    DeleteEntries {
        archive_path: PathBuf,
        entry_paths: Vec<String>,
    },
}

/// State for the Password Prompt modal dialog.
#[derive(Clone)]
pub struct PasswordDialogState {
    pub purpose: PasswordPurpose,
    pub archive_name: String,
    pub subtitle: String,
    pub password: String,
    pub show_password: bool,
    pub error_message: Option<String>,
}

/// State for the real-time Progress Sheet overlay.
#[derive(Debug, Clone)]
pub struct ProgressSheetState {
    pub title: String,
    pub is_smart_extract: bool,
    pub phase: Option<ProgressPhase>,
    pub percent: f32,
    pub indeterminate: bool,
    pub current_file: Option<String>,
    pub processed_items: Option<u64>,
    pub started_at: Instant,
    pub cancelling: bool,
    pub cancel_token: CancelToken,
}

/// Display mode of `info_dialog.rs`.
#[derive(Debug, Clone)]
pub enum InfoDialogMode {
    ArchiveProperties,
    TestResult {
        result: TestResult,
        elapsed: Duration,
    },
}

/// Active tab inside the Preferences dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Compression,
    FinderMenu,
    Appearance,
}

impl SettingsTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "通用与解压",
            Self::Compression => "压缩默认项",
            Self::FinderMenu => "右键菜单",
            Self::Appearance => "外观",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SettingsDialogState {
    pub active_tab: SettingsTab,
}

/// Confirmation modal before deleting entries from an archive.
#[derive(Debug, Clone)]
pub struct DeleteConfirmState {
    pub entry_paths: Vec<String>,
}

/// 智能解压前检测到目标位置已有同名文件时的「覆盖 / 跳过」确认弹窗状态。
#[derive(Clone)]
pub struct ConflictDialogState {
    pub archive_path: PathBuf,
    pub archive_name: String,
    /// 用户选择的解压目标目录（通常为压缩包所在目录）。
    pub dest_dir: PathBuf,
    /// 智能解压规划出的实际落盘目录（可能为 `dest_dir/<压缩包名>`）。
    pub target_output_dir: PathBuf,
    pub conflicts: Vec<myzip_core::ExtractConflict>,
    pub selected_paths: Option<Vec<String>>,
    /// 会话内存中的密码，绝不落盘、不进日志。
    pub password: Option<String>,
    pub reveal_in_finder: bool,
    pub exclude_macos_junk: bool,
    /// 访达多选智能解压时，后续待处理的压缩包队列。
    pub remaining_archives: Vec<PathBuf>,
}

impl fmt::Debug for ConflictDialogState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConflictDialogState")
            .field("archive_path", &self.archive_path)
            .field("dest_dir", &self.dest_dir)
            .field("conflicts_len", &self.conflicts.len())
            .field("password", &self.password.as_ref().map(|_| "***"))
            .finish_non_exhaustive()
    }
}

/// Currently active modal sheet / dialog (at most one at a time).
#[derive(Clone)]
pub enum ActiveModal {
    Conflict(ConflictDialogState),
    Extract(ExtractDialogState),
    Compress(CompressDialogState),
    Password(PasswordDialogState),
    Progress(ProgressSheetState),
    Info(InfoDialogMode),
    Settings(SettingsDialogState),
    DeleteConfirm(DeleteConfirmState),
    About,
}

/// Semantic severity for bottom-right Toast notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct ToastNotification {
    pub id: u64,
    pub kind: ToastKind,
    pub message: String,
    pub reveal_path: Option<PathBuf>,
}

/// Drag-and-drop overlay feedback state.
#[derive(Debug, Clone)]
pub struct DragHoverState {
    pub paths: Vec<PathBuf>,
    pub will_open_archive: bool,
}

// ============================================================================
// Formatting & Path Utilities (shared by all views)
// ============================================================================

/// Human-readable byte formatter (`0 B`, `428 KB`, `1.24 MB`, `2.50 GB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.2} MB", b / MB)
    } else if b < TB {
        format!("{:.2} GB", b / GB)
    } else {
        format!("{:.2} TB", b / TB)
    }
}

/// Format compression ratio (`packed / uncompressed`) as percentage string (`32%` or `—`).
pub fn format_ratio(ratio: Option<f64>) -> String {
    match ratio {
        Some(r) if r.is_finite() && r >= 0.0 => format!("{}%", (r * 100.0).round() as u64),
        _ => "—".to_string(),
    }
}

/// Format elapsed task duration as `MM:SS`.
pub fn format_duration(duration: Duration) -> String {
    let secs = duration.as_secs();
    let mins = secs / 60;
    let rem = secs % 60;
    format!("{mins:02}:{rem:02}")
}

/// Format Unix timestamp into Simplified Chinese relative time (`今天 14:20`, `昨天`, `2026-03-15`).
pub fn format_relative_time(unix_ts: i64) -> String {
    let Some(dt): Option<DateTime<Local>> = Local.timestamp_opt(unix_ts, 0).single() else {
        return String::new();
    };
    let now = Local::now();
    let today = now.date_naive();
    let date = dt.date_naive();
    if date == today {
        format!("今天 {}", dt.format("%H:%M"))
    } else if today.signed_duration_since(date).num_days() == 1 {
        format!("昨天 {}", dt.format("%H:%M"))
    } else {
        dt.format("%Y-%m-%d").to_string()
    }
}

/// Replace leading `$HOME` prefix with `~` for crisp macOS path display.
pub fn shorten_home_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Ok(home) = std::env::var("HOME")
        && let Some(rest) = raw.strip_prefix(&home)
    {
        if rest.is_empty() {
            return "~".to_string();
        }
        return format!("~{rest}");
    }
    raw.into_owned()
}

/// Expand leading `~/` to `$HOME/`.
pub fn expand_tilde(input: &str) -> String {
    let trimmed = input.trim();
    if let Ok(home) = std::env::var("HOME") {
        if trimmed == "~" {
            return home;
        }
        if let Some(rest) = trimmed.strip_prefix("~/") {
            return format!("{home}/{rest}");
        }
    }
    trimmed.to_string()
}

pub fn default_downloads_dir() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let downloads = PathBuf::from(&home).join("Downloads");
    if downloads.exists() {
        downloads.to_string_lossy().to_string()
    } else {
        home
    }
}

/// Returns `true` if the path's extension matches a known archive format supported by MyZip.
pub fn is_known_archive_path(path: &Path) -> bool {
    if path.is_dir() {
        return false;
    }
    !matches!(ArchiveFormat::from_path(path), ArchiveFormat::Unknown(_))
}

/// Map `myzip_core::ArchiveError` into concise Simplified Chinese copy per `docs/bandizip-mac-spec.md` §6.3.
pub fn friendly_error_message(err: &ArchiveError) -> String {
    match err {
        ArchiveError::EncryptedHeaderNeedsPassword => {
            "该压缩包已加密文件名，请输入密码以查看内容。".to_string()
        }
        ArchiveError::WrongPassword => "密码错误，请核对后重新输入。".to_string(),
        ArchiveError::Cancelled => "操作已取消，临时文件已清理。".to_string(),
        ArchiveError::UnsafePath { path, .. } => {
            format!("安全拦截：压缩包包含非法路径穿越条目（{path}），已拒绝解压以保护系统文件。")
        }
        ArchiveError::CorruptedArchive(detail) => {
            if detail.is_empty() {
                "压缩包数据损坏或格式不受支持，无法完成操作。".to_string()
            } else {
                format!("压缩包数据损坏或格式不受支持：{detail}")
            }
        }
        ArchiveError::UnsupportedFormat(detail) => {
            if detail.is_empty() {
                "暂不支持对该格式执行此操作（例如 RAR 仅支持浏览与解压）。".to_string()
            } else {
                format!("暂不支持该格式操作：{detail}")
            }
        }
        ArchiveError::EngineNotFound(_) => {
            "压缩组件不可用，请检查应用完整性。".to_string()
        }
        ArchiveError::EntryTooLarge { size, max_bytes, .. } => {
            format!(
                "文件体积为 {}，超过快速预览上限（{}），请单独解压后查看。",
                format_bytes(*size),
                format_bytes(*max_bytes)
            )
        }
        ArchiveError::InvalidInput(msg) => msg.clone(),
        ArchiveError::CommandFailed { message, .. } => {
            if message.is_empty() {
                "操作执行失败，请检查压缩包状态与磁盘权限。".to_string()
            } else {
                format!("操作未能完成：{message}")
            }
        }
        ArchiveError::Io(e) => {
            format!("文件读写失败，请确认目标磁盘空间充足且具有写入权限（{e}）。")
        }
    }
}

/// Compute human-readable file size sum for a list of source paths (best-effort, non-recursive for folders).
pub fn estimate_source_size(path: &Path) -> Option<u64> {
    let meta = fs::metadata(path).ok()?;
    if meta.is_file() {
        Some(meta.len())
    } else {
        None
    }
}

/// Format conflict policy label in Simplified Chinese.
pub fn conflict_policy_label(policy: ConflictPolicy) -> &'static str {
    match policy {
        ConflictPolicy::AutoRename => "自动重命名（保留两者）",
        ConflictPolicy::Overwrite => "全部覆盖",
        ConflictPolicy::Skip => "跳过已存在文件",
    }
}

/// Format extract mode label in Simplified Chinese.
pub fn extract_mode_label(mode: ExtractMode) -> &'static str {
    match mode {
        ExtractMode::SmartAuto => "智能解压（推荐）",
        ExtractMode::AlwaysCreateFolder => "总是新建文件夹",
        ExtractMode::Direct => "直接解压到当前目录",
    }
}

impl fmt::Debug for OpenArchiveState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenArchiveState")
            .field("path", &self.path)
            .field("current_folder", &self.current_folder)
            .field(
                "cached_password",
                &self.cached_password.as_ref().map(|_| "***"),
            )
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ExtractDialogState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtractDialogState")
            .field("archive_path", &self.archive_path)
            .field("destination", &self.destination)
            .field("mode", &self.mode)
            .field("password", &if self.password.is_empty() { "" } else { "***" })
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for CompressDialogState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompressDialogState")
            .field("sources_len", &self.sources.len())
            .field("output_dir", &self.output_dir)
            .field("output_name", &self.output_name)
            .field("format", &self.format)
            .field("password", &if self.password.is_empty() { "" } else { "***" })
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for PasswordDialogState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasswordDialogState")
            .field("archive_name", &self.archive_name)
            .field("password", &if self.password.is_empty() { "" } else { "***" })
            .finish_non_exhaustive()
    }
}

/// Build a unique temporary directory under `/tmp/myzip-open/<stem>-<unique>/`
/// for double-click external opening of an archived file.
pub fn build_temp_open_dir(archive_path: &Path) -> PathBuf {
    static NEXT_OPEN_SEQ: AtomicU64 = AtomicU64::new(1);

    let raw_stem = archive_stem(archive_path);
    let sanitized: String = raw_stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let stem = sanitized.trim_matches('.');
    let stem = if stem.is_empty() { "archive" } else { stem };

    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = NEXT_OPEN_SEQ.fetch_add(1, Ordering::Relaxed);

    PathBuf::from("/tmp")
        .join("myzip-open")
        .join(format!("{stem}-{pid}-{nanos}-{seq}"))
}

/// Validate that a single extracted file exists as a regular (non-symlink) file
/// strictly inside `dest_dir` (canonicalizing both sides to handle macOS `/tmp` -> `/private/tmp`).
pub fn validate_extracted_open_file(
    dest_dir: &Path,
    expected_file_name: &str,
) -> Result<PathBuf, String> {
    if expected_file_name.is_empty()
        || expected_file_name.contains('/')
        || expected_file_name.contains('\\')
    {
        return Err("非法的文件名，已拒绝外部打开。".to_string());
    }
    let name_path = Path::new(expected_file_name);
    let mut comps = name_path.components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => {}
        _ => return Err("非法的文件名，已拒绝外部打开。".to_string()),
    }

    let canon_dir = dest_dir
        .canonicalize()
        .map_err(|e| format!("无法定位临时解压目录：{e}"))?;

    let direct_candidate = dest_dir.join(expected_file_name);
    let candidate = if fs::symlink_metadata(&direct_candidate).is_ok() {
        direct_candidate
    } else {
        // Fallback for APFS Unicode normalization differences: find the single entry in dest_dir.
        let mut found = None;
        let entries = fs::read_dir(dest_dir)
            .map_err(|e| format!("无法读取临时解压目录：{e}"))?;
        for entry in entries.flatten() {
            let p = entry.path();
            if found.is_some() {
                return Err("临时目录包含多个解压结果，无法安全确定目标文件。".to_string());
            }
            found = Some(p);
        }
        found.ok_or_else(|| format!("未找到已解压的目标文件：{expected_file_name}"))?
    };

    let meta = fs::symlink_metadata(&candidate)
        .map_err(|e| format!("无法校验已解压文件：{e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("安全拦截：解压结果不是普通文件（检测到符号链接或目录），已拒绝外部打开。".to_string());
    }

    let canon_file = candidate
        .canonicalize()
        .map_err(|e| format!("无法解析已解压文件路径：{e}"))?;
    if !canon_file.starts_with(&canon_dir) || canon_file == canon_dir {
        return Err("安全拦截：解压文件路径越界，已拒绝外部打开。".to_string());
    }

    Ok(canon_file)
}

/// Parse a `myzip://finder?action=<id>&path=<encoded>...` custom URL into a `FinderActionRequest`.
pub fn parse_finder_url(raw: &str) -> Option<FinderActionRequest> {
    let rest = raw.strip_prefix("myzip://")?;
    let (authority_and_path, query) = rest.split_once('?')?;
    let host = authority_and_path.split('/').next().unwrap_or_default();
    if !host.eq_ignore_ascii_case("finder") {
        return None;
    }

    let mut action: Option<FinderMenuItemId> = None;
    let mut paths: Vec<PathBuf> = Vec::new();

    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => continue,
        };
        let decoded = percent_decode_query(v);
        match k {
            "action" => {
                action = FinderMenuItemId::from_id(&decoded);
            }
            "path" if !decoded.is_empty() => {
                paths.push(PathBuf::from(decoded));
            }
            _ => {}
        }
    }

    Some(FinderActionRequest {
        action: action?,
        paths,
    })
}

/// Parse a `myzip://double-click?path=<percent-encoded>` URL dispatched by the embedded
/// background `MyZipHelper.app` when an archive is double-clicked in Finder.
pub fn parse_double_click_url(raw: &str) -> Option<PathBuf> {
    let rest = raw.strip_prefix("myzip://")?;
    let (authority_and_path, query) = rest.split_once('?')?;
    let host = authority_and_path.split('/').next().unwrap_or_default();
    if !host.eq_ignore_ascii_case("double-click") {
        return None;
    }

    let mut path: Option<PathBuf> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => continue,
        };
        if k == "path" {
            let decoded = percent_decode_query(v);
            if !decoded.is_empty() {
                path = Some(PathBuf::from(decoded));
            }
        }
    }
    path
}

/// Percent-decode a URL path or query component (preserving `+` literally so filenames with `+` don't break).
pub fn percent_decode_query(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Choose a non-colliding output archive path in `dir` (`stem.ext`, then `stem (2).ext`, etc.).
pub fn unique_archive_output_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let base = if stem.trim().is_empty() {
        "Archive"
    } else {
        stem.trim()
    };
    let first = dir.join(format!("{base}.{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 2..10_000u32 {
        let candidate = dir.join(format!("{base} ({n}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{base}-new.{ext}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_silent_launch_matches_only_external_smart_extract_archives() {
        use myzip_core::ExtractMode;

        let mut prefs = UserPreferences {
            default_extract_mode: ExtractMode::SmartAuto,
            ..UserPreferences::default()
        };
        let archive_event = InitialLaunchEvent::OpenPath(PathBuf::from("/tmp/demo.7z"));
        let plain_file_event = InitialLaunchEvent::OpenPath(PathBuf::from("/tmp/notes.txt"));

        // Default OpenInMyZip -> never silent.
        assert!(!should_silent_launch_with_handler(
            Some(&archive_event),
            &prefs,
            |_| true,
        ));

        prefs.double_click_archive_action = DoubleClickArchiveAction::SmartExtract;
        // SmartExtract + MyZip is the default handler -> silent.
        assert!(should_silent_launch_with_handler(
            Some(&archive_event),
            &prefs,
            |_| true,
        ));
        // SmartExtract + MyZip is NOT the default handler (e.g. right-click Open With) -> browse.
        assert!(!should_silent_launch_with_handler(
            Some(&archive_event),
            &prefs,
            |_| false,
        ));
        assert!(!should_silent_launch_with_handler(
            Some(&plain_file_event),
            &prefs,
            |_| true,
        ));
        assert!(!should_silent_launch_with_handler(None, &prefs, |_| true));
    }

    #[test]
    fn should_silent_launch_for_silent_finder_actions() {
        let prefs = UserPreferences::default();
        let target = PathBuf::from("/Users/test/Downloads/demo.txt");

        for action in [
            FinderMenuItemId::Compress7z,
            FinderMenuItemId::CompressZip,
            FinderMenuItemId::CompressTarGz,
            FinderMenuItemId::SmartExtract,
            FinderMenuItemId::ExtractToFolder,
        ] {
            let req = InitialLaunchEvent::FinderAction(FinderActionRequest {
                action,
                paths: vec![target.clone()],
            });
            assert!(
                should_silent_launch_with_handler(Some(&req), &prefs, |_| false),
                "{action:?} with non-empty paths should be silent"
            );

            let empty_req = InitialLaunchEvent::FinderAction(FinderActionRequest {
                action,
                paths: Vec::new(),
            });
            assert!(
                !should_silent_launch_with_handler(Some(&empty_req), &prefs, |_| false),
                "{action:?} with empty paths must not be silent"
            );
        }

        for action in [
            FinderMenuItemId::CompressDialog,
            FinderMenuItemId::CompressEncrypted,
            FinderMenuItemId::ExtractDialog,
            FinderMenuItemId::BrowseArchive,
            FinderMenuItemId::TestArchive,
        ] {
            let req = InitialLaunchEvent::FinderAction(FinderActionRequest {
                action,
                paths: vec![target.clone()],
            });
            assert!(
                !should_silent_launch_with_handler(Some(&req), &prefs, |_| true),
                "{action:?} must not be silently launched"
            );
        }
    }

    #[test]
    fn finder_action_ui_classification_separates_silent_and_ui_actions() {
        for action in [
            FinderMenuItemId::Compress7z,
            FinderMenuItemId::CompressZip,
            FinderMenuItemId::CompressTarGz,
            FinderMenuItemId::SmartExtract,
            FinderMenuItemId::ExtractToFolder,
        ] {
            assert!(
                !finder_action_requires_ui(action),
                "{action:?} should stay headless/background when already running"
            );
        }
        for action in [
            FinderMenuItemId::CompressDialog,
            FinderMenuItemId::CompressEncrypted,
            FinderMenuItemId::ExtractDialog,
            FinderMenuItemId::BrowseArchive,
            FinderMenuItemId::TestArchive,
        ] {
            assert!(
                finder_action_requires_ui(action),
                "{action:?} should activate the app window"
            );
        }
    }

    #[test]
    fn bundle_id_comparison_and_launch_services_query_do_not_panic() {
        assert!(bundle_ids_match(Some("com.myzip.app"), "com.myzip.app"));
        assert!(bundle_ids_match(Some("COM.MYZIP.APP"), "com.myzip.app"));
        assert!(!bundle_ids_match(Some("com.keka.Keka"), "com.myzip.app"));
        assert!(!bundle_ids_match(None, "com.myzip.app"));

        // Smoke-check the LaunchServices helper never panics on valid/invalid paths.
        let _ = default_handler_bundle_id_for_path(Path::new("/tmp/__myzip_default_handler_probe__.zip"));
        let _ = is_myzip_default_handler_for_path(Path::new(""));
    }

    #[test]
    fn common_archive_utis_are_unique_and_role_handler_query_does_not_panic() {
        assert!(COMMON_ARCHIVE_UTIS.contains(&"public.zip-archive"));
        assert!(COMMON_ARCHIVE_UTIS.contains(&"org.7-zip.7-zip-archive"));
        assert!(COMMON_ARCHIVE_UTIS.contains(&"com.rarlab.rar-archive"));
        assert!(COMMON_ARCHIVE_UTIS.contains(&"com.facebook.zstandard-archive"));
        assert!(COMMON_ARCHIVE_UTIS.contains(&"com.facebook.zstandard-tar-archive"));

        let unique: HashSet<&str> = COMMON_ARCHIVE_UTIS.iter().copied().collect();
        assert_eq!(unique.len(), COMMON_ARCHIVE_UTIS.len());

        let _ = default_handler_bundle_id_for_content_type("public.zip-archive");
        let _ = default_handler_bundle_id_for_content_type("");
    }

    #[test]
    fn preferences_full_roundtrip_preserves_all_fields() {
        use myzip_core::ExtractMode;

        let dir = build_temp_open_dir(Path::new("state-prefs-roundtrip"));
        fs::create_dir_all(&dir).unwrap();
        let settings_file = dir.join("settings.json");

        let prefs = UserPreferences {
            default_extract_mode: ExtractMode::AlwaysCreateFolder,
            default_conflict_policy: ConflictPolicy::Overwrite,
            smart_extract_direct: false,
            reveal_after_extract: false,
            default_compress_format: ArchiveFormat::Zip,
            default_compress_level: CompressionLevel::Ultra,
            exclude_macos_junk: false,
            theme_mode: ThemeMode::Dark,
            recent_archives: vec![RecentArchive {
                path: PathBuf::from("/Users/test/Downloads/demo.7z"),
                format_label: "7Z".to_string(),
                size_bytes: 12345,
                opened_at_unix: 1_700_000_000,
            }],
            finder_menu: FinderMenuConfig {
                enabled: vec![
                    FinderMenuItemId::CompressZip,
                    FinderMenuItemId::SmartExtract,
                ],
            },
            double_click_archive_action: DoubleClickArchiveAction::SmartExtract,
        };

        prefs.save_to_path(&settings_file).unwrap();
        let loaded = UserPreferences::load_from_path(&settings_file);

        assert_eq!(loaded.default_extract_mode, prefs.default_extract_mode);
        assert_eq!(
            loaded.default_conflict_policy,
            prefs.default_conflict_policy
        );
        assert_eq!(loaded.smart_extract_direct, prefs.smart_extract_direct);
        assert_eq!(loaded.reveal_after_extract, prefs.reveal_after_extract);
        assert_eq!(
            loaded.default_compress_format,
            prefs.default_compress_format
        );
        assert_eq!(
            loaded.default_compress_level,
            prefs.default_compress_level
        );
        assert_eq!(loaded.exclude_macos_junk, prefs.exclude_macos_junk);
        assert_eq!(loaded.theme_mode, prefs.theme_mode);
        assert_eq!(loaded.recent_archives, prefs.recent_archives);
        assert_eq!(loaded.finder_menu, prefs.finder_menu);
        assert_eq!(
            loaded.double_click_archive_action,
            prefs.double_click_archive_action
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preferences_partial_corruption_salvages_valid_fields_and_writes_backup() {
        use myzip_core::ExtractMode;

        let dir = build_temp_open_dir(Path::new("state-prefs-corrupt"));
        fs::create_dir_all(&dir).unwrap();
        let settings_file = dir.join("settings.json");

        let original = UserPreferences {
            default_extract_mode: ExtractMode::Direct,
            default_conflict_policy: ConflictPolicy::Skip,
            smart_extract_direct: false,
            reveal_after_extract: false,
            default_compress_format: ArchiveFormat::TarGz,
            default_compress_level: CompressionLevel::Maximum,
            exclude_macos_junk: false,
            theme_mode: ThemeMode::Light,
            recent_archives: vec![RecentArchive {
                path: PathBuf::from("/Users/test/Archive.7z"),
                format_label: "7Z".to_string(),
                size_bytes: 42,
                opened_at_unix: 1_700_000_001,
            }],
            finder_menu: FinderMenuConfig {
                enabled: vec![FinderMenuItemId::SmartExtract],
            },
            double_click_archive_action: DoubleClickArchiveAction::SmartExtract,
        };

        let mut value = serde_json::to_value(&original).unwrap();
        value["default_extract_mode"] = serde_json::json!("InvalidVariant");
        let raw = serde_json::to_string_pretty(&value).unwrap();
        fs::write(&settings_file, &raw).unwrap();

        let loaded = UserPreferences::load_from_path(&settings_file);

        // Corrupted field falls back to default; every other field remains intact.
        assert_eq!(loaded.default_extract_mode, ExtractMode::SmartAuto);
        assert_eq!(loaded.default_conflict_policy, ConflictPolicy::Skip);
        assert!(!loaded.smart_extract_direct);
        assert!(!loaded.reveal_after_extract);
        assert_eq!(loaded.default_compress_format, ArchiveFormat::TarGz);
        assert_eq!(loaded.default_compress_level, CompressionLevel::Maximum);
        assert!(!loaded.exclude_macos_junk);
        assert_eq!(loaded.theme_mode, ThemeMode::Light);
        assert_eq!(loaded.recent_archives, original.recent_archives);
        assert_eq!(loaded.finder_menu, original.finder_menu);
        assert_eq!(
            loaded.double_click_archive_action,
            DoubleClickArchiveAction::SmartExtract
        );

        let backup_file = dir.join("settings.json.bak");
        let backup = fs::read_to_string(&backup_file).unwrap();
        assert_eq!(backup, raw);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preferences_atomic_save_leaves_no_tmp_files() {
        let dir = build_temp_open_dir(Path::new("state-prefs-atomic"));
        fs::create_dir_all(&dir).unwrap();
        let settings_file = dir.join("settings.json");

        let prefs = UserPreferences::default();
        prefs.save_to_path(&settings_file).unwrap();

        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        assert_eq!(names, vec!["settings.json".to_string()]);
        assert!(!names.iter().any(|name| name.contains(".tmp")));

        let raw = fs::read_to_string(&settings_file).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(parsed.is_object());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_finder_url_handles_multiple_utf8_paths() {
        let url = "myzip://finder?action=compress_7z&path=%2FUsers%2Ftest%2F%E6%96%87%E6%A1%A3%2Fa%2Bb.txt&path=%2FUsers%2Ftest%2Fmy%20folder";
        let req = parse_finder_url(url).expect("should parse valid finder url");
        assert_eq!(req.action, FinderMenuItemId::Compress7z);
        assert_eq!(
            req.paths,
            vec![
                PathBuf::from("/Users/test/文档/a+b.txt"),
                PathBuf::from("/Users/test/my folder"),
            ]
        );
        assert!(parse_finder_url("myzip://other?action=compress_7z").is_none());
        assert!(parse_finder_url("myzip://finder?action=unknown_action").is_none());
    }

    #[test]
    fn parse_double_click_url_decodes_utf8_and_special_characters() {
        let url = "myzip://double-click?path=%2FUsers%2Ftest%2F%E6%96%87%E6%A1%A3%2Fa%2Bb%26c%23d%25%20e.zip";
        assert_eq!(
            parse_double_click_url(url),
            Some(PathBuf::from("/Users/test/文档/a+b&c#d% e.zip"))
        );
        assert_eq!(
            parse_double_click_url("myzip://double-click?path=%2Ftmp%2Fplain.7z"),
            Some(PathBuf::from("/tmp/plain.7z"))
        );
        assert!(parse_double_click_url("myzip://double-click?path=").is_none());
        assert!(parse_double_click_url("myzip://double-click?other=1").is_none());
        assert!(parse_double_click_url("myzip://finder?action=compress_7z").is_none());
    }

    #[test]
    fn should_silent_launch_for_double_click_archive_follows_preference() {
        let mut prefs = UserPreferences::default();
        let archive = InitialLaunchEvent::DoubleClickArchive(PathBuf::from("/tmp/a.zip"));
        let plain = InitialLaunchEvent::DoubleClickArchive(PathBuf::from("/tmp/a.txt"));

        assert!(!should_silent_launch_with_handler(
            Some(&archive),
            &prefs,
            |_| false
        ));

        prefs.double_click_archive_action = DoubleClickArchiveAction::SmartExtract;
        assert!(should_silent_launch_with_handler(
            Some(&archive),
            &prefs,
            |_| false
        ));
        assert!(!should_silent_launch_with_handler(
            Some(&plain),
            &prefs,
            |_| false
        ));
    }

    #[test]
    fn pluginkit_status_parser_distinguishes_states() {
        let enabled = "+    com.myzip.app.FinderSync(1)\tUUID\t/path/MyZipFinderSync.appex\n";
        assert_eq!(
            FinderExtensionStatus::parse_pluginkit_output(enabled).state,
            FinderExtensionState::Enabled
        );
        let disabled = "-    com.myzip.app.FinderSync(1)\tUUID\t/path/MyZipFinderSync.appex\n";
        assert_eq!(
            FinderExtensionStatus::parse_pluginkit_output(disabled).state,
            FinderExtensionState::Disabled
        );
        assert_eq!(
            FinderExtensionStatus::parse_pluginkit_output("").state,
            FinderExtensionState::NotRegistered
        );
    }

    #[test]
    fn unique_archive_output_path_avoids_overwriting() {
        let dir = build_temp_open_dir(Path::new("unique_out_test"));
        fs::create_dir_all(&dir).unwrap();
        let p1 = unique_archive_output_path(&dir, "demo", "7z");
        assert_eq!(p1, dir.join("demo.7z"));
        fs::write(&p1, b"x").unwrap();
        let p2 = unique_archive_output_path(&dir, "demo", "7z");
        assert_eq!(p2, dir.join("demo (2).7z"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn temp_open_dir_is_under_tmp_sanitized_and_unique() {
        let p1 = build_temp_open_dir(Path::new("/Users/test/../../weird name/demo.tar.gz"));
        let p2 = build_temp_open_dir(Path::new("/Users/test/../../weird name/demo.tar.gz"));

        assert!(p1.starts_with(Path::new("/tmp/myzip-open")));
        assert!(p2.starts_with(Path::new("/tmp/myzip-open")));
        assert_ne!(p1, p2);
        let dir_name = p1.file_name().unwrap().to_str().unwrap();
        assert!(dir_name.starts_with("demo-"));
        assert!(!dir_name.contains(".."));
    }

    #[test]
    fn validate_extracted_open_file_accepts_regular_file() {
        let dir = build_temp_open_dir(Path::new("unit_test_ok.zip"));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("hello.txt");
        fs::write(&target, b"hello myzip").unwrap();

        let validated = validate_extracted_open_file(&dir, "hello.txt").unwrap();
        let canon_dir = dir.canonicalize().unwrap();
        assert!(validated.starts_with(&canon_dir));
        assert_eq!(validated.file_name().unwrap(), "hello.txt");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn validate_extracted_open_file_rejects_symlink_and_bad_names() {
        let dir = build_temp_open_dir(Path::new("unit_test_bad.zip"));
        fs::create_dir_all(&dir).unwrap();

        // Reject traversal names
        assert!(validate_extracted_open_file(&dir, "../etc/passwd").is_err());
        assert!(validate_extracted_open_file(&dir, "sub/file.txt").is_err());
        assert!(validate_extracted_open_file(&dir, "").is_err());

        // Reject symlink inside dest_dir
        #[cfg(unix)]
        {
            let link_path = dir.join("escape.txt");
            std::os::unix::fs::symlink("/etc/hosts", &link_path).unwrap();
            let err = validate_extracted_open_file(&dir, "escape.txt").unwrap_err();
            assert!(err.contains("符号链接"));
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
