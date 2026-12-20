use gpui::{
    AnyElement, Context, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::app::MyZipApp;
use crate::icons::{IconName, icon};
use crate::state::OpenArchiveState;
use crate::theme::{Theme, layout};
use crate::views::render_format_badge;

/// Unified macOS Titlebar (34px) + Bandizip Iconic Vertical Icon+Label Toolbar (54px)
/// (`docs/bandizip-mac-spec.md` §4.2.A).
pub fn render(
    _app: &MyZipApp,
    archive: &OpenArchiveState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    div()
        .w_full()
        .flex_shrink_0()
        .bg(theme.bg_toolbar)
        .border_b_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .child(render_title_row(archive, theme, cx))
        .child(render_action_row(archive, theme, cx))
        .into_any_element()
}

fn render_title_row(
    archive: &OpenArchiveState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let file_name = archive.archive_file_name();
    let format_label = archive.info.format.display_name();
    let is_encrypted = archive.info.is_encrypted || archive.info.headers_encrypted;
    let sidebar_on = archive.sidebar_visible;
    let preview_on = archive.preview_visible;

    div()
        .h(px(layout::TITLEBAR_HEIGHT))
        .w_full()
        .pl(px(layout::TRAFFIC_LIGHT_SAFE_WIDTH))
        .pr(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        // Left: sidebar toggle + home/close archive button
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .id("titlebar-toggle-sidebar")
                        .size(px(24.0))
                        .rounded(px(5.0))
                        .bg(if sidebar_on {
                            theme.accent_primary_subtle
                        } else {
                            theme.transparent()
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.toggle_sidebar(cx);
                        }))
                        .child(icon(
                            IconName::Sidebar,
                            15.0,
                            if sidebar_on {
                                theme.accent_primary
                            } else {
                                theme.text_secondary
                            },
                        )),
                )
                .child(
                    div()
                        .id("titlebar-close-archive")
                        .h(px(24.0))
                        .px(px(7.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.close_archive(cx);
                        }))
                        .child(icon(IconName::ChevronLeft, 12.0, theme.text_secondary))
                        .child("主页"),
                ),
        )
        // Center: archive filename + format badge + encrypted indicator
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(7.0))
                .max_w(px(480.0))
                .min_w_0()
                .px(px(10.0))
                .overflow_hidden()
                .child(icon(IconName::FileArchive, 14.0, theme.icon_archive))
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(file_name),
                )
                .child(render_format_badge(format_label, theme))
                .children(is_encrypted.then(|| {
                    div()
                        .px(px(5.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(theme.semantic_warning_subtle)
                        .flex()
                        .items_center()
                        .gap(px(3.0))
                        .flex_shrink_0()
                        .child(icon(IconName::Lock, 11.0, theme.icon_lock))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.semantic_warning)
                                .child(if archive.info.headers_encrypted {
                                    "文件头加密"
                                } else {
                                    "已加密"
                                }),
                        )
                })),
        )
        // Right: quick preview toggle pill
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(4.0))
                .child(
                    div()
                        .id("titlebar-toggle-preview")
                        .h(px(24.0))
                        .px(px(8.0))
                        .rounded(px(5.0))
                        .bg(if preview_on {
                            theme.accent_primary_subtle
                        } else {
                            theme.transparent()
                        })
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.toggle_preview(cx);
                        }))
                        .child(icon(
                            IconName::Preview,
                            14.0,
                            if preview_on {
                                theme.accent_primary
                            } else {
                                theme.text_secondary
                            },
                        ))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if preview_on {
                                    theme.accent_primary
                                } else {
                                    theme.text_secondary
                                })
                                .child("预览"),
                        ),
                ),
        )
        .into_any_element()
}

fn render_action_row(
    archive: &OpenArchiveState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let can_modify = archive.can_modify_in_place();
    let has_selection = archive.selected_count() > 0;
    let can_delete = can_modify && has_selection;
    let preview_active = archive.preview_visible;

    div()
        .h(px(layout::TOOLBAR_HEIGHT))
        .w_full()
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                // Group 1: Open & New
                .child(render_toolbar_button(
                    "tb-open",
                    IconName::Open,
                    "打开",
                    ToolbarButtonStyle::Normal,
                    true,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.open_archive_picker(cx);
                    }),
                ))
                .child(render_toolbar_button(
                    "tb-new",
                    IconName::NewArchive,
                    "新建",
                    ToolbarButtonStyle::Normal,
                    true,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.open_compress_dialog(Vec::new(), cx);
                    }),
                ))
                .child(render_separator(theme))
                // Group 2: Core Bandizip Extraction (Extract + Smart Extract)
                .child(render_toolbar_button(
                    "tb-smart-extract",
                    IconName::SmartExtract,
                    "智能解压",
                    ToolbarButtonStyle::AmberPrimary,
                    true,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.trigger_smart_extract(cx);
                    }),
                ))
                .child(render_toolbar_button(
                    "tb-extract",
                    IconName::Extract,
                    "解压",
                    ToolbarButtonStyle::AccentPrimary,
                    true,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.open_extract_dialog(false, cx);
                    }),
                ))
                .child(render_separator(theme))
                // Group 3: Test, Add, Delete
                .child(render_toolbar_button(
                    "tb-test",
                    IconName::Test,
                    "测试",
                    ToolbarButtonStyle::Normal,
                    true,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.run_test_archive(cx);
                    }),
                ))
                .child(render_toolbar_button(
                    "tb-add",
                    IconName::Add,
                    "添加",
                    ToolbarButtonStyle::Normal,
                    can_modify,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.trigger_add_files_to_open_archive(cx);
                    }),
                ))
                .child(render_toolbar_button(
                    "tb-delete",
                    IconName::Delete,
                    "删除",
                    ToolbarButtonStyle::DangerHover,
                    can_delete,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.prompt_delete_selected(cx);
                    }),
                ))
                .child(render_separator(theme))
                // Group 4: Info, Preview, Settings
                .child(render_toolbar_button(
                    "tb-info",
                    IconName::Info,
                    "信息",
                    ToolbarButtonStyle::Normal,
                    true,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.open_info_dialog(cx);
                    }),
                ))
                .child(render_toolbar_button(
                    "tb-preview",
                    IconName::Preview,
                    "预览",
                    if preview_active {
                        ToolbarButtonStyle::Active
                    } else {
                        ToolbarButtonStyle::Normal
                    },
                    true,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.toggle_preview(cx);
                    }),
                ))
                .child(render_toolbar_button(
                    "tb-settings",
                    IconName::Settings,
                    "设置",
                    ToolbarButtonStyle::Normal,
                    true,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.open_settings_dialog(cx);
                    }),
                )),
        )
        // Right subtle read-only notice when format cannot be modified in place
        .children((!can_modify).then(|| {
            div()
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .text_size(px(11.0))
                .text_color(theme.text_muted)
                .child("只读格式")
        }))
        .into_any_element()
}

#[derive(Clone, Copy)]
enum ToolbarButtonStyle {
    Normal,
    Active,
    AmberPrimary,
    AccentPrimary,
    DangerHover,
}

fn render_toolbar_button(
    id: &'static str,
    icon_name: IconName,
    label: &'static str,
    style: ToolbarButtonStyle,
    enabled: bool,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let (bg, hover_bg, border_color, icon_color, label_color): (Hsla, Hsla, Hsla, Hsla, Hsla) =
        if !enabled {
            (
                theme.transparent(),
                theme.transparent(),
                theme.transparent(),
                theme.text_disabled,
                theme.text_disabled,
            )
        } else {
            match style {
                ToolbarButtonStyle::Normal => (
                    theme.transparent(),
                    theme.bg_hover,
                    theme.transparent(),
                    theme.text_primary,
                    theme.text_secondary,
                ),
                ToolbarButtonStyle::Active => (
                    theme.accent_primary_subtle,
                    theme.accent_primary_subtle,
                    theme.accent_primary,
                    theme.accent_primary,
                    theme.accent_primary,
                ),
                ToolbarButtonStyle::AmberPrimary => (
                    theme.brand_amber_subtle,
                    if theme.is_dark {
                        gpui::rgba(0xFBBF2438).into()
                    } else {
                        gpui::rgba(0xF59E0B30).into()
                    },
                    theme.brand_amber,
                    theme.brand_amber,
                    theme.text_primary,
                ),
                ToolbarButtonStyle::AccentPrimary => (
                    theme.accent_primary,
                    theme.accent_primary_hover,
                    theme.accent_primary,
                    theme.text_on_accent,
                    theme.text_on_accent,
                ),
                ToolbarButtonStyle::DangerHover => (
                    theme.transparent(),
                    theme.semantic_danger_subtle,
                    theme.transparent(),
                    theme.text_primary,
                    theme.text_secondary,
                ),
            }
        };

    let mut btn = div()
        .id(id)
        .min_w(px(54.0))
        .h(px(44.0))
        .px(px(8.0))
        .rounded(px(7.0))
        .bg(bg)
        .border_1()
        .border_color(border_color)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(3.0))
        .child(icon(icon_name, 18.0, icon_color))
        .child(
            div()
                .text_size(px(11.0))
                .line_height(px(13.0))
                .font_weight(if matches!(
                    style,
                    ToolbarButtonStyle::AmberPrimary | ToolbarButtonStyle::AccentPrimary
                ) {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(label_color)
                .child(label),
        );

    if enabled {
        btn = btn
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .on_click(on_click);
    } else {
        btn = btn.opacity(0.65);
    }

    btn.into_any_element()
}

fn render_separator(theme: &Theme) -> AnyElement {
    div()
        .w(px(1.0))
        .h(px(28.0))
        .mx(px(4.0))
        .bg(theme.border_subtle)
        .flex_shrink_0()
        .into_any_element()
}
