use std::time::Duration;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, relative,
};
use myzip_core::TestResult;

use crate::app::MyZipApp;
use crate::icons::{IconName, icon};
use crate::state::{InfoDialogMode, format_bytes, format_ratio, shorten_home_path};
use crate::theme::{MONO_FONT, Theme};

/// Dual-mode modal for Archive Properties (`⌘I`) and Integrity Test Results (`⌘T`)
/// (`docs/bandizip-mac-spec.md` §4.3.5).
pub fn render(
    app: &MyZipApp,
    mode: &InfoDialogMode,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let content = match mode {
        InfoDialogMode::ArchiveProperties => render_properties(app, theme, cx),
        InfoDialogMode::TestResult { result, elapsed } => {
            render_test_result(result, *elapsed, theme, cx)
        }
    };

    super::render_modal_backdrop(480.0, true, theme, content, cx)
}

fn render_properties(
    app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let Some(ref archive) = app.archive else {
        return div()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child("当前没有打开的压缩包。")
            .child(
                div()
                    .id("info-empty-close")
                    .self_end()
                    .px(px(14.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(theme.accent_primary)
                    .text_color(theme.text_on_accent)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.dismiss_modal(cx);
                    }))
                    .child("关闭"),
            )
            .into_any_element();
    };

    let info = &archive.info;
    let archive_path = archive.path.clone();
    let archive_name = archive.archive_file_name();
    let format_display = info.format.display_name().to_string();
    let packed = if info.packed_size > 0 {
        info.packed_size
    } else {
        info.physical_size
    };
    let ratio = if info.uncompressed_size > 0 {
        Some(info.compression_ratio())
    } else {
        None
    };
    let ratio_fill = ratio.map(|r| (r as f32).clamp(0.0, 1.0)).unwrap_or(0.0);
    let saved_bytes = info.uncompressed_size.saturating_sub(packed);
    let saved_pct = info.space_savings_percent().clamp(0.0, 100.0);

    let encryption_label = if info.headers_encrypted {
        "文件头加密 (AES-256 / -mhe=on)"
    } else if info.is_encrypted {
        "条目已加密"
    } else {
        "未加密"
    };

    let format_detail = if !info.raw_type.is_empty()
        && !info.raw_type.eq_ignore_ascii_case(&format_display)
    {
        format!("{format_display} ({})", info.raw_type)
    } else {
        format_display.clone()
    };

    let path_for_reveal = archive_path.clone();
    let path_for_copy = archive_path.to_string_lossy().to_string();

    div()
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
                                .size(px(36.0))
                                .rounded(px(9.0))
                                .bg(theme.brand_amber_subtle)
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .child(icon(IconName::FileArchive, 20.0, theme.icon_archive)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(15.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text_primary)
                                                .child(SharedString::from(archive_name)),
                                        )
                                        .child(super::render_format_badge(&format_display, theme))
                                        .children(info.is_encrypted.then(|| {
                                            icon(IconName::Lock, 13.0, theme.icon_lock)
                                        })),
                                )
                                .child(
                                    div()
                                        .id("info-copy-path")
                                        .truncate()
                                        .text_size(px(11.5))
                                        .font_family(MONO_FONT)
                                        .text_color(theme.text_muted)
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(theme.accent_primary))
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.copy_to_clipboard(
                                                path_for_copy.clone(),
                                                "已复制压缩包路径",
                                                cx,
                                            );
                                        }))
                                        .child(SharedString::from(shorten_home_path(
                                            &archive_path,
                                        ))),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("info-modal-close")
                        .size(px(26.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.dismiss_modal(cx);
                        }))
                        .child(icon(IconName::Close, 14.0, theme.text_muted)),
                ),
        )
        // Body
        .child(
            div()
                .id("info-properties-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(20.0))
                .py(px(16.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                // Compression ratio visual card
                .child(
                    div()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_secondary)
                                        .child("总体压缩率"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_family(MONO_FONT)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child(if info.uncompressed_size > 0 {
                                            format!(
                                                "{}（节省 {:.1}% · {}）",
                                                format_ratio(ratio),
                                                saved_pct,
                                                format_bytes(saved_bytes)
                                            )
                                        } else {
                                            "—".to_string()
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(7.0))
                                .rounded(px(999.0))
                                .bg(theme.border_subtle)
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(ratio_fill))
                                        .rounded(px(999.0))
                                        .bg(theme.brand_amber),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(11.0))
                                .font_family(MONO_FONT)
                                .text_color(theme.text_muted)
                                .child(format!("压缩后 {}", format_bytes(packed)))
                                .child(format!("原始 {}", format_bytes(info.uncompressed_size))),
                        ),
                )
                // Metadata key-value grid
                .child(
                    div()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(kv_row("位置", shorten_home_path(&archive_path), theme))
                        .child(kv_row("格式", format_detail, theme))
                        .child(kv_row(
                            "压缩后大小",
                            format!("{}（{} 字节）", format_bytes(packed), format_u64_commas(packed)),
                            theme,
                        ))
                        .child(kv_row(
                            "原始大小",
                            format!(
                                "{}（{} 字节）",
                                format_bytes(info.uncompressed_size),
                                format_u64_commas(info.uncompressed_size)
                            ),
                            theme,
                        ))
                        .child(kv_row(
                            "文件 / 文件夹数",
                            format!("{} 个文件 · {} 个文件夹", info.file_count, info.folder_count),
                            theme,
                        ))
                        .child(kv_row(
                            "压缩方式",
                            info.method.clone().unwrap_or_else(|| "—".to_string()),
                            theme,
                        ))
                        .children(info.headers_size.map(|h| {
                            kv_row("文件头大小", format_bytes(h), theme)
                        })),
                )
                // Solid / Blocks / Encryption status pills
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(status_chip(
                            "固实压缩",
                            if info.solid { "已启用" } else { "否" },
                            info.solid,
                            theme,
                        ))
                        .child(status_chip(
                            "数据块",
                            &info
                                .blocks
                                .map(|b| format!("{b} 块"))
                                .unwrap_or_else(|| "单块 / 默认".to_string()),
                            info.blocks.is_some_and(|b| b > 1),
                            theme,
                        ))
                        .child(status_chip(
                            "加密状态",
                            encryption_label,
                            info.is_encrypted || info.headers_encrypted,
                            theme,
                        )),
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
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("info-reveal-finder-btn")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_card)
                                .border_1()
                                .border_color(theme.border_strong)
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .text_size(px(12.5))
                                .text_color(theme.text_primary)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    this.reveal_in_finder(&path_for_reveal, cx);
                                }))
                                .child(icon(IconName::ExternalLink, 13.0, theme.text_secondary))
                                .child("在访达中显示"),
                        )
                        .child(
                            div()
                                .id("info-run-test-btn")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_card)
                                .border_1()
                                .border_color(theme.border_strong)
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .text_size(px(12.5))
                                .text_color(theme.text_primary)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.run_test_archive(cx);
                                }))
                                .child(icon(IconName::Test, 13.0, theme.text_secondary))
                                .child("完整性测试"),
                        ),
                )
                .child(
                    div()
                        .id("info-close-btn")
                        .px(px(16.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.accent_primary)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_on_accent)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.accent_primary_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.dismiss_modal(cx);
                        }))
                        .child("关闭"),
                ),
        )
        .into_any_element()
}

fn render_test_result(
    result: &TestResult,
    elapsed: Duration,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let passed = result.ok;
    let banner_bg = if passed {
        theme.semantic_success_subtle
    } else {
        theme.semantic_danger_subtle
    };
    let banner_fg = if passed {
        theme.semantic_success
    } else {
        theme.semantic_danger
    };
    let banner_icon = if passed {
        IconName::CheckCircle
    } else {
        IconName::AlertCircle
    };
    let title = if passed {
        "完整性测试通过"
    } else {
        "检测到压缩包损坏或校验失败"
    };
    let archive_name = result
        .archive_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("archive")
        .to_string();
    let elapsed_str = format!("{:.2} 秒", elapsed.as_secs_f64());

    let report_text = format!(
        "MyZip 完整性测试报告\n压缩包: {}\n状态: {}\n已校验文件: {}\n已校验文件夹: {}\n耗时: {}\n摘要: {}\n{}",
        result.archive_path.display(),
        if passed { "通过 (PASS)" } else { "失败 (FAIL)" },
        result.tested_files,
        result.tested_folders,
        elapsed_str,
        result.summary,
        if result.errors.is_empty() {
            String::new()
        } else {
            format!("错误详情:\n{}", result.errors.join("\n"))
        }
    );

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        // Status banner header
        .child(
            div()
                .flex_shrink_0()
                .px(px(20.0))
                .py(px(16.0))
                .rounded_t(px(11.0))
                .bg(banner_bg)
                .border_b_1()
                .border_color(banner_fg)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .min_w_0()
                        .child(
                            div()
                                .size(px(38.0))
                                .rounded(px(19.0))
                                .bg(theme.bg_modal)
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .child(icon(banner_icon, 22.0, banner_fg)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(15.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(banner_fg)
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(banner_fg)
                                                .text_color(theme.text_on_accent)
                                                .text_size(px(10.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(if passed { "PASS" } else { "FAIL" }),
                                        ),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.0))
                                        .text_color(theme.text_secondary)
                                        .child(SharedString::from(archive_name)),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("test-result-close-x")
                        .size(px(26.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.dismiss_modal(cx);
                        }))
                        .child(icon(IconName::Close, 14.0, theme.text_muted)),
                ),
        )
        // Metrics & error details body
        .child(
            div()
                .id("test-result-body-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(20.0))
                .py(px(16.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(metric_tile("已校验文件", format!("{}", result.tested_files), theme))
                        .child(metric_tile("文件夹", format!("{}", result.tested_folders), theme))
                        .child(metric_tile("耗时", elapsed_str, theme)),
                )
                .children((!result.summary.is_empty()).then(|| {
                    div()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child(SharedString::from(result.summary.clone()))
                }))
                .children((!result.errors.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.semantic_danger)
                                .child(format!("错误详情（{} 条）", result.errors.len())),
                        )
                        .child(
                            div()
                                .id("test-result-errors-scroll")
                                .max_h(px(180.0))
                                .overflow_y_scroll()
                                .p(px(10.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_input)
                                .border_1()
                                .border_color(theme.semantic_danger)
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .children(result.errors.iter().map(|err| {
                                    div()
                                        .text_size(px(11.5))
                                        .font_family(MONO_FONT)
                                        .text_color(theme.semantic_danger)
                                        .child(SharedString::from(err.clone()))
                                })),
                        )
                })),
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
                .justify_between()
                .child(
                    div()
                        .id("test-result-copy-btn")
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_strong)
                        .text_size(px(12.5))
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.copy_to_clipboard(
                                report_text.clone(),
                                "已复制完整性测试报告",
                                cx,
                            );
                        }))
                        .child("复制报告"),
                )
                .child(
                    div()
                        .id("test-result-close-btn")
                        .px(px(16.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.accent_primary)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_on_accent)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.accent_primary_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.dismiss_modal(cx);
                        }))
                        .child("关闭"),
                ),
        )
        .into_any_element()
}

fn kv_row(label: &'static str, value: String, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .w(px(104.0))
                .flex_shrink_0()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.0))
                .font_family(MONO_FONT)
                .text_color(theme.text_primary)
                .child(SharedString::from(value)),
        )
        .into_any_element()
}

fn status_chip(label: &'static str, value: &str, highlighted: bool, theme: &Theme) -> AnyElement {
    div()
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(if highlighted {
            theme.brand_amber_subtle
        } else {
            theme.bg_card
        })
        .border_1()
        .border_color(if highlighted {
            theme.brand_amber
        } else {
            theme.border_subtle
        })
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_muted)
                .child(label),
        )
        .child(
            div()
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if highlighted {
                    theme.brand_amber
                } else {
                    theme.text_primary
                })
                .child(SharedString::from(value.to_string())),
        )
        .into_any_element()
}

fn metric_tile(label: &'static str, value: String, theme: &Theme) -> AnyElement {
    div()
        .flex_1()
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_muted)
                .child(label),
        )
        .child(
            div()
                .text_size(px(15.0))
                .font_family(MONO_FONT)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child(SharedString::from(value)),
        )
        .into_any_element()
}

fn format_u64_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}
