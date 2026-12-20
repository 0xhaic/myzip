use std::path::Path;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use myzip_core::ConflictPolicy;

use crate::app::MyZipApp;
use crate::icons::{FileIconKind, IconName, file_icon, icon};
use crate::state::{ConflictDialogState, format_bytes, shorten_home_path};
use crate::theme::{MONO_FONT, Theme};

const MAX_DISPLAYED_CONFLICTS: usize = 100;

/// Bandizip-inspired macOS conflict prompt shown before Smart Extract overwrites existing files.
pub fn render(
    _app: &MyZipApp,
    dialog: &ConflictDialogState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let total_conflicts = dialog.conflicts.len();
    let visible_conflicts = &dialog.conflicts[..total_conflicts.min(MAX_DISPLAYED_CONFLICTS)];
    let overflow_count = total_conflicts.saturating_sub(MAX_DISPLAYED_CONFLICTS);
    let target_dir_display = shorten_home_path(&dialog.target_output_dir);

    let content = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        // Header
        .child(
            div()
                .flex_shrink_0()
                .px(px(20.0))
                .py(px(14.0))
                .rounded_t(px(11.0))
                .border_b_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .min_w_0()
                        .child(
                            div()
                                .size(px(34.0))
                                .rounded(px(9.0))
                                .bg(theme.brand_amber_subtle)
                                .border_1()
                                .border_color(theme.brand_amber)
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .child(icon(IconName::Warning, 18.0, theme.brand_amber)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child("目标位置已存在同名文件"),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.0))
                                        .text_color(theme.text_secondary)
                                        .child(SharedString::from(dialog.archive_name.clone())),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("conflict-modal-close")
                        .size(px(26.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.dismiss_modal(cx);
                        }))
                        .child(icon(IconName::Close, 14.0, theme.text_muted)),
                ),
        )
        // Body: summary + scrollable conflict list
        .child(
            div()
                .flex_1()
                .min_h_0()
                .px(px(20.0))
                .py(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                // Summary banner
                .child(
                    div()
                        .flex_shrink_0()
                        .px(px(12.0))
                        .py(px(10.0))
                        .rounded(px(8.0))
                        .bg(theme.brand_amber_subtle)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(format!(
                                    "目标位置中已有 {total_conflicts} 个同名文件，请选择处理方式："
                                )),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.5))
                                .font_family(MONO_FONT)
                                .text_color(theme.text_secondary)
                                .child(SharedString::from(format!("目标目录：{target_dir_display}"))),
                        ),
                )
                // Column header
                .child(
                    div()
                        .flex_shrink_0()
                        .px(px(10.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child("冲突文件")
                        .child("压缩包 / 现有文件"),
                )
                // Scrollable conflict entries
                .child(
                    div()
                        .id("conflict-list-scroll")
                        .flex_1()
                        .min_h_0()
                        .max_h(px(260.0))
                        .overflow_y_scroll()
                        .rounded(px(8.0))
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .p(px(4.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .children(visible_conflicts.iter().enumerate().map(|(idx, conflict)| {
                            let ext = Path::new(&conflict.entry_path)
                                .extension()
                                .and_then(|s| s.to_str());
                            let kind = FileIconKind::from_entry(false, false, ext);
                            let archive_size = format_bytes(conflict.archive_size);
                            let existing_size = conflict
                                .existing_size
                                .map(format_bytes)
                                .unwrap_or_else(|| "已存在".to_string());

                            div()
                                .id(SharedString::from(format!("conflict-row-{idx}")))
                                .min_h(px(28.0))
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(5.0))
                                .bg(if idx % 2 == 1 {
                                    theme.bg_table_row_alt
                                } else {
                                    theme.transparent()
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(7.0))
                                        .child(file_icon(kind, 14.0, theme))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(px(11.5))
                                                .font_family(MONO_FONT)
                                                .text_color(theme.text_primary)
                                                .child(SharedString::from(
                                                    conflict.entry_path.clone(),
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .text_size(px(11.0))
                                        .font_family(MONO_FONT)
                                        .child(
                                            div()
                                                .text_color(theme.text_primary)
                                                .child(SharedString::from(archive_size)),
                                        )
                                        .child(
                                            div()
                                                .text_color(theme.text_muted)
                                                .child("/"),
                                        )
                                        .child(
                                            div()
                                                .text_color(theme.text_secondary)
                                                .child(SharedString::from(existing_size)),
                                        ),
                                )
                        }))
                        .children((overflow_count > 0).then(|| {
                            div()
                                .px(px(8.0))
                                .py(px(6.0))
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child(format!("… 以及其余 {overflow_count} 个冲突文件"))
                        })),
                ),
        )
        // Footer
        .child(
            div()
                .flex_shrink_0()
                .px(px(20.0))
                .py(px(12.0))
                .rounded_b(px(11.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .bg(theme.bg_toolbar)
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(
                    div()
                        .id("conflict-cancel-btn")
                        .px(px(14.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_strong)
                        .text_size(px(13.0))
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.dismiss_modal(cx);
                        }))
                        .child("取消"),
                )
                .child(
                    div()
                        .id("conflict-skip-btn")
                        .px(px(14.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_strong)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.resolve_conflict_dialog(ConflictPolicy::Skip, cx);
                        }))
                        .child("跳过已存在"),
                )
                .child(
                    div()
                        .id("conflict-overwrite-btn")
                        .px(px(16.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.brand_amber)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_on_accent)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.brand_amber_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.resolve_conflict_dialog(ConflictPolicy::Overwrite, cx);
                        }))
                        .child("覆盖"),
                ),
        );

    super::render_modal_backdrop(500.0, true, theme, content, cx)
}
