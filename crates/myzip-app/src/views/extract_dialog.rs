use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use myzip_core::{ArchiveFormat, ConflictPolicy, ExtractMode, SmartExtractReason};

use crate::app::MyZipApp;
use crate::icons::{IconName, icon};
use crate::state::{ActiveModal, ExtractDialogState, TextFieldId, shorten_home_path};
use crate::theme::{MONO_FONT, Theme};

/// Bandizip Smart Extract & Extract Options Modal (`docs/bandizip-mac-spec.md` §4.3.1).
pub fn render(
    app: &MyZipApp,
    dialog: &ExtractDialogState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let format_label = ArchiveFormat::from_path(&dialog.archive_path)
        .display_name()
        .to_string();
    let decision = dialog.preview_decision();
    let (predicted_path, reason_hint) = format_prediction(&decision);
    let has_selection = !dialog.selected_paths.is_empty();
    let is_smart = dialog.mode == ExtractMode::SmartAuto;

    let content = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        // Modal header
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
                                .size(px(32.0))
                                .rounded(px(8.0))
                                .bg(theme.brand_amber_subtle)
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .child(icon(IconName::SmartExtract, 18.0, theme.brand_amber)),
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
                                                .text_color(theme.text_primary)
                                                .child("解压压缩包"),
                                        )
                                        .child(super::render_format_badge(&format_label, theme)),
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
                        .id("extract-modal-close")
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
        // Scrollable form body
        .child(
            div()
                .id("extract-modal-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(20.0))
                .py(px(16.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                // 1. Extract scope
                .child(render_scope_selector(dialog, has_selection, theme, cx))
                // 2. Destination path
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(section_label("目标文件夹", theme))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(super::render_text_input(
                                    app,
                                    TextFieldId::ExtractDestination,
                                    "输入或选择解压目标文件夹…",
                                    false,
                                    true,
                                    dialog.error_message.is_some(),
                                    theme,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .id("extract-browse-btn")
                                        .h(px(30.0))
                                        .px(px(12.0))
                                        .rounded(px(6.0))
                                        .bg(theme.bg_card)
                                        .border_1()
                                        .border_color(theme.border_strong)
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_primary)
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_click(cx.listener(|this, _, _window, cx| {
                                            this.pick_extract_destination(cx);
                                        }))
                                        .child(icon(
                                            IconName::FolderOpen,
                                            13.0,
                                            theme.text_secondary,
                                        ))
                                        .child("浏览…"),
                                ),
                        ),
                )
                // 3. Bandizip signature extract mode cards
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(section_label("解压模式", theme))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(render_mode_card(
                                    ExtractMode::SmartAuto,
                                    dialog.mode == ExtractMode::SmartAuto,
                                    "智能解压",
                                    Some("推荐"),
                                    "自动判断单根目录，避免嵌套双目录",
                                    true,
                                    theme,
                                    cx,
                                ))
                                .child(render_mode_card(
                                    ExtractMode::AlwaysCreateFolder,
                                    dialog.mode == ExtractMode::AlwaysCreateFolder,
                                    "始终创建同名文件夹",
                                    None,
                                    "固定解压至以压缩包命名的子目录中",
                                    false,
                                    theme,
                                    cx,
                                ))
                                .child(render_mode_card(
                                    ExtractMode::Direct,
                                    dialog.mode == ExtractMode::Direct,
                                    "直接解压到目标位置",
                                    None,
                                    "不创建外层文件夹，直接释放全部文件",
                                    false,
                                    theme,
                                    cx,
                                )),
                        ),
                )
                // 4. Live predicted output path preview
                .child(
                    div()
                        .px(px(12.0))
                        .py(px(9.0))
                        .rounded(px(8.0))
                        .bg(theme.brand_amber_subtle)
                        .border_1()
                        .border_color(if is_smart {
                            theme.brand_amber
                        } else {
                            theme.border_subtle
                        })
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(icon(IconName::SmartExtract, 13.0, theme.brand_amber))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child("实时目标路径预览"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(theme.text_secondary)
                                        .child(SharedString::from(format!("· {reason_hint}"))),
                                ),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.0))
                                .font_family(MONO_FONT)
                                .text_color(theme.text_primary)
                                .child(SharedString::from(predicted_path)),
                        ),
                )
                // 5. Conflict policy segmented control
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(section_label("同名文件冲突策略", theme))
                        .child(render_conflict_segmented(dialog.conflict_policy, theme, cx)),
                )
                // 6. Optional password field when archive is encrypted
                .children(
                    (dialog.needs_password || !dialog.password.is_empty()).then(|| {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(icon(IconName::Lock, 12.0, theme.icon_lock))
                                    .child(section_label("解压密码", theme)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(super::render_text_input(
                                        app,
                                        TextFieldId::ExtractPassword,
                                        "该压缩包已加密，请输入解压密码…",
                                        !dialog.show_password,
                                        false,
                                        false,
                                        theme,
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .id("extract-toggle-pw")
                                            .size(px(30.0))
                                            .rounded(px(6.0))
                                            .bg(theme.bg_card)
                                            .border_1()
                                            .border_color(theme.border_strong)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .flex_shrink_0()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(theme.bg_hover))
                                            .on_click(cx.listener(|this, _, _window, cx| {
                                                if let Some(ActiveModal::Extract(ref mut d)) =
                                                    this.modal
                                                {
                                                    d.show_password = !d.show_password;
                                                    cx.notify();
                                                }
                                            }))
                                            .child(icon(
                                                if dialog.show_password {
                                                    IconName::EyeOff
                                                } else {
                                                    IconName::Eye
                                                },
                                                14.0,
                                                theme.text_secondary,
                                            )),
                                    ),
                            )
                    }),
                )
                // 7. Checkboxes
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .pt(px(2.0))
                        .child(render_checkbox(
                            "extract-reveal-finder",
                            dialog.reveal_in_finder,
                            "解压完成后在访达中显示",
                            theme,
                            cx.listener(|this, _, _window, cx| {
                                if let Some(ActiveModal::Extract(ref mut d)) = this.modal {
                                    d.reveal_in_finder = !d.reveal_in_finder;
                                    cx.notify();
                                }
                            }),
                        ))
                        .child(render_checkbox(
                            "extract-exclude-junk",
                            dialog.exclude_macos_junk,
                            "排除 macOS 隐藏残留文件（.DS_Store、__MACOSX）",
                            theme,
                            cx.listener(|this, _, _window, cx| {
                                if let Some(ActiveModal::Extract(ref mut d)) = this.modal {
                                    d.exclude_macos_junk = !d.exclude_macos_junk;
                                    cx.notify();
                                }
                            }),
                        )),
                )
                // Error banner
                .children(dialog.error_message.as_ref().map(|msg| {
                    div()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(6.0))
                        .bg(theme.semantic_danger_subtle)
                        .border_1()
                        .border_color(theme.semantic_danger)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon(IconName::AlertCircle, 14.0, theme.semantic_danger))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.semantic_danger)
                                .child(SharedString::from(msg.clone())),
                        )
                })),
        )
        // Modal footer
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
                        .id("extract-cancel-btn")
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
                        .id("extract-submit-btn")
                        .px(px(16.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(if is_smart {
                            theme.brand_amber
                        } else {
                            theme.accent_primary
                        })
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_on_accent)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(|s| {
                            s.bg(if is_smart {
                                theme.brand_amber_hover
                            } else {
                                theme.accent_primary_hover
                            })
                        })
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.submit_extract_dialog(cx);
                        }))
                        .child(icon(
                            if is_smart {
                                IconName::SmartExtract
                            } else {
                                IconName::Extract
                            },
                            14.0,
                            theme.text_on_accent,
                        ))
                        .child("开始解压"),
                ),
        );

    super::render_modal_backdrop(520.0, true, theme, content, cx)
}

fn section_label(label: &'static str, theme: &Theme) -> AnyElement {
    div()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_secondary)
        .child(label)
        .into_any_element()
}

fn render_scope_selector(
    dialog: &ExtractDialogState,
    has_selection: bool,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let all_active = !dialog.selected_only;
    let sel_active = dialog.selected_only && has_selection;

    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(section_label("解压范围", theme))
        .child(
            div()
                .p(px(3.0))
                .rounded(px(7.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .gap(px(4.0))
                .child(
                    div()
                        .id("extract-scope-all")
                        .flex_1()
                        .py(px(5.0))
                        .px(px(10.0))
                        .rounded(px(5.0))
                        .bg(if all_active {
                            theme.accent_primary
                        } else {
                            theme.transparent()
                        })
                        .text_color(if all_active {
                            theme.text_on_accent
                        } else {
                            theme.text_primary
                        })
                        .text_size(px(12.0))
                        .font_weight(if all_active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _window, cx| {
                            if let Some(ActiveModal::Extract(ref mut d)) = this.modal {
                                d.selected_only = false;
                                cx.notify();
                            }
                        }))
                        .child(format!("全部文件（{} 项）", dialog.total_entry_count)),
                )
                .child({
                    let mut sel_el = div()
                        .id("extract-scope-selected")
                        .flex_1()
                        .py(px(5.0))
                        .px(px(10.0))
                        .rounded(px(5.0))
                        .bg(if sel_active {
                            theme.accent_primary
                        } else {
                            theme.transparent()
                        })
                        .text_color(if sel_active {
                            theme.text_on_accent
                        } else if has_selection {
                            theme.text_primary
                        } else {
                            theme.text_disabled
                        })
                        .text_size(px(12.0))
                        .font_weight(if sel_active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(format!("仅选中项（{} 项）", dialog.selected_paths.len()));
                    if has_selection {
                        sel_el = sel_el.cursor_pointer().on_click(cx.listener(
                            |this, _, _window, cx| {
                                if let Some(ActiveModal::Extract(ref mut d)) = this.modal {
                                    d.selected_only = true;
                                    cx.notify();
                                }
                            },
                        ));
                    }
                    sel_el
                }),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_mode_card(
    mode: ExtractMode,
    selected: bool,
    title: &'static str,
    badge: Option<&'static str>,
    description: &'static str,
    amber_style: bool,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let active_accent = if amber_style {
        theme.brand_amber
    } else {
        theme.accent_primary
    };
    let active_bg = if amber_style {
        theme.brand_amber_subtle
    } else {
        theme.accent_primary_subtle
    };

    div()
        .id(SharedString::from(format!("extract-mode-{mode:?}")))
        .px(px(12.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .bg(if selected { active_bg } else { theme.bg_card })
        .border_1()
        .border_color(if selected {
            active_accent
        } else {
            theme.border_subtle
        })
        .flex()
        .items_center()
        .gap(px(10.0))
        .cursor_pointer()
        .hover(|s| {
            if selected {
                s
            } else {
                s.bg(theme.bg_hover)
            }
        })
        .on_click(cx.listener(move |this, _, _window, cx| {
            if let Some(ActiveModal::Extract(ref mut d)) = this.modal {
                d.mode = mode;
                cx.notify();
            }
        }))
        // Radio indicator dot
        .child(
            div()
                .size(px(16.0))
                .rounded(px(8.0))
                .border_2()
                .border_color(if selected {
                    active_accent
                } else {
                    theme.border_strong
                })
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .children(selected.then(|| {
                    div()
                        .size(px(8.0))
                        .rounded(px(4.0))
                        .bg(active_accent)
                })),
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
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .children(
                            amber_style.then(|| icon(IconName::SmartExtract, 13.0, theme.brand_amber)),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(title),
                        )
                        .children(badge.map(|b| {
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(theme.brand_amber)
                                .text_color(theme.text_on_accent)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(b)
                        })),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_secondary)
                        .child(description),
                ),
        )
        .into_any_element()
}

fn render_conflict_segmented(
    current: ConflictPolicy,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let items = [
        (ConflictPolicy::Overwrite, "覆盖"),
        (ConflictPolicy::Skip, "跳过"),
        (ConflictPolicy::AutoRename, "自动重命名"),
    ];

    div()
        .p(px(3.0))
        .rounded(px(7.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .flex()
        .gap(px(4.0))
        .children(items.into_iter().map(|(policy, label)| {
            let active = current == policy;
            div()
                .id(SharedString::from(format!("extract-conflict-{policy:?}")))
                .flex_1()
                .py(px(5.0))
                .px(px(8.0))
                .rounded(px(5.0))
                .bg(if active {
                    theme.accent_primary
                } else {
                    theme.transparent()
                })
                .text_color(if active {
                    theme.text_on_accent
                } else {
                    theme.text_primary
                })
                .text_size(px(12.0))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| {
                    if active {
                        s
                    } else {
                        s.bg(theme.bg_hover)
                    }
                })
                .on_click(cx.listener(move |this, _, _window, cx| {
                    if let Some(ActiveModal::Extract(ref mut d)) = this.modal {
                        d.conflict_policy = policy;
                        cx.notify();
                    }
                }))
                .child(label)
        }))
        .into_any_element()
}

fn render_checkbox(
    id: &'static str,
    checked: bool,
    label: &'static str,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .size(px(16.0))
                .rounded(px(4.0))
                .bg(if checked {
                    theme.accent_primary
                } else {
                    theme.bg_input
                })
                .border_1()
                .border_color(if checked {
                    theme.accent_primary
                } else {
                    theme.border_strong
                })
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .children(checked.then(|| icon(IconName::CheckCircle, 11.0, theme.text_on_accent))),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(theme.text_primary)
                .child(label),
        )
        .into_any_element()
}

fn format_prediction(decision: &myzip_core::SmartExtractDecision) -> (String, &'static str) {
    let display_path = match (&decision.reason, &decision.single_root_folder) {
        (SmartExtractReason::SingleRootFolder, Some(root)) => {
            let combined = decision.target_dir.join(root);
            format!("{}/", shorten_home_path(&combined))
        }
        _ => format!("{}/", shorten_home_path(&decision.target_dir)),
    };

    let hint = match decision.reason {
        SmartExtractReason::SingleRootFolder => "检测到单一根目录，直接解压避免套娃",
        SmartExtractReason::SingleRootFile => "单文件自动归入同名子目录",
        SmartExtractReason::MultipleTopLevelEntries => "多个顶层项目，自动新建同名子目录",
        SmartExtractReason::EmptyArchive => "空压缩包",
        SmartExtractReason::ForcedAlwaysFolder => "始终创建同名子目录",
        SmartExtractReason::ForcedDirect => "直接释放到目标目录",
    };

    (display_path, hint)
}
