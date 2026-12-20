use gpui::{Hsla, WindowAppearance, hsla, rgba};
use serde::{Deserialize, Serialize};

use crate::icons::FileIconKind;

/// User-selectable appearance mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "跟随系统",
            Self::Light => "浅色模式",
            Self::Dark => "深色模式",
        }
    }

    pub fn is_dark(self, appearance: WindowAppearance) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::System => matches!(
                appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        }
    }
}

/// Font family tokens matching macOS HIG + Simplified Chinese ergonomics.
pub const UI_FONT: &str = ".AppleSystemUIFont";
pub const MONO_FONT: &str = "SF Mono";

/// Global layout dimension constants from `docs/bandizip-mac-spec.md`.
pub mod layout {
    pub const WINDOW_DEFAULT_WIDTH: f32 = 1120.0;
    pub const WINDOW_DEFAULT_HEIGHT: f32 = 720.0;
    pub const WINDOW_MIN_WIDTH: f32 = 860.0;
    pub const WINDOW_MIN_HEIGHT: f32 = 560.0;

    pub const TRAFFIC_LIGHT_SAFE_WIDTH: f32 = 78.0;
    pub const TITLEBAR_HEIGHT: f32 = 34.0;
    pub const TOOLBAR_HEIGHT: f32 = 54.0;
    pub const BREADCRUMB_HEIGHT: f32 = 36.0;
    pub const SIDEBAR_DEFAULT_WIDTH: f32 = 228.0;
    pub const TABLE_HEADER_HEIGHT: f32 = 28.0;
    pub const TABLE_ROW_HEIGHT: f32 = 28.0;
    pub const PREVIEW_DEFAULT_WIDTH: f32 = 320.0;
    pub const STATUSBAR_HEIGHT: f32 = 26.0;
}

/// Complete Light/Dark design tokens matching `docs/bandizip-mac-spec.md` §2.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub is_dark: bool,

    // Surfaces
    pub bg_window: Hsla,
    pub bg_toolbar: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_content: Hsla,
    pub bg_table_header: Hsla,
    pub bg_table_row_alt: Hsla,
    pub bg_preview: Hsla,
    pub bg_statusbar: Hsla,
    pub bg_modal: Hsla,
    pub bg_modal_scrim: Hsla,
    pub bg_input: Hsla,
    pub bg_card: Hsla,
    pub bg_hover: Hsla,
    pub bg_active: Hsla,

    // Text
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub text_disabled: Hsla,
    pub text_on_accent: Hsla,

    // Borders
    pub border_subtle: Hsla,
    pub border_strong: Hsla,
    pub border_focus: Hsla,
    pub border_dropzone: Hsla,

    // Accents & Selection
    pub accent_primary: Hsla,
    pub accent_primary_hover: Hsla,
    pub accent_primary_subtle: Hsla,
    pub selection_row: Hsla,
    pub selection_row_unfocused: Hsla,

    // Bandizip Amber Brand
    pub brand_amber: Hsla,
    pub brand_amber_hover: Hsla,
    pub brand_amber_subtle: Hsla,

    // Semantic
    pub semantic_success: Hsla,
    pub semantic_success_subtle: Hsla,
    pub semantic_warning: Hsla,
    pub semantic_warning_subtle: Hsla,
    pub semantic_danger: Hsla,
    pub semantic_danger_subtle: Hsla,

    // File type icon tints
    pub icon_folder: Hsla,
    pub icon_archive: Hsla,
    pub icon_code: Hsla,
    pub icon_image: Hsla,
    pub icon_audio: Hsla,
    pub icon_video: Hsla,
    pub icon_doc: Hsla,
    pub icon_pdf: Hsla,
    pub icon_binary: Hsla,
    pub icon_lock: Hsla,
}

#[inline]
fn hex(rgb: u32) -> Hsla {
    rgba((rgb << 8) | 0xFF).into()
}

#[inline]
fn hex_alpha(rgb: u32, alpha: f32) -> Hsla {
    let mut c: Hsla = rgba((rgb << 8) | 0xFF).into();
    c.a = alpha;
    c
}

impl Theme {
    pub fn for_mode(mode: ThemeMode, appearance: WindowAppearance) -> Self {
        if mode.is_dark(appearance) {
            Self::dark()
        } else {
            Self::light()
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,

            bg_window: hex(0xF5F5F7),
            bg_toolbar: hex(0xF6F6F8),
            bg_sidebar: hex(0xECECEF),
            bg_content: hex(0xFFFFFF),
            bg_table_header: hex(0xFAFAFB),
            bg_table_row_alt: hex(0xF9FAFB),
            bg_preview: hex(0xF8F9FA),
            bg_statusbar: hex(0xF3F3F5),
            bg_modal: hex(0xFFFFFF),
            bg_modal_scrim: hex_alpha(0x0F172A, 0.28),
            bg_input: hex(0xFFFFFF),
            bg_card: hex(0xF8F9FB),
            bg_hover: hex_alpha(0x0F172A, 0.05),
            bg_active: hex_alpha(0x0F172A, 0.09),

            text_primary: hex(0x111827),
            text_secondary: hex(0x4B5563),
            text_muted: hex(0x6B7280),
            text_disabled: hex(0x9CA3AF),
            text_on_accent: hex(0xFFFFFF),

            border_subtle: hex(0xE5E7EB),
            border_strong: hex(0xD1D5DB),
            border_focus: hex(0x2563EB),
            border_dropzone: hex(0xF59E0B),

            accent_primary: hex(0x2563EB),
            accent_primary_hover: hex(0x1D4ED8),
            accent_primary_subtle: hex_alpha(0x2563EB, 0.10),
            selection_row: hex(0x2563EB),
            selection_row_unfocused: hex(0xE5E7EB),

            brand_amber: hex(0xF59E0B),
            brand_amber_hover: hex(0xD97706),
            brand_amber_subtle: hex_alpha(0xF59E0B, 0.12),

            semantic_success: hex(0x16A34A),
            semantic_success_subtle: hex_alpha(0x16A34A, 0.12),
            semantic_warning: hex(0xD97706),
            semantic_warning_subtle: hex_alpha(0xD97706, 0.12),
            semantic_danger: hex(0xDC2626),
            semantic_danger_subtle: hex_alpha(0xDC2626, 0.10),

            icon_folder: hex(0x3B82F6),
            icon_archive: hex(0xD97706),
            icon_code: hex(0x7C3AED),
            icon_image: hex(0x059669),
            icon_audio: hex(0xDB2777),
            icon_video: hex(0xEA580C),
            icon_doc: hex(0x2563EB),
            icon_pdf: hex(0xDC2626),
            icon_binary: hex(0x6B7280),
            icon_lock: hex(0xD97706),
        }
    }

    pub fn dark() -> Self {
        Self {
            is_dark: true,

            bg_window: hex(0x1C1C1E),
            bg_toolbar: hex(0x232326),
            bg_sidebar: hex(0x1E1E21),
            bg_content: hex(0x161618),
            bg_table_header: hex(0x1D1D20),
            bg_table_row_alt: hex(0x1A1A1D),
            bg_preview: hex(0x1B1B1E),
            bg_statusbar: hex(0x202023),
            bg_modal: hex(0x242428),
            bg_modal_scrim: hex_alpha(0x000000, 0.56),
            bg_input: hex(0x141416),
            bg_card: hex(0x222226),
            bg_hover: hex_alpha(0xFFFFFF, 0.06),
            bg_active: hex_alpha(0xFFFFFF, 0.11),

            text_primary: hex(0xF3F4F6),
            text_secondary: hex(0xA1A1AA),
            text_muted: hex(0x71717A),
            text_disabled: hex(0x52525B),
            text_on_accent: hex(0xFFFFFF),

            border_subtle: hex(0x2C2C30),
            border_strong: hex(0x3D3D43),
            border_focus: hex(0x3B82F6),
            border_dropzone: hex(0xFBBF24),

            accent_primary: hex(0x3B82F6),
            accent_primary_hover: hex(0x60A5FA),
            accent_primary_subtle: hex_alpha(0x3B82F6, 0.18),
            selection_row: hex(0x2563EB),
            selection_row_unfocused: hex(0x323238),

            brand_amber: hex(0xFBBF24),
            brand_amber_hover: hex(0xF59E0B),
            brand_amber_subtle: hex_alpha(0xFBBF24, 0.16),

            semantic_success: hex(0x22C55E),
            semantic_success_subtle: hex_alpha(0x22C55E, 0.16),
            semantic_warning: hex(0xF59E0B),
            semantic_warning_subtle: hex_alpha(0xF59E0B, 0.16),
            semantic_danger: hex(0xEF4444),
            semantic_danger_subtle: hex_alpha(0xEF4444, 0.16),

            icon_folder: hex(0x60A5FA),
            icon_archive: hex(0xFBBF24),
            icon_code: hex(0xA78BFA),
            icon_image: hex(0x34D399),
            icon_audio: hex(0xF472B6),
            icon_video: hex(0xFB923C),
            icon_doc: hex(0x60A5FA),
            icon_pdf: hex(0xF87171),
            icon_binary: hex(0x9CA3AF),
            icon_lock: hex(0xFBBF24),
        }
    }

    /// Returns `(foreground, background)` colors for an archive format pill badge.
    pub fn format_badge_colors(&self, format_display: &str) -> (Hsla, Hsla) {
        let upper = format_display.to_ascii_uppercase();
        if self.is_dark {
            match upper.as_str() {
                "7Z" => (hex(0xFCD34D), hex_alpha(0xF59E0B, 0.22)),
                "ZIP" => (hex(0x93C5FD), hex_alpha(0x3B82F6, 0.22)),
                "TAR" | "TAR.GZ" | "TGZ" | "GZIP" => (hex(0x5EEAD4), hex_alpha(0x14B8A6, 0.22)),
                "TAR.XZ" | "TXZ" | "TAR.BZ2" | "TBZ2" | "TAR.ZST" | "XZ" | "BZIP2" | "ZSTD" => {
                    (hex(0xC4B5FD), hex_alpha(0x8B5CF6, 0.22))
                }
                "RAR" => (hex(0xFDA4AF), hex_alpha(0xF43F5E, 0.22)),
                _ => (hex(0xD4D4D8), hex_alpha(0xA1A1AA, 0.20)),
            }
        } else {
            match upper.as_str() {
                "7Z" => (hex(0xB45309), hex_alpha(0xF59E0B, 0.16)),
                "ZIP" => (hex(0x1D4ED8), hex_alpha(0x2563EB, 0.13)),
                "TAR" | "TAR.GZ" | "TGZ" | "GZIP" => (hex(0x0F766E), hex_alpha(0x0D9488, 0.13)),
                "TAR.XZ" | "TXZ" | "TAR.BZ2" | "TBZ2" | "TAR.ZST" | "XZ" | "BZIP2" | "ZSTD" => {
                    (hex(0x6D28D9), hex_alpha(0x7C3AED, 0.13))
                }
                "RAR" => (hex(0xBE123C), hex_alpha(0xE11D48, 0.13)),
                _ => (hex(0x4B5563), hex_alpha(0x6B7280, 0.14)),
            }
        }
    }

    /// Tint color for a file type icon in tables, trees, and previews.
    pub fn file_icon_color(&self, kind: FileIconKind) -> Hsla {
        match kind {
            FileIconKind::Folder | FileIconKind::FolderOpen => self.icon_folder,
            FileIconKind::Archive => self.icon_archive,
            FileIconKind::Code => self.icon_code,
            FileIconKind::Image => self.icon_image,
            FileIconKind::Audio => self.icon_audio,
            FileIconKind::Video => self.icon_video,
            FileIconKind::Doc | FileIconKind::Text => self.icon_doc,
            FileIconKind::Pdf => self.icon_pdf,
            FileIconKind::Binary | FileIconKind::Symlink | FileIconKind::Generic => {
                self.icon_binary
            }
        }
    }

    /// Neutral transparent color helper.
    pub fn transparent(&self) -> Hsla {
        hsla(0.0, 0.0, 0.0, 0.0)
    }
}
