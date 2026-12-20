use gpui::{
    AnyElement, Context, ExternalPaths, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, img, px,
};

use crate::app::MyZipApp;
use crate::icons::{APP_ICON_PNG_PATH, IconName, icon};
use crate::state::{format_bytes, format_relative_time};
use crate::theme::{MONO_FONT, Theme, ThemeMode, layout};
use crate::views::render_format_badge;

/// Welcome / Drop Home Window (`docs/bandizip-mac-spec.md` §4.1).
pub fn render(
    app: &MyZipApp,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let is_dragging = app.drag_hover.is_some();

    div()
        .id("home-root")
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_content)
        .text_color(theme.text_primary)
        .child(render_top_titlebar(app, theme, cx))
        .child(
            div()
                .id("home-scroll")
                .flex_1()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .items_center()
                .px(px(28.0))
                .pt(px(12.0))
                .pb(px(24.0))
                .child(
                    div()
                        .w_full()
                        .max_w(px(760.0))
                        .flex()
                        .flex_col()
                        .gap(px(18.0))
                        .child(render_brand_header(theme))
                        .child(render_quick_actions(theme, cx))
                        .child(render_dropzone(is_dragging, theme, cx))
                        .child(render_recent_archives(app, theme, cx)),
                ),
        )
        .child(render_footer(app, theme, cx))
        .into_any_element()
}

fn render_top_titlebar(
    app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let next_theme = cycle_theme_mode(app.preferences.theme_mode);
    let current_theme_label = app.preferences.theme_mode.label();

    div()
        .h(px(38.0))
        .w_full()
        .flex_shrink_0()
        .pl(px(layout::TRAFFIC_LIGHT_SAFE_WIDTH))
        .pr(px(14.0))
        .flex()
        .items_center()
        .justify_between()
        .child(div())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .id("home-top-theme-btn")
                        .h(px(26.0))
                        .px(px(9.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.update_preferences(|p| p.theme_mode = next_theme, cx);
                        }))
                        .child(format!("外观：{current_theme_label}")),
                )
                .child(
                    div()
                        .id("home-top-settings-btn")
                        .h(px(26.0))
                        .px(px(8.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.open_settings_dialog(cx);
                        }))
                        .child(icon(IconName::Settings, 15.0, theme.text_secondary))
                        .child("设置"),
                ),
        )
        .into_any_element()
}

fn render_brand_header(theme: &Theme) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(16.0))
        .pt(px(4.0))
        .child(
            div()
                .size(px(58.0))
                .rounded(px(14.0))
                .bg(theme.brand_amber_subtle)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .flex_shrink_0()
                .child(img(APP_ICON_PNG_PATH).size(px(56.0)).rounded(px(13.0))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(22.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_height(px(28.0))
                                .text_color(theme.text_primary)
                                .child("MyZip"),
                        )
                        .child(
                            div()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(theme.brand_amber_subtle)
                                .text_color(theme.brand_amber)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("macOS"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(theme.text_secondary)
                        .child("极速、原生的 macOS 压缩包管理工具"),
                ),
        )
        .into_any_element()
}

fn render_quick_actions(theme: &Theme, cx: &mut Context<MyZipApp>) -> AnyElement {
    div()
        .w_full()
        .flex()
        .gap(px(12.0))
        .child(render_action_card(
            "home-action-open",
            IconName::Open,
            theme.accent_primary,
            theme.accent_primary_subtle,
            "打开压缩包",
            "浏览或管理已有压缩文件",
            "⌘O",
            false,
            theme,
            cx.listener(|this, _, _window, cx| {
                this.open_archive_picker(cx);
            }),
        ))
        .child(render_action_card(
            "home-action-new",
            IconName::NewArchive,
            theme.icon_code,
            if theme.is_dark {
                gpui::rgba(0x8B5CF629).into()
            } else {
                gpui::rgba(0x7C3AED1C).into()
            },
            "新建压缩包",
            "打包文件为 7z / ZIP / TAR",
            "⌘N",
            false,
            theme,
            cx.listener(|this, _, _window, cx| {
                this.open_compress_dialog(Vec::new(), cx);
            }),
        ))
        .child(render_action_card(
            "home-action-smart-extract",
            IconName::SmartExtract,
            theme.brand_amber,
            theme.brand_amber_subtle,
            "快速智能解压",
            "选择压缩包并自动防套娃解压",
            "⌘E",
            true,
            theme,
            cx.listener(|this, _, _window, cx| {
                this.trigger_smart_extract(cx);
            }),
        ))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_action_card(
    id: &'static str,
    icon_name: IconName,
    icon_color: gpui::Hsla,
    icon_bg: gpui::Hsla,
    title: &'static str,
    subtitle: &'static str,
    shortcut: &'static str,
    highlighted: bool,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let border_default = if highlighted {
        theme.brand_amber
    } else {
        theme.border_subtle
    };
    let bg_default = if highlighted {
        theme.brand_amber_subtle
    } else {
        theme.bg_card
    };
    let hover_border = if highlighted {
        theme.brand_amber_hover
    } else {
        theme.accent_primary
    };

    div()
        .id(id)
        .flex_1()
        .h(px(90.0))
        .p(px(14.0))
        .rounded(px(10.0))
        .bg(bg_default)
        .border_1()
        .border_color(border_default)
        .flex()
        .flex_col()
        .justify_between()
        .cursor_pointer()
        .hover(move |s| s.border_color(hover_border).bg(theme.bg_hover))
        .on_click(on_click)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .size(px(32.0))
                        .rounded(px(8.0))
                        .bg(icon_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(icon_name, 18.0, icon_color)),
                )
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(theme.bg_content)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_size(px(10.0))
                        .font_family(MONO_FONT)
                        .text_color(theme.text_muted)
                        .child(shortcut),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(subtitle),
                ),
        )
        .into_any_element()
}

fn render_dropzone(
    is_dragging: bool,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let border_col = if is_dragging {
        theme.border_dropzone
    } else {
        theme.border_strong
    };
    let bg_col = if is_dragging {
        theme.brand_amber_subtle
    } else {
        theme.bg_card
    };

    let dropzone_border = theme.border_dropzone;
    let dropzone_bg = theme.brand_amber_subtle;

    div()
        .id("home-dropzone")
        .w_full()
        .h(px(108.0))
        .px(px(20.0))
        .rounded(px(12.0))
        .bg(bg_col)
        .border_2()
        .border_dashed()
        .border_color(border_col)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .cursor_pointer()
        .hover(move |s| s.border_color(dropzone_border).bg(dropzone_bg))
        .drag_over::<ExternalPaths>(move |style, _, _, _| {
            style.border_color(dropzone_border).bg(dropzone_bg)
        })
        .on_click(cx.listener(|this, _, _window, cx| {
            this.open_archive_picker(cx);
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(icon(IconName::FileArchive, 18.0, theme.brand_amber))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .child("拖入压缩包浏览，或拖入文件/文件夹快速压缩"),
                ),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_muted)
                .child("支持 7z · ZIP · RAR · TAR · GZ · BZ2 · XZ · ZST · ISO"),
        )
        .into_any_element()
}

fn render_recent_archives(
    app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let recents = &app.preferences.recent_archives;

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_secondary)
                                .child("最近打开"),
                        )
                        .children((!recents.is_empty()).then(|| {
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(999.0))
                                .bg(theme.bg_card)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .text_size(px(10.0))
                                .font_family(MONO_FONT)
                                .text_color(theme.text_muted)
                                .child(format!("{}", recents.len()))
                        })),
                )
                .children((!recents.is_empty()).then(|| {
                    div()
                        .id("home-clear-recents")
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.semantic_danger))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.clear_recent_archives(cx);
                        }))
                        .child("清空记录")
                })),
        )
        .child(if recents.is_empty() {
            div()
                .w_full()
                .py(px(24.0))
                .rounded(px(10.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child("暂无最近打开的压缩包")
                .into_any_element()
        } else {
            div()
                .w_full()
                .rounded(px(10.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .overflow_hidden()
                .flex()
                .flex_col()
                .children(recents.iter().enumerate().map(|(idx, item)| {
                    let exists = item.exists();
                    let path_open = item.path.clone();
                    let path_extract = item.path.clone();
                    let path_reveal = item.path.clone();
                    let path_remove = item.path.clone();
                    let file_name = item.file_name();
                    let parent_display = item.parent_display();
                    let size_text = format_bytes(item.size_bytes);
                    let time_text = format_relative_time(item.opened_at_unix);

                    let mut row = div()
                        .id(SharedString::from(format!("recent-row-{idx}")))
                        .h(px(46.0))
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.open_archive_path(path_open.clone(), None, cx);
                        }));

                    if idx > 0 {
                        row = row.border_t_1().border_color(theme.border_subtle);
                    }
                    if !exists {
                        row = row.opacity(0.62);
                    }

                    row.child(
                        div()
                            .w(px(46.0))
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .child(render_format_badge(&item.format_label, theme)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.text_primary)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(file_name),
                                    )
                                    .children((!exists).then(|| {
                                        div()
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(theme.semantic_warning_subtle)
                                            .text_color(theme.semantic_warning)
                                            .text_size(px(10.0))
                                            .flex_shrink_0()
                                            .child("文件不存在")
                                    })),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_muted)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(parent_display),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(12.0))
                                    .text_color(theme.text_secondary)
                                    .child(size_text),
                            )
                            .child(
                                div()
                                    .w(px(74.0))
                                    .text_right()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_muted)
                                    .child(time_text),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(2.0))
                                    .children(exists.then(|| {
                                        div()
                                            .id(SharedString::from(format!("recent-extract-{idx}")))
                                            .size(px(24.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(theme.brand_amber_subtle))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.trigger_smart_extract_path(
                                                    path_extract.clone(),
                                                    cx,
                                                );
                                            }))
                                            .child(icon(
                                                IconName::SmartExtract,
                                                14.0,
                                                theme.brand_amber,
                                            ))
                                    }))
                                    .children(exists.then(|| {
                                        div()
                                            .id(SharedString::from(format!("recent-reveal-{idx}")))
                                            .size(px(24.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(theme.bg_active))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.reveal_in_finder(&path_reveal, cx);
                                            }))
                                            .child(icon(
                                                IconName::ExternalLink,
                                                13.0,
                                                theme.text_secondary,
                                            ))
                                    }))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("recent-remove-{idx}")))
                                            .size(px(24.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(theme.semantic_danger_subtle))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.remove_recent_archive(&path_remove, cx);
                                            }))
                                            .child(icon(IconName::Close, 12.0, theme.text_muted)),
                                    ),
                            ),
                    )
                }))
                .into_any_element()
        })
        .into_any_element()
}

fn render_footer(
    app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let has_engine_error = app.engine_error.is_some();
    let next_theme = cycle_theme_mode(app.preferences.theme_mode);
    let theme_label = app.preferences.theme_mode.label();

    div()
        .h(px(28.0))
        .w_full()
        .flex_shrink_0()
        .px(px(14.0))
        .bg(theme.bg_statusbar)
        .border_t_1()
        .border_color(theme.border_subtle)
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(11.0))
        .text_color(theme.text_muted)
        .child(if has_engine_error {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .size(px(7.0))
                        .rounded(px(999.0))
                        .bg(theme.semantic_danger),
                )
                .child(
                    div()
                        .text_color(theme.semantic_danger)
                        .child("压缩组件不可用"),
                )
        } else {
            div().child("MyZip")
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .id("home-footer-theme")
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.update_preferences(|p| p.theme_mode = next_theme, cx);
                        }))
                        .child(format!("主题：{theme_label}")),
                )
                .child(
                    div()
                        .id("home-footer-settings")
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.open_settings_dialog(cx);
                        }))
                        .child("偏好设置 (⌘,)"),
                ),
        )
        .into_any_element()
}

fn cycle_theme_mode(current: ThemeMode) -> ThemeMode {
    match current {
        ThemeMode::System => ThemeMode::Light,
        ThemeMode::Light => ThemeMode::Dark,
        ThemeMode::Dark => ThemeMode::System,
    }
}
