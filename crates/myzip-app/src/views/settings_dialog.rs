use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, img, prelude::FluentBuilder, px,
};
use myzip_core::{ArchiveFormat, CompressionLevel, ConflictPolicy, ExtractMode};

use crate::app::MyZipApp;
use crate::icons::{APP_ICON_PNG_PATH, IconName, icon};
use crate::state::{
    ActiveModal, DoubleClickArchiveAction, FinderExtensionState, FinderMenuGroup, FinderMenuItemId,
    SettingsDialogState, SettingsTab, conflict_policy_label, extract_mode_label,
};
use crate::theme::{MONO_FONT, Theme, ThemeMode};

/// macOS Preferences Modal (`docs/bandizip-mac-spec.md` §4.3.6).
pub fn render(
    app: &MyZipApp,
    dialog: &SettingsDialogState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let tabs = [
        SettingsTab::General,
        SettingsTab::Compression,
        SettingsTab::FinderMenu,
        SettingsTab::Appearance,
    ];

    let tab_body = match dialog.active_tab {
        SettingsTab::General => render_general_tab(app, theme, cx),
        SettingsTab::Compression => render_compression_tab(app, theme, cx),
        SettingsTab::FinderMenu => render_finder_menu_tab(app, theme, cx),
        SettingsTab::Appearance => render_appearance_tab(app, theme, cx),
    };

    let content = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        // Header + macOS segmented tab switcher
        .child(
            div()
                .flex_shrink_0()
                .px(px(20.0))
                .pt(px(14.0))
                .pb(px(12.0))
                .rounded_t(px(11.0))
                .border_b_1()
                .border_color(theme.border_subtle)
                .bg(theme.bg_toolbar)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(icon(IconName::Settings, 17.0, theme.text_secondary))
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child("偏好设置"),
                                ),
                        )
                        .child(
                            div()
                                .id("settings-close-x")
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
                .child(
                    div()
                        .p(px(3.0))
                        .rounded(px(7.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .gap(px(4.0))
                        .children(tabs.into_iter().map(|tab| {
                            let active = dialog.active_tab == tab;
                            div()
                                .id(SharedString::from(format!("settings-tab-{tab:?}")))
                                .flex_1()
                                .py(px(5.0))
                                .px(px(10.0))
                                .rounded(px(5.0))
                                .bg(if active {
                                    theme.bg_modal
                                } else {
                                    theme.transparent()
                                })
                                .border_1()
                                .border_color(if active {
                                    theme.border_strong
                                } else {
                                    theme.transparent()
                                })
                                .text_size(px(12.0))
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active {
                                    theme.text_primary
                                } else {
                                    theme.text_secondary
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    if let Some(ActiveModal::Settings(ref mut s)) = this.modal {
                                        s.active_tab = tab;
                                    }
                                    if tab == SettingsTab::FinderMenu {
                                        this.refresh_finder_extension_status(cx);
                                    } else {
                                        cx.notify();
                                    }
                                }))
                                .child(tab.label())
                        })),
                ),
        )
        // Scrollable tab content
        .child(
            div()
                .id("settings-body-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(20.0))
                .py(px(16.0))
                .child(tab_body),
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
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child("更改会即时生效并自动保存"),
                )
                .child(
                    div()
                        .id("settings-done-btn")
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
                        .child("完成"),
                ),
        );

    super::render_modal_backdrop(540.0, true, theme, content, cx)
}

fn render_general_tab(
    app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let prefs = &app.preferences;

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        // Default archive tool registration
        .child(render_default_archive_tool_card(app, theme, cx))
        // Double-click archive default action
        .child(group_card(
            "双击压缩包默认动作",
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(render_double_click_action_card(
                            "pref-double-click-open",
                            IconName::Open,
                            DoubleClickArchiveAction::OpenInMyZip,
                            prefs.double_click_archive_action == DoubleClickArchiveAction::OpenInMyZip,
                            false,
                            theme,
                            cx,
                        ))
                        .child(render_double_click_action_card(
                            "pref-double-click-smart-extract",
                            IconName::SmartExtract,
                            DoubleClickArchiveAction::SmartExtract,
                            prefs.double_click_archive_action
                                == DoubleClickArchiveAction::SmartExtract,
                            true,
                            theme,
                            cx,
                        )),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child("在访达中双击压缩包或通过系统打开时的默认动作；选择「智能解压」后将不打开浏览窗口，直接解压到目标位置。"),
                ),
            theme,
        ))
        // Extract default mode group
        .child(group_card(
            "解压默认行为",
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(field_label("默认解压模式", theme))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .children(
                                    [
                                        ExtractMode::SmartAuto,
                                        ExtractMode::AlwaysCreateFolder,
                                        ExtractMode::Direct,
                                    ]
                                    .into_iter()
                                    .map(|mode| {
                                        let active = prefs.default_extract_mode == mode;
                                        pill_button(
                                            SharedString::from(format!("pref-extract-mode-{mode:?}")),
                                            extract_mode_label(mode),
                                            active,
                                            mode == ExtractMode::SmartAuto,
                                            theme,
                                            cx.listener(move |this, _, _window, cx| {
                                                this.update_preferences(
                                                    |p| p.default_extract_mode = mode,
                                                    cx,
                                                );
                                            }),
                                        )
                                    }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(field_label("点击工具栏「智能解压」时的动作", theme))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(pill_button(
                                    "pref-smart-direct-on".into(),
                                    "直接解压到压缩包所在目录",
                                    prefs.smart_extract_direct,
                                    true,
                                    theme,
                                    cx.listener(|this, _, _window, cx| {
                                        this.update_preferences(
                                            |p| p.smart_extract_direct = true,
                                            cx,
                                        );
                                    }),
                                ))
                                .child(pill_button(
                                    "pref-smart-direct-off".into(),
                                    "打开解压设置弹窗",
                                    !prefs.smart_extract_direct,
                                    false,
                                    theme,
                                    cx.listener(|this, _, _window, cx| {
                                        this.update_preferences(
                                            |p| p.smart_extract_direct = false,
                                            cx,
                                        );
                                    }),
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(field_label("默认同名文件冲突策略", theme))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .children(
                                    [
                                        ConflictPolicy::AutoRename,
                                        ConflictPolicy::Overwrite,
                                        ConflictPolicy::Skip,
                                    ]
                                    .into_iter()
                                    .map(|policy| {
                                        let active = prefs.default_conflict_policy == policy;
                                        pill_button(
                                            SharedString::from(format!("pref-conflict-{policy:?}")),
                                            conflict_policy_label(policy),
                                            active,
                                            false,
                                            theme,
                                            cx.listener(move |this, _, _window, cx| {
                                                this.update_preferences(
                                                    |p| p.default_conflict_policy = policy,
                                                    cx,
                                                );
                                            }),
                                        )
                                    }),
                                ),
                        ),
                )
                .child(toggle_row(
                    "pref-reveal-after-extract",
                    prefs.reveal_after_extract,
                    "解压完成后在访达中显示结果",
                    "自动定位并高亮输出文件夹，便于立即查看",
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.update_preferences(
                            |p| p.reveal_after_extract = !p.reveal_after_extract,
                            cx,
                        );
                    }),
                )),
            theme,
        ))
        .into_any_element()
}

fn render_default_archive_tool_card(
    app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let status = &app.default_archive_tool_status;
    let is_default = status.is_default;
    let (badge_fg, badge_bg) = if is_default {
        (theme.semantic_success, theme.semantic_success_subtle)
    } else {
        (theme.semantic_warning, theme.semantic_warning_subtle)
    };
    let description = if is_default {
        "已关联 .zip、.7z、.rar、.tar、.gz、.bz2、.xz、.zst 等常用压缩格式，双击压缩包即可直接按下方默认动作处理。"
    } else {
        "将 .zip、.7z、.rar、.tar、.gz、.bz2、.xz、.zst 等常用压缩格式关联到 MyZip，双击压缩包即可直接按下方默认动作处理。"
    };
    let matched_hint = if status.total_utis > 0 {
        format!("已关联 {}/{} 种格式", status.matched_utis, status.total_utis)
    } else {
        "尚未检测关联状态".to_string()
    };
    let btn_bg = if is_default {
        theme.accent_primary
    } else {
        theme.brand_amber
    };
    let btn_hover = if is_default {
        theme.accent_primary_hover
    } else {
        theme.brand_amber_hover
    };

    div()
        .p(px(14.0))
        .rounded(px(8.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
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
                            img(APP_ICON_PNG_PATH)
                                .size(px(28.0))
                                .rounded(px(7.0))
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.0))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child("默认压缩工具"),
                                )
                                .child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.5))
                                        .rounded(px(4.0))
                                        .bg(badge_bg)
                                        .text_color(badge_fg)
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(status.label()),
                                ),
                        ),
                )
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(theme.bg_modal)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_size(px(10.5))
                        .font_family(MONO_FONT)
                        .text_color(theme.text_secondary)
                        .flex_shrink_0()
                        .child(SharedString::from(matched_hint)),
                ),
        )
        .child(
            div()
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(theme.text_secondary)
                .child(description),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child("首次关联时 macOS 可能会弹出系统确认框，请选择「使用 MyZip」。"),
                )
                .child(
                    div()
                        .id("default-archive-tool-set-btn")
                        .px(px(12.0))
                        .py(px(5.5))
                        .rounded(px(6.0))
                        .bg(btn_bg)
                        .text_color(theme.text_on_accent)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .hover(|s| s.bg(btn_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.set_as_default_archive_tool(cx);
                        }))
                        .child(icon(IconName::CheckCircle, 13.0, theme.text_on_accent))
                        .child("设为默认压缩工具"),
                ),
        )
        .into_any_element()
}

fn render_double_click_action_card(
    id: &'static str,
    icon_name: IconName,
    action: DoubleClickArchiveAction,
    active: bool,
    amber: bool,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let accent = if amber {
        theme.brand_amber
    } else {
        theme.accent_primary
    };
    let active_bg = if amber {
        theme.brand_amber_subtle
    } else {
        theme.accent_primary_subtle
    };

    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .p(px(11.0))
        .rounded(px(8.0))
        .bg(if active { active_bg } else { theme.bg_modal })
        .border_1()
        .border_color(if active { accent } else { theme.border_subtle })
        .flex()
        .items_start()
        .gap(px(9.0))
        .cursor_pointer()
        .hover(|s| if active { s } else { s.bg(theme.bg_hover) })
        .on_click(cx.listener(move |this, _, _window, cx| {
            this.set_double_click_archive_action(action, cx);
        }))
        // Radio dot
        .child(
            div()
                .mt(px(1.5))
                .size(px(15.0))
                .rounded(px(7.5))
                .border_2()
                .border_color(if active { accent } else { theme.border_strong })
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .children(active.then(|| div().size(px(7.0)).rounded(px(3.5)).bg(accent))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon(icon_name, 14.0, if active { accent } else { theme.text_secondary }))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child(action.label()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(theme.text_secondary)
                        .child(action.description()),
                ),
        )
        .into_any_element()
}

fn render_compression_tab(
    app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let prefs = &app.preferences;

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(group_card(
            "压缩默认行为",
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(field_label("默认新建格式", theme))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(ArchiveFormat::writable_formats().iter().map(|fmt| {
                                    let active = &prefs.default_compress_format == fmt;
                                    let fmt_clone = fmt.clone();
                                    pill_button(
                                        SharedString::from(format!(
                                            "pref-fmt-{}",
                                            fmt.extension()
                                        )),
                                        fmt.display_name(),
                                        active,
                                        *fmt == ArchiveFormat::SevenZ,
                                        theme,
                                        cx.listener(move |this, _, _window, cx| {
                                            let f = fmt_clone.clone();
                                            this.update_preferences(
                                                |p| p.default_compress_format = f,
                                                cx,
                                            );
                                        }),
                                    )
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(field_label("默认压缩级别", theme))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(CompressionLevel::all().iter().copied().map(|lvl| {
                                    let active = prefs.default_compress_level == lvl;
                                    pill_button(
                                        SharedString::from(format!("pref-lvl-{}", lvl.as_mx())),
                                        lvl.label(),
                                        active,
                                        false,
                                        theme,
                                        cx.listener(move |this, _, _window, cx| {
                                            this.update_preferences(
                                                |p| p.default_compress_level = lvl,
                                                cx,
                                            );
                                        }),
                                    )
                                })),
                        ),
                )
                .child(toggle_row(
                    "pref-exclude-macos-junk",
                    prefs.exclude_macos_junk,
                    "默认排除 macOS 隐藏残留文件",
                    "打包与解压时自动过滤 .DS_Store、._* 与 __MACOSX",
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.update_preferences(
                            |p| p.exclude_macos_junk = !p.exclude_macos_junk,
                            cx,
                        );
                    }),
                )),
            theme,
        ))
        .into_any_element()
}

fn render_finder_menu_tab(
    app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let status = &app.finder_extension_status;
    let config = &app.preferences.finder_menu;
    let enabled_count = config.enabled_count();
    let total_count = FinderMenuItemId::all().len();
    let all_enabled = enabled_count >= total_count;
    let none_enabled = enabled_count == 0;

    let is_ext_enabled = status.state == FinderExtensionState::Enabled;
    let (status_label, status_fg, status_bg) = match status.state {
        FinderExtensionState::Enabled => (
            "已启用",
            theme.semantic_success,
            theme.semantic_success_subtle,
        ),
        FinderExtensionState::Disabled => (
            "未启用",
            theme.semantic_warning,
            theme.semantic_warning_subtle,
        ),
        FinderExtensionState::NotRegistered => (
            "未注册",
            theme.semantic_danger,
            theme.semantic_danger_subtle,
        ),
        FinderExtensionState::Unknown => ("状态未知", theme.text_muted, theme.bg_modal),
    };

    let capability_desc = "在访达中右键文件或文件夹可使用「MyZip ▸」菜单，同时在访达窗口右上角工具栏显示 MyZip 下拉按钮。单一扩展开关同时控制右键菜单与工具栏按钮。";
    let status_detail = status.detail.trim().to_string();

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // 1. Finder Sync extension status card
        .child(
            div()
                .p(px(14.0))
                .rounded(px(8.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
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
                                    img(APP_ICON_PNG_PATH)
                                        .size(px(28.0))
                                        .rounded(px(7.0))
                                        .flex_shrink_0(),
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
                                                .gap(px(7.0))
                                                .child(
                                                    div()
                                                        .text_size(px(13.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(theme.text_primary)
                                                        .child("访达扩展（右键菜单与工具栏）"),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(px(4.0))
                                                        .bg(status_bg)
                                                        .text_color(status_fg)
                                                        .text_size(px(10.5))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(status_label),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .line_height(px(16.0))
                                                .text_color(theme.text_secondary)
                                                .child(capability_desc),
                                        )
                                        .children((!status_detail.is_empty()).then(|| {
                                            div()
                                                .truncate()
                                                .text_size(px(11.0))
                                                .text_color(theme.text_muted)
                                                .child(SharedString::from(status_detail))
                                        })),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("finder-ext-restart-finder-btn")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(theme.accent_primary_subtle)
                                .border_1()
                                .border_color(theme.accent_primary)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.accent_primary)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.restart_finder_to_reload_extension(cx);
                                }))
                                .child("重启访达"),
                        )
                        .child(if is_ext_enabled {
                            div()
                                .id("finder-ext-disable-btn")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_modal)
                                .border_1()
                                .border_color(theme.border_strong)
                                .text_color(theme.semantic_danger)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.semantic_danger_subtle))
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.disable_finder_extension(cx);
                                }))
                                .child("停用扩展")
                                .into_any_element()
                        } else {
                            div()
                                .id("finder-ext-enable-btn")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(theme.brand_amber)
                                .text_color(theme.text_on_accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.brand_amber_hover))
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.enable_finder_extension(cx);
                                }))
                                .child("启用扩展")
                                .into_any_element()
                        })
                        .child(
                            div()
                                .id("finder-ext-refresh-btn")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_modal)
                                .border_1()
                                .border_color(theme.border_strong)
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.refresh_finder_extension_status(cx);
                                }))
                                .child("刷新状态"),
                        )
                        .child(
                            div()
                                .id("finder-ext-sys-settings-btn")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_modal)
                                .border_1()
                                .border_color(theme.border_strong)
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.open_finder_extension_settings(cx);
                                }))
                                .child(icon(IconName::ExternalLink, 12.0, theme.text_secondary))
                                .child("系统设置…"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child("提示：若工具栏按钮或右键菜单未显示：1) 确认扩展状态为「已启用」；2) 点击「重启访达」刷新工具栏；3) 若窗口较窄图标可能折叠在「»」中，可拉宽窗口或在访达「显示 → 自定工具栏…」中添加 MyZip。"),
                ),
        )
        // 2. Quick batch actions bar
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .px(px(2.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child(format!("自定义子菜单项（已勾选 {enabled_count}/{total_count} 项）")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(mini_action_btn(
                            "finder-menu-select-all",
                            "全部勾选",
                            !all_enabled,
                            theme,
                            cx.listener(|this, _, _window, cx| {
                                this.set_all_finder_menu_items(true, cx);
                            }),
                        ))
                        .child(mini_action_btn(
                            "finder-menu-clear-all",
                            "全部取消",
                            !none_enabled,
                            theme,
                            cx.listener(|this, _, _window, cx| {
                                this.set_all_finder_menu_items(false, cx);
                            }),
                        ))
                        .child(mini_action_btn(
                            "finder-menu-reset-defaults",
                            "恢复默认",
                            true,
                            theme,
                            cx.listener(|this, _, _window, cx| {
                                this.reset_finder_menu_defaults(cx);
                            }),
                        )),
                ),
        )
        // 3. Compress actions group (5 items)
        .child(group_card_with_hint(
            "压缩功能",
            "右键任意文件或文件夹时显示",
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .children(FinderMenuItemId::compress_items().iter().copied().map(|item| {
                    let checked = config.is_enabled(item);
                    render_finder_menu_item_row(item, checked, theme, cx)
                })),
            theme,
        ))
        // 4. Extract & browse actions group (5 items)
        .child(group_card_with_hint(
            "解压与浏览功能",
            "仅右键选中压缩包时自动显示",
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .children(FinderMenuItemId::extract_items().iter().copied().map(|item| {
                    let checked = config.is_enabled(item);
                    render_finder_menu_item_row(item, checked, theme, cx)
                })),
            theme,
        ))
        .into_any_element()
}

fn render_finder_menu_item_row(
    item: FinderMenuItemId,
    checked: bool,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let (item_icon, icon_color) = match item {
        FinderMenuItemId::CompressDialog => (IconName::NewArchive, theme.accent_primary),
        FinderMenuItemId::Compress7z
        | FinderMenuItemId::CompressZip
        | FinderMenuItemId::CompressTarGz => (IconName::FileArchive, theme.icon_archive),
        FinderMenuItemId::CompressEncrypted => (IconName::Lock, theme.icon_lock),
        FinderMenuItemId::SmartExtract => (IconName::SmartExtract, theme.brand_amber),
        FinderMenuItemId::ExtractToFolder => (IconName::FolderOpen, theme.icon_folder),
        FinderMenuItemId::ExtractDialog => (IconName::Extract, theme.accent_primary),
        FinderMenuItemId::BrowseArchive => (IconName::Preview, theme.text_secondary),
        FinderMenuItemId::TestArchive => (IconName::Test, theme.semantic_success),
    };

    let checkbox_accent = match item.group() {
        FinderMenuGroup::Compress => theme.accent_primary,
        FinderMenuGroup::Extract => theme.brand_amber,
    };

    div()
        .id(SharedString::from(format!("finder-menu-item-{}", item.id())))
        .px(px(8.0))
        .py(px(7.0))
        .rounded(px(6.0))
        .bg(if checked {
            theme.bg_modal
        } else {
            theme.transparent()
        })
        .border_1()
        .border_color(if checked {
            theme.border_subtle
        } else {
            theme.transparent()
        })
        .flex()
        .items_center()
        .gap(px(9.0))
        .cursor_pointer()
        .hover(|s| s.bg(theme.bg_hover))
        .on_click(cx.listener(move |this, _, _window, cx| {
            this.toggle_finder_menu_item(item, cx);
        }))
        // Checkbox
        .child(
            div()
                .size(px(16.0))
                .rounded(px(4.0))
                .bg(if checked {
                    checkbox_accent
                } else {
                    theme.bg_input
                })
                .border_1()
                .border_color(if checked {
                    checkbox_accent
                } else {
                    theme.border_strong
                })
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .children(checked.then(|| icon(IconName::CheckCircle, 10.5, theme.text_on_accent))),
        )
        // Action icon
        .child(icon(
            item_icon,
            14.0,
            if checked {
                icon_color
            } else {
                theme.text_muted
            },
        ))
        // Label & description
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.5))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if checked {
                            theme.text_primary
                        } else {
                            theme.text_secondary
                        })
                        .child(item.label()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child(item.description()),
                ),
        )
        .into_any_element()
}

fn mini_action_btn(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let mut el = div()
        .id(id)
        .px(px(8.0))
        .py(px(3.5))
        .rounded(px(5.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(if enabled {
            theme.border_strong
        } else {
            theme.border_subtle
        })
        .text_size(px(11.5))
        .text_color(if enabled {
            theme.text_primary
        } else {
            theme.text_disabled
        })
        .child(label);
    if enabled {
        el = el
            .cursor_pointer()
            .hover(|s| s.bg(theme.bg_hover))
            .on_click(on_click);
    }
    el.into_any_element()
}

fn group_card_with_hint(
    title: &'static str,
    hint: &'static str,
    body: impl IntoElement,
    theme: &Theme,
) -> AnyElement {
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
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child(hint),
                ),
        )
        .child(body)
        .into_any_element()
}

fn render_appearance_tab(
    app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let current_mode = app.preferences.theme_mode;

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        // Theme cards
        .child(group_card(
            "外观主题（即时切换）",
            div()
                .flex()
                .gap(px(10.0))
                .children(
                    [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark]
                        .into_iter()
                        .map(|mode| {
                            let active = current_mode == mode;
                            render_theme_card(mode, active, theme, cx)
                        }),
                ),
            theme,
        ))
        .into_any_element()
}

fn render_theme_card(
    mode: ThemeMode,
    active: bool,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let preview_swatch = match mode {
        ThemeMode::Light => div()
            .w_full()
            .h(px(40.0))
            .rounded(px(5.0))
            .bg(gpui::rgba(0xF5F5F7FF))
            .border_1()
            .border_color(gpui::rgba(0xD1D5DBFF))
            .p(px(6.0))
            .flex()
            .gap(px(4.0))
            .child(div().w(px(16.0)).h_full().rounded(px(3.0)).bg(gpui::rgba(0xECECEFFF)))
            .child(div().flex_1().h_full().rounded(px(3.0)).bg(gpui::rgba(0xFFFFFFFF))),
        ThemeMode::Dark => div()
            .w_full()
            .h(px(40.0))
            .rounded(px(5.0))
            .bg(gpui::rgba(0x1C1C1EFF))
            .border_1()
            .border_color(gpui::rgba(0x3D3D43FF))
            .p(px(6.0))
            .flex()
            .gap(px(4.0))
            .child(div().w(px(16.0)).h_full().rounded(px(3.0)).bg(gpui::rgba(0x232326FF)))
            .child(div().flex_1().h_full().rounded(px(3.0)).bg(gpui::rgba(0x161618FF))),
        ThemeMode::System => div()
            .w_full()
            .h(px(40.0))
            .rounded(px(5.0))
            .overflow_hidden()
            .border_1()
            .border_color(theme.border_strong)
            .flex()
            .child(div().flex_1().h_full().bg(gpui::rgba(0xF5F5F7FF)))
            .child(div().flex_1().h_full().bg(gpui::rgba(0x1C1C1EFF))),
    };

    div()
        .id(SharedString::from(format!("pref-theme-{mode:?}")))
        .flex_1()
        .p(px(8.0))
        .rounded(px(8.0))
        .bg(if active {
            theme.accent_primary_subtle
        } else {
            theme.bg_modal
        })
        .border_1()
        .border_color(if active {
            theme.accent_primary
        } else {
            theme.border_subtle
        })
        .flex()
        .flex_col()
        .items_center()
        .gap(px(7.0))
        .cursor_pointer()
        .hover(|s| if active { s } else { s.bg(theme.bg_hover) })
        .on_click(cx.listener(move |this, _, _window, cx| {
            this.update_preferences(|p| p.theme_mode = mode, cx);
        }))
        .child(preview_swatch)
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    theme.accent_primary
                } else {
                    theme.text_primary
                })
                .child(mode.label()),
        )
        .into_any_element()
}

fn group_card(title: &'static str, body: impl IntoElement, theme: &Theme) -> AnyElement {
    div()
        .p(px(14.0))
        .rounded(px(8.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child(title),
        )
        .child(body)
        .into_any_element()
}

fn field_label(label: &'static str, theme: &Theme) -> AnyElement {
    div()
        .text_size(px(11.5))
        .text_color(theme.text_secondary)
        .child(label)
        .into_any_element()
}

fn pill_button(
    id: SharedString,
    label: &str,
    active: bool,
    amber: bool,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let active_bg = if amber {
        theme.brand_amber
    } else {
        theme.accent_primary
    };
    div()
        .id(id)
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(if active { active_bg } else { theme.bg_modal })
        .border_1()
        .border_color(if active {
            active_bg
        } else {
            theme.border_strong
        })
        .text_size(px(12.0))
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(if active {
            theme.text_on_accent
        } else {
            theme.text_primary
        })
        .cursor_pointer()
        .hover(|s| if active { s } else { s.bg(theme.bg_hover) })
        .on_click(on_click)
        .child(SharedString::from(label.to_string()))
        .into_any_element()
}

fn toggle_row(
    id: &'static str,
    checked: bool,
    title: &'static str,
    subtitle: &'static str,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .pt(px(6.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child(subtitle),
                ),
        )
        // macOS pill switch
        .child(
            div()
                .w(px(34.0))
                .h(px(20.0))
                .rounded(px(10.0))
                .p(px(2.0))
                .bg(if checked {
                    theme.accent_primary
                } else {
                    theme.border_strong
                })
                .flex()
                .items_center()
                .justify_end()
                .when(!checked, |s| s.justify_start())
                .flex_shrink_0()
                .child(div().size(px(16.0)).rounded(px(8.0)).bg(theme.text_on_accent)),
        )
        .into_any_element()
}
