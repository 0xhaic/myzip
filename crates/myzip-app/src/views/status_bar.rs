use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::app::MyZipApp;
use crate::icons::{IconName, icon};
use crate::state::{OpenArchiveState, format_bytes, format_ratio};
use crate::theme::{MONO_FONT, Theme, ThemeMode, layout};

/// 26px native macOS Bottom Status Bar (`docs/bandizip-mac-spec.md` §4.2.F).
pub fn render(
    app: &MyZipApp,
    archive: &OpenArchiveState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let visible = archive.visible_rows();
    let visible_total = visible.len();
    let visible_folders = visible.iter().filter(|n| n.is_dir).count();
    let visible_files = visible_total.saturating_sub(visible_folders);
    let selected_count = archive.selected_count();
    let selected_size = archive.selected_total_size();

    let left_summary = if selected_count > 0 {
        format!(
            "已选 {selected_count} 项（{}） · 共 {visible_total} 项",
            format_bytes(selected_size)
        )
    } else {
        format!("共 {visible_total} 项（{visible_folders} 个文件夹，{visible_files} 个文件）")
    };

    let info = &archive.info;
    let unpacked = if info.uncompressed_size > 0 {
        info.uncompressed_size
    } else {
        archive.tree.total_size()
    };
    let packed = if info.packed_size > 0 {
        info.packed_size
    } else if info.physical_size > 0 {
        info.physical_size
    } else {
        archive.tree.total_packed_size()
    };
    let ratio_opt = if unpacked > 0 {
        Some(packed as f64 / unpacked as f64)
    } else {
        None
    };

    let format_method = match info
        .method
        .as_deref()
        .and_then(|m| m.split_whitespace().next())
        .map(|s| s.split(':').next().unwrap_or(s))
    {
        Some(m) if !m.is_empty() => format!("{} · {}", info.format.display_name(), m),
        _ => info.format.display_name().to_string(),
    };

    let next_theme = match app.preferences.theme_mode {
        ThemeMode::System => ThemeMode::Light,
        ThemeMode::Light => ThemeMode::Dark,
        ThemeMode::Dark => ThemeMode::System,
    };
    let theme_short = match app.preferences.theme_mode {
        ThemeMode::System => "自动",
        ThemeMode::Light => "浅色",
        ThemeMode::Dark => "深色",
    };

    div()
        .id("status-bar")
        .h(px(layout::STATUSBAR_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .px(px(12.0))
        .bg(theme.bg_statusbar)
        .border_t_1()
        .border_color(theme.border_subtle)
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(11.0))
        .text_color(theme.text_secondary)
        // Left: selection / visible item counts
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(left_summary),
        )
        // Right: sizes + ratio + format + encryption + theme toggle
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .flex_shrink_0()
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_color(theme.text_secondary)
                        .child(format!(
                            "{} → {}（{}）",
                            format_bytes(unpacked),
                            format_bytes(packed),
                            format_ratio(ratio_opt)
                        )),
                )
                .child(dot(theme))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_color(theme.text_secondary)
                        .child(format_method),
                )
                .children((info.is_encrypted || info.headers_encrypted).then(|| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(dot(theme))
                        .child(icon(IconName::Lock, 11.0, theme.icon_lock))
                        .child(
                            div()
                                .text_color(theme.semantic_warning)
                                .child(if info.headers_encrypted {
                                    "文件头加密"
                                } else {
                                    "已加密"
                                }),
                        )
                }))
                .child(dot(theme))
                .child(
                    div()
                        .id("status-theme-toggle")
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.update_preferences(|p| p.theme_mode = next_theme, cx);
                        }))
                        .child(format!("主题:{theme_short}")),
                ),
        )
        .into_any_element()
}

fn dot(theme: &Theme) -> AnyElement {
    div()
        .text_color(theme.text_disabled)
        .child("·")
        .into_any_element()
}
