use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::app::MyZipApp;
use crate::icons::{IconName, icon};
use crate::state::{ActiveModal, PasswordDialogState, TextFieldId};
use crate::theme::Theme;

/// Encrypted Archive / Header Password Modal (`docs/bandizip-mac-spec.md` §4.3.3).
pub fn render(
    app: &MyZipApp,
    dialog: &PasswordDialogState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let has_error = dialog.error_message.is_some();
    let can_submit = !dialog.password.is_empty();

    let content = div()
        .flex()
        .flex_col()
        // Header with amber lock
        .child(
            div()
                .px(px(20.0))
                .pt(px(20.0))
                .pb(px(14.0))
                .flex()
                .items_start()
                .gap(px(12.0))
                .child(
                    div()
                        .size(px(38.0))
                        .rounded(px(19.0))
                        .bg(theme.brand_amber_subtle)
                        .border_1()
                        .border_color(theme.brand_amber)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(icon(IconName::Lock, 18.0, theme.brand_amber)),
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
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child("需要输入密码"),
                                )
                                .child(
                                    div()
                                        .id("password-modal-close")
                                        .size(px(24.0))
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_click(cx.listener(|this, _, _window, cx| {
                                            this.dismiss_modal(cx);
                                        }))
                                        .child(icon(IconName::Close, 13.0, theme.text_muted)),
                                ),
                        )
                        .child(
                            div()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(theme.bg_card)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .max_w_full()
                                .truncate()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(SharedString::from(dialog.archive_name.clone())),
                        )
                        .child(
                            div()
                                .pt(px(2.0))
                                .text_size(px(12.0))
                                .text_color(theme.text_secondary)
                                .child(SharedString::from(dialog.subtitle.clone())),
                        ),
                ),
        )
        // Body: password input + error banner + privacy copy
        .child(
            div()
                .px(px(20.0))
                .pb(px(16.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(super::render_text_input(
                            app,
                            TextFieldId::PasswordDialog,
                            "请输入压缩包密码…",
                            !dialog.show_password,
                            false,
                            has_error,
                            theme,
                            cx,
                        ))
                        .child(
                            div()
                                .id("password-toggle-visibility")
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
                                    if let Some(ActiveModal::Password(ref mut d)) = this.modal {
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
                .children(dialog.error_message.as_ref().map(|msg| {
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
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
                                .flex_1()
                                .text_size(px(12.0))
                                .text_color(theme.semantic_danger)
                                .child(SharedString::from(msg.clone())),
                        )
                }))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child("密码仅在当前会话内存中用于解密，不会被写入日志或磁盘。"),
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
                        .id("password-cancel-btn")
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
                .child({
                    let mut btn = div()
                        .id("password-submit-btn")
                        .px(px(16.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(if can_submit {
                            theme.accent_primary
                        } else {
                            theme.bg_card
                        })
                        .border_1()
                        .border_color(if can_submit {
                            theme.accent_primary
                        } else {
                            theme.border_subtle
                        })
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if can_submit {
                            theme.text_on_accent
                        } else {
                            theme.text_disabled
                        })
                        .child("解锁");
                    if can_submit {
                        btn = btn
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.accent_primary_hover))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.submit_password_dialog(cx);
                            }));
                    }
                    btn
                }),
        );

    super::render_modal_backdrop(420.0, true, theme, content, cx)
}
