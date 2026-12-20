use std::borrow::Cow;

use gpui::{AssetSource, Hsla, Result, SharedString, Styled, Svg, px, svg};

use crate::theme::Theme;

/// Asset path for the embedded 1024px PNG application icon (used on Welcome screen).
pub const APP_ICON_PNG_PATH: &str = "app-icon-1024.png";

/// Embedded asset source so MyZip works identically via `cargo run` and inside `MyZip.app`.
pub struct MyZipAssets;

macro_rules! embedded_assets {
    ($($path:literal => $file:literal),* $(,)?) => {
        impl AssetSource for MyZipAssets {
            fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
                let bytes: Option<&'static [u8]> = match path {
                    $($path => Some(include_bytes!($file)),)*
                    _ => None,
                };
                Ok(bytes.map(Cow::Borrowed))
            }

            fn list(&self, path: &str) -> Result<Vec<SharedString>> {
                let all: &[&'static str] = &[$($path),*];
                Ok(all
                    .iter()
                    .filter(|p| p.starts_with(path))
                    .map(|p| SharedString::from(*p))
                    .collect())
            }
        }
    };
}

embedded_assets! {
    "app-icon-1024.png"       => "../../../assets/app-icon-1024.png",
    "app-icon.svg"            => "../../../assets/app-icon.svg",
    // Toolbar 20x20 icons
    "icons/open.svg"          => "../../../assets/icons/open.svg",
    "icons/new-archive.svg"   => "../../../assets/icons/new-archive.svg",
    "icons/extract.svg"       => "../../../assets/icons/extract.svg",
    "icons/smart-extract.svg" => "../../../assets/icons/smart-extract.svg",
    "icons/test.svg"          => "../../../assets/icons/test.svg",
    "icons/add.svg"           => "../../../assets/icons/add.svg",
    "icons/delete.svg"        => "../../../assets/icons/delete.svg",
    "icons/info.svg"          => "../../../assets/icons/info.svg",
    "icons/settings.svg"      => "../../../assets/icons/settings.svg",
    "icons/preview.svg"       => "../../../assets/icons/preview.svg",
    "icons/sidebar.svg"       => "../../../assets/icons/sidebar.svg",
    // Navigation & status 16x16 icons
    "icons/chevron-left.svg"  => "../../../assets/icons/chevron-left.svg",
    "icons/chevron-right.svg" => "../../../assets/icons/chevron-right.svg",
    "icons/chevron-down.svg"  => "../../../assets/icons/chevron-down.svg",
    "icons/arrow-up.svg"      => "../../../assets/icons/arrow-up.svg",
    "icons/search.svg"        => "../../../assets/icons/search.svg",
    "icons/close.svg"         => "../../../assets/icons/close.svg",
    "icons/view-tree.svg"     => "../../../assets/icons/view-tree.svg",
    "icons/view-flat.svg"     => "../../../assets/icons/view-flat.svg",
    "icons/lock.svg"          => "../../../assets/icons/lock.svg",
    "icons/eye.svg"           => "../../../assets/icons/eye.svg",
    "icons/eye-off.svg"       => "../../../assets/icons/eye-off.svg",
    "icons/check-circle.svg"  => "../../../assets/icons/check-circle.svg",
    "icons/alert-circle.svg"  => "../../../assets/icons/alert-circle.svg",
    "icons/warning.svg"       => "../../../assets/icons/warning.svg",
    "icons/sort-asc.svg"      => "../../../assets/icons/sort-asc.svg",
    "icons/sort-desc.svg"     => "../../../assets/icons/sort-desc.svg",
    "icons/folder-open.svg"   => "../../../assets/icons/folder-open.svg",
    "icons/external-link.svg" => "../../../assets/icons/external-link.svg",
    // File type 16x16 icons
    "icons/file-folder.svg"   => "../../../assets/icons/file-folder.svg",
    "icons/file-archive.svg"  => "../../../assets/icons/file-archive.svg",
    "icons/file-code.svg"     => "../../../assets/icons/file-code.svg",
    "icons/file-image.svg"    => "../../../assets/icons/file-image.svg",
    "icons/file-audio.svg"    => "../../../assets/icons/file-audio.svg",
    "icons/file-video.svg"    => "../../../assets/icons/file-video.svg",
    "icons/file-doc.svg"      => "../../../assets/icons/file-doc.svg",
    "icons/file-pdf.svg"      => "../../../assets/icons/file-pdf.svg",
    "icons/file-text.svg"     => "../../../assets/icons/file-text.svg",
    "icons/file-binary.svg"   => "../../../assets/icons/file-binary.svg",
    "icons/file-symlink.svg"  => "../../../assets/icons/file-symlink.svg",
    "icons/file-generic.svg"  => "../../../assets/icons/file-generic.svg",
}

/// Strongly typed icon names corresponding to `assets/icons/*.svg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconName {
    // Toolbar
    Open,
    NewArchive,
    Extract,
    SmartExtract,
    Test,
    Add,
    Delete,
    Info,
    Settings,
    Preview,
    Sidebar,
    // Navigation & UI
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ArrowUp,
    Search,
    Close,
    ViewTree,
    ViewFlat,
    Lock,
    Eye,
    EyeOff,
    CheckCircle,
    AlertCircle,
    Warning,
    SortAsc,
    SortDesc,
    FolderOpen,
    ExternalLink,
    // File types
    FileFolder,
    FileArchive,
    FileCode,
    FileImage,
    FileAudio,
    FileVideo,
    FileDoc,
    FilePdf,
    FileText,
    FileBinary,
    FileSymlink,
    FileGeneric,
}

impl IconName {
    pub const fn path(self) -> &'static str {
        match self {
            Self::Open => "icons/open.svg",
            Self::NewArchive => "icons/new-archive.svg",
            Self::Extract => "icons/extract.svg",
            Self::SmartExtract => "icons/smart-extract.svg",
            Self::Test => "icons/test.svg",
            Self::Add => "icons/add.svg",
            Self::Delete => "icons/delete.svg",
            Self::Info => "icons/info.svg",
            Self::Settings => "icons/settings.svg",
            Self::Preview => "icons/preview.svg",
            Self::Sidebar => "icons/sidebar.svg",
            Self::ChevronLeft => "icons/chevron-left.svg",
            Self::ChevronRight => "icons/chevron-right.svg",
            Self::ChevronDown => "icons/chevron-down.svg",
            Self::ArrowUp => "icons/arrow-up.svg",
            Self::Search => "icons/search.svg",
            Self::Close => "icons/close.svg",
            Self::ViewTree => "icons/view-tree.svg",
            Self::ViewFlat => "icons/view-flat.svg",
            Self::Lock => "icons/lock.svg",
            Self::Eye => "icons/eye.svg",
            Self::EyeOff => "icons/eye-off.svg",
            Self::CheckCircle => "icons/check-circle.svg",
            Self::AlertCircle => "icons/alert-circle.svg",
            Self::Warning => "icons/warning.svg",
            Self::SortAsc => "icons/sort-asc.svg",
            Self::SortDesc => "icons/sort-desc.svg",
            Self::FolderOpen => "icons/folder-open.svg",
            Self::ExternalLink => "icons/external-link.svg",
            Self::FileFolder => "icons/file-folder.svg",
            Self::FileArchive => "icons/file-archive.svg",
            Self::FileCode => "icons/file-code.svg",
            Self::FileImage => "icons/file-image.svg",
            Self::FileAudio => "icons/file-audio.svg",
            Self::FileVideo => "icons/file-video.svg",
            Self::FileDoc => "icons/file-doc.svg",
            Self::FilePdf => "icons/file-pdf.svg",
            Self::FileText => "icons/file-text.svg",
            Self::FileBinary => "icons/file-binary.svg",
            Self::FileSymlink => "icons/file-symlink.svg",
            Self::FileGeneric => "icons/file-generic.svg",
        }
    }
}

/// Logical file type classification for icon & tint rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileIconKind {
    Folder,
    FolderOpen,
    Archive,
    Code,
    Image,
    Audio,
    Video,
    Doc,
    Pdf,
    Text,
    Binary,
    Symlink,
    Generic,
}

impl FileIconKind {
    pub fn from_entry(is_dir: bool, is_symlink: bool, extension: Option<&str>) -> Self {
        if is_dir {
            return Self::Folder;
        }
        if is_symlink {
            return Self::Symlink;
        }
        let ext = extension
            .unwrap_or_default()
            .trim_start_matches('.')
            .to_ascii_lowercase();
        match ext.as_str() {
            "7z" | "zip" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "tbz2" | "xz" | "txz"
            | "zst" | "iso" | "dmg" | "cab" | "wim" | "jar" | "war" | "apk" | "ipa" => {
                Self::Archive
            }
            "rs" | "c" | "h" | "cc" | "cpp" | "hpp" | "m" | "mm" | "swift" | "go" | "py"
            | "js" | "jsx" | "ts" | "tsx" | "java" | "kt" | "rb" | "php" | "sh" | "zsh"
            | "bash" | "fish" | "sql" | "html" | "htm" | "css" | "scss" | "less" | "vue"
            | "svelte" | "json" | "toml" | "yaml" | "yml" | "xml" | "plist" | "gradle"
            | "cmake" | "makefile" | "dockerfile" | "zig" | "lua" | "metal" => Self::Code,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "icns"
            | "tiff" | "tif" | "heic" | "heif" | "avif" | "psd" => Self::Image,
            "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "opus" | "aiff" | "wma" => {
                Self::Audio
            }
            "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "flv" | "wmv" | "mts" => Self::Video,
            "pdf" => Self::Pdf,
            "doc" | "docx" | "pages" | "rtf" | "odt" | "xls" | "xlsx" | "csv" | "ppt"
            | "pptx" | "key" | "numbers" => Self::Doc,
            "txt" | "md" | "markdown" | "rst" | "log" | "ini" | "cfg" | "conf" | "env"
            | "gitignore" | "license" => Self::Text,
            "exe" | "dll" | "dylib" | "so" | "a" | "o" | "bin" | "app" | "pkg" | "wasm"
            | "class" | "pyc" => Self::Binary,
            _ => Self::Generic,
        }
    }

    pub const fn icon_name(self) -> IconName {
        match self {
            Self::Folder => IconName::FileFolder,
            Self::FolderOpen => IconName::FolderOpen,
            Self::Archive => IconName::FileArchive,
            Self::Code => IconName::FileCode,
            Self::Image => IconName::FileImage,
            Self::Audio => IconName::FileAudio,
            Self::Video => IconName::FileVideo,
            Self::Doc => IconName::FileDoc,
            Self::Pdf => IconName::FilePdf,
            Self::Text => IconName::FileText,
            Self::Binary => IconName::FileBinary,
            Self::Symlink => IconName::FileSymlink,
            Self::Generic => IconName::FileGeneric,
        }
    }

    /// Concise Simplified Chinese type label for file table / preview metadata.
    pub const fn zh_label(self) -> &'static str {
        match self {
            Self::Folder | Self::FolderOpen => "文件夹",
            Self::Archive => "压缩包",
            Self::Code => "代码",
            Self::Image => "图像",
            Self::Audio => "音频",
            Self::Video => "视频",
            Self::Doc => "文档",
            Self::Pdf => "PDF 文档",
            Self::Text => "文本",
            Self::Binary => "二进制",
            Self::Symlink => "符号链接",
            Self::Generic => "文件",
        }
    }
}

/// Render a monochrome SVG icon from `MyZipAssets` with explicit size and tint color.
pub fn icon(name: IconName, size: f32, color: Hsla) -> Svg {
    svg()
        .path(name.path())
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

/// Render a file type icon automatically tinted according to the active theme.
pub fn file_icon(kind: FileIconKind, size: f32, theme: &Theme) -> Svg {
    icon(kind.icon_name(), size, theme.file_icon_color(kind))
}

/// Convenience helper to check whether an extension is an image previewable by GPUI `img()`.
pub fn is_previewable_image(extension: Option<&str>) -> bool {
    let ext = extension
        .unwrap_or_default()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp")
}
