//! View module registry and shared macOS UI primitives for `ui-browser` and `ui-dialogs`.

// Owned by `ui-browser`
pub mod browser;
pub mod file_table;
pub mod home;
pub mod sidebar;
pub mod status_bar;
pub mod toolbar;

// Owned by `ui-dialogs`
pub mod compress_dialog;
pub mod conflict_dialog;
pub mod extract_dialog;
pub mod info_dialog;
pub mod password_dialog;
pub mod preview;
pub mod progress_sheet;
pub mod settings_dialog;

use gpui::{
    AnyElement, BoxShadow, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, div, img, point, px,
};

use crate::app::MyZipApp;
use crate::icons::{APP_ICON_PNG_PATH, IconName, icon};
use crate::state::{DeleteConfirmState, TextFieldId, ToastKind};
use crate::theme::{MONO_FONT, Theme};

/// Render a compact color-coded archive format pill badge (`7Z`, `ZIP`, `TAR.GZ`, etc.).
pub fn render_format_badge(label: &str, theme: &Theme) -> AnyElement {
    let (fg, bg) = theme.format_badge_colors(label);
    div()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .bg(bg)
        .text_color(fg)
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(14.0))
        .flex_shrink_0()
        .child(SharedString::from(label.to_ascii_uppercase()))
        .into_any_element()
}

/// Shared keyboard-editable macOS text input box wired into `MyZipApp`'s unified key handler.
#[allow(clippy::too_many_arguments)]
pub fn render_text_input(
    app: &MyZipApp,
    field: TextFieldId,
    placeholder: &str,
    masked: bool,
    monospace: bool,
    has_error: bool,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let raw_value = app.text_field_value(field);
    let focused = app.is_text_field_focused(field);
    let selected_all = app.is_text_field_selected_all(field);

    let display_text: String = if masked {
        "•".repeat(raw_value.chars().count())
    } else {
        raw_value.clone()
    };

    let border_color = if has_error {
        theme.semantic_danger
    } else if focused {
        theme.border_focus
    } else {
        theme.border_strong
    };

    let id = SharedString::from(format!("text-input-{field:?}"));
    let mut box_el = div()
        .id(id)
        .flex_1()
        .h(px(30.0))
        .px(px(9.0))
        .rounded(px(6.0))
        .bg(theme.bg_input)
        .border_1()
        .border_color(border_color)
        .flex()
        .items_center()
        .overflow_hidden()
        .cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _window, cx| {
                this.focus_text_field(field, cx);
                cx.stop_propagation();
            }),
        );

    if monospace {
        box_el = box_el.font_family(MONO_FONT).text_size(px(12.0));
    } else {
        box_el = box_el.text_size(px(13.0));
    }

    if display_text.is_empty() {
        box_el = box_el
            .child(
                div()
                    .flex()
                    .items_center()
                    .children(focused.then(|| {
                        div()
                            .w(px(1.5))
                            .h(px(14.0))
                            .mr(px(1.0))
                            .bg(theme.accent_primary)
                    }))
                    .child(
                        div()
                            .text_color(theme.text_muted)
                            .child(SharedString::from(placeholder.to_string())),
                    ),
            );
    } else if selected_all {
        box_el = box_el.child(
            div()
                .px(px(2.0))
                .rounded(px(3.0))
                .bg(theme.selection_row)
                .text_color(theme.text_on_accent)
                .child(SharedString::from(display_text)),
        );
    } else {
        box_el = box_el
            .text_color(theme.text_primary)
            .child(
                div()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(SharedString::from(display_text))
                    .children(focused.then(|| {
                        div()
                            .w(px(1.5))
                            .h(px(14.0))
                            .ml(px(1.0))
                            .bg(theme.accent_primary)
                    })),
            );
    }

    box_el.into_any_element()
}

/// Centered macOS modal backdrop + card shell with standard shadow and optional click-outside dismiss.
pub fn render_modal_backdrop(
    width_px: f32,
    dismiss_on_scrim: bool,
    theme: &Theme,
    content: impl IntoElement,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let shadow_color = if theme.is_dark {
        gpui::rgba(0x0000008C).into()
    } else {
        gpui::rgba(0x0F172A38).into()
    };

    let mut scrim = div()
        .id("modal-backdrop")
        .absolute()
        .inset_0()
        .bg(theme.bg_modal_scrim)
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0));

    if dismiss_on_scrim {
        scrim = scrim.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _window, cx| {
                this.dismiss_modal(cx);
            }),
        );
    }

    scrim
        .child(
            div()
                .id("modal-card")
                .w(px(width_px))
                .max_w_full()
                .max_h_full()
                .min_h_0()
                .flex()
                .flex_col()
                .rounded(px(12.0))
                .bg(theme.bg_modal)
                .border_1()
                .border_color(theme.border_strong)
                .shadow(vec![BoxShadow {
                    color: shadow_color,
                    offset: point(px(0.0), px(18.0)),
                    blur_radius: px(48.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(content),
        )
        .into_any_element()
}

/// Bottom-right Toast notification stack (`docs/bandizip-mac-spec.md` §4.4).
pub fn render_toast_stack(
    app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let shadow_color = if theme.is_dark {
        gpui::rgba(0x00000070).into()
    } else {
        gpui::rgba(0x0F172A29).into()
    };

    div()
        .absolute()
        .bottom(px(38.0))
        .right(px(16.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .children(app.toasts.iter().map(|toast| {
            let (icon_name, accent) = match toast.kind {
                ToastKind::Success => (IconName::CheckCircle, theme.semantic_success),
                ToastKind::Info => (IconName::Info, theme.accent_primary),
                ToastKind::Warning => (IconName::Warning, theme.semantic_warning),
                ToastKind::Error => (IconName::AlertCircle, theme.semantic_danger),
            };
            let toast_id = toast.id;
            let reveal_path = toast.reveal_path.clone();

            div()
                .id(SharedString::from(format!("toast-{toast_id}")))
                .max_w(px(380.0))
                .px(px(12.0))
                .py(px(10.0))
                .rounded(px(8.0))
                .bg(theme.bg_modal)
                .border_1()
                .border_color(theme.border_strong)
                .shadow(vec![BoxShadow {
                    color: shadow_color,
                    offset: point(px(0.0), px(8.0)),
                    blur_radius: px(24.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(icon(icon_name, 16.0, accent))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.0))
                        .text_color(theme.text_primary)
                        .child(SharedString::from(toast.message.clone())),
                )
                .children(reveal_path.map(|path| {
                    div()
                        .id(SharedString::from(format!("toast-reveal-{toast_id}")))
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .bg(theme.accent_primary_subtle)
                        .text_color(theme.accent_primary)
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.85))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.reveal_in_finder(&path, cx);
                        }))
                        .child("在访达中显示")
                }))
                .child(
                    div()
                        .id(SharedString::from(format!("toast-close-{toast_id}")))
                        .size(px(20.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.dismiss_toast(toast_id, cx);
                        }))
                        .child(icon(IconName::Close, 12.0, theme.text_muted)),
                )
        }))
        .into_any_element()
}

/// Delete confirmation sheet (`docs/bandizip-mac-spec.md` §6.2).
pub fn render_delete_confirm_dialog(
    _app: &MyZipApp,
    state: &DeleteConfirmState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let count = state.entry_paths.len();
    let content = div()
        .flex()
        .flex_col()
        .p(px(20.0))
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .size(px(36.0))
                        .rounded(px(18.0))
                        .bg(theme.semantic_danger_subtle)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(IconName::Delete, 18.0, theme.semantic_danger)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child(format!("确定从压缩包中删除这 {count} 个项目吗？")),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_secondary)
                                .child("删除操作会直接修改原压缩包文件，且无法撤销。"),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .pt(px(4.0))
                .child(
                    div()
                        .id("delete-cancel-btn")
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
                        .id("delete-confirm-btn")
                        .px(px(14.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.semantic_danger)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_on_accent)
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.confirm_delete_entries(cx);
                        }))
                        .child("确认删除"),
                ),
        );

    render_modal_backdrop(420.0, true, theme, content, cx)
}

/// Clean macOS "关于 MyZip" sheet.
pub fn render_about_dialog(
    _app: &MyZipApp,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let content = div()
        .flex()
        .flex_col()
        .items_center()
        .p(px(24.0))
        .gap(px(10.0))
        .child(img(APP_ICON_PNG_PATH).size(px(64.0)).rounded(px(14.0)))
        .child(
            div()
                .text_size(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child("MyZip"),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child("版本 0.1.0 · 原生 macOS 压缩包管理工具"),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_muted)
                .child("支持 7z · ZIP · RAR · TAR · GZ · BZ2 · XZ 等主流压缩格式"),
        )
        .child(
            div()
                .id("about-close-btn")
                .mt(px(8.0))
                .px(px(20.0))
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
                .child("好"),
        );

    render_modal_backdrop(360.0, true, theme, content, cx)
}
