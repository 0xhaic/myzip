use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, relative,
};
use myzip_core::ProgressPhase;

use crate::app::MyZipApp;
use crate::icons::{IconName, icon};
use crate::state::{ProgressSheetState, format_duration};
use crate::theme::{MONO_FONT, Theme};

/// Real-Time Bandizip Task Progress Overlay (`docs/bandizip-mac-spec.md` §4.3.4).
pub fn render(
    _app: &MyZipApp,
    progress: &ProgressSheetState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let elapsed = progress.started_at.elapsed();
    let elapsed_str = format_duration(elapsed);
    let (op_icon, op_accent, op_bg, phase_label) = resolve_operation_visuals(progress, theme);

    let pct_clamped = progress.percent.clamp(0.0, 100.0);
    let pct_text = if progress.indeterminate {
        "处理中".to_string()
    } else {
        format!("{}%", pct_clamped.round() as u32)
    };

    let current_file_display = progress
        .current_file
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|p| truncate_middle(p, 52))
        .unwrap_or_else(|| {
            if progress.cancelling {
                "正在取消当前任务并清理临时文件…".to_string()
            } else {
                "准备执行任务…".to_string()
            }
        });

    let progress_bar = if progress.indeterminate {
        // Smooth sliding pill driven by the 50ms progress poller ticks.
        let cycle_ms = (elapsed.as_millis() % 1400) as f32 / 1400.0;
        let left_frac = cycle_ms * 0.68;
        div()
            .w_full()
            .h(px(8.0))
            .rounded(px(999.0))
            .bg(theme.border_subtle)
            .overflow_hidden()
            .relative()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(left_frac))
                    .w(relative(0.32))
                    .rounded(px(999.0))
                    .bg(op_accent),
            )
    } else {
        div()
            .w_full()
            .h(px(8.0))
            .rounded(px(999.0))
            .bg(theme.border_subtle)
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(relative((pct_clamped / 100.0).clamp(0.0, 1.0)))
                    .rounded(px(999.0))
                    .bg(op_accent),
            )
    };

    let content = div()
        .flex()
        .flex_col()
        // Header
        .child(
            div()
                .px(px(20.0))
                .pt(px(18.0))
                .pb(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .size(px(36.0))
                                .rounded(px(9.0))
                                .bg(op_bg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .child(icon(op_icon, 19.0, op_accent)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(14.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child(SharedString::from(progress.title.clone())),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(op_bg)
                                                .text_color(op_accent)
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(phase_label),
                                        ),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(if progress.indeterminate {
                            px(12.5)
                        } else {
                            px(18.0)
                        })
                        .font_family(MONO_FONT)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if progress.cancelling {
                            theme.semantic_warning
                        } else {
                            theme.text_primary
                        })
                        .child(SharedString::from(pct_text)),
                ),
        )
        // Progress bar + current file path
        .child(
            div()
                .px(px(20.0))
                .pb(px(16.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(progress_bar)
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_muted)
                                .flex_shrink_0()
                                .child("当前文件"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.5))
                                .font_family(MONO_FONT)
                                .text_color(theme.text_secondary)
                                .child(SharedString::from(current_file_display)),
                        ),
                ),
        )
        // Stats & cancel footer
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
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .text_size(px(11.5))
                        .font_family(MONO_FONT)
                        .text_color(theme.text_secondary)
                        .child(format!("已用时间 {elapsed_str}"))
                        .children(progress.processed_items.map(|count| {
                            div()
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .bg(theme.bg_card)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .child(format!("已处理 {count} 项"))
                        })),
                )
                .child({
                    let mut cancel_btn = div()
                        .id("progress-cancel-btn")
                        .px(px(13.0))
                        .py(px(5.5))
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(if progress.cancelling {
                            theme.border_subtle
                        } else {
                            theme.border_strong
                        })
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if progress.cancelling {
                            theme.text_disabled
                        } else {
                            theme.semantic_danger
                        })
                        .child(if progress.cancelling {
                            "正在取消…"
                        } else {
                            "取消任务"
                        });

                    if !progress.cancelling {
                        cancel_btn = cancel_btn
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.semantic_danger_subtle))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.cancel_active_task(cx);
                            }));
                    }
                    cancel_btn
                }),
        );

    super::render_modal_backdrop(460.0, false, theme, content, cx)
}

fn resolve_operation_visuals(
    progress: &ProgressSheetState,
    theme: &Theme,
) -> (IconName, gpui::Hsla, gpui::Hsla, &'static str) {
    if progress.cancelling {
        return (
            IconName::Warning,
            theme.semantic_warning,
            theme.semantic_warning_subtle,
            "正在取消并清理临时文件",
        );
    }

    if let Some(phase) = progress.phase {
        return match phase {
            ProgressPhase::Scanning => (
                IconName::Search,
                theme.accent_primary,
                theme.accent_primary_subtle,
                "正在扫描文件",
            ),
            ProgressPhase::Listing => (
                IconName::Open,
                theme.accent_primary,
                theme.accent_primary_subtle,
                "正在读取目录",
            ),
            ProgressPhase::Extracting => {
                if progress.is_smart_extract {
                    (
                        IconName::SmartExtract,
                        theme.brand_amber,
                        theme.brand_amber_subtle,
                        "智能解压中",
                    )
                } else {
                    (
                        IconName::Extract,
                        theme.accent_primary,
                        theme.accent_primary_subtle,
                        "正在解压",
                    )
                }
            }
            ProgressPhase::Compressing => (
                IconName::NewArchive,
                theme.accent_primary,
                theme.accent_primary_subtle,
                "正在压缩",
            ),
            ProgressPhase::Testing => (
                IconName::Test,
                theme.accent_primary,
                theme.accent_primary_subtle,
                "正在测试完整性",
            ),
            ProgressPhase::Updating => (
                IconName::Add,
                theme.accent_primary,
                theme.accent_primary_subtle,
                "正在添加文件",
            ),
            ProgressPhase::Deleting => (
                IconName::Delete,
                theme.semantic_danger,
                theme.semantic_danger_subtle,
                "正在删除条目",
            ),
            ProgressPhase::Finalizing => (
                IconName::CheckCircle,
                theme.semantic_success,
                theme.semantic_success_subtle,
                "正在收尾校验",
            ),
        };
    }

    // Fallback inference from title before first ProgressEvent arrives.
    if progress.is_smart_extract {
        (
            IconName::SmartExtract,
            theme.brand_amber,
            theme.brand_amber_subtle,
            "智能解压中",
        )
    } else if progress.title.contains("解压") {
        (
            IconName::Extract,
            theme.accent_primary,
            theme.accent_primary_subtle,
            "正在解压",
        )
    } else if progress.title.contains("创建") || progress.title.contains("压缩") {
        (
            IconName::NewArchive,
            theme.accent_primary,
            theme.accent_primary_subtle,
            "正在压缩",
        )
    } else if progress.title.contains("测试") {
        (
            IconName::Test,
            theme.accent_primary,
            theme.accent_primary_subtle,
            "正在测试",
        )
    } else if progress.title.contains("添加") {
        (
            IconName::Add,
            theme.accent_primary,
            theme.accent_primary_subtle,
            "正在添加",
        )
    } else if progress.title.contains("删除") {
        (
            IconName::Delete,
            theme.semantic_danger,
            theme.semantic_danger_subtle,
            "正在删除",
        )
    } else {
        (
            IconName::Open,
            theme.accent_primary,
            theme.accent_primary_subtle,
            "正在读取",
        )
    }
}

/// Gracefully middle-truncate long archive-relative paths while preserving the filename.
fn truncate_middle(input: &str, max_chars: usize) -> String {
    let chars: Vec<char> = input.chars().collect();
    if chars.len() <= max_chars || max_chars < 10 {
        return input.to_string();
    }
    let head = (max_chars - 1) / 3;
    let tail = max_chars - 1 - head;
    let prefix: String = chars[..head].iter().collect();
    let suffix: String = chars[chars.len() - tail..].iter().collect();
    format!("{prefix}…{suffix}")
}
