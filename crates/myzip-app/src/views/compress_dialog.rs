use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use myzip_core::{ArchiveFormat, CompressionLevel};

use crate::app::MyZipApp;
use crate::icons::{FileIconKind, IconName, file_icon, icon};
use crate::state::{
    ActiveModal, CompressDialogState, SplitVolumePreset, TextFieldId, estimate_source_size,
    format_bytes, shorten_home_path,
};
use crate::theme::{MONO_FONT, Theme};

/// Bandizip New Archive / Compress Modal (`docs/bandizip-mac-spec.md` §4.3.2).
pub fn render(
    app: &MyZipApp,
    dialog: &CompressDialogState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let format_label = dialog.format.display_name().to_string();
    let is_tar = dialog.format == ArchiveFormat::Tar;
    let is_7z = dialog.format == ArchiveFormat::SevenZ;
    let supports_enc = dialog.format.supports_encryption();
    let supports_mhe = dialog.format.supports_header_encryption();
    let pw_mismatch = dialog.passwords_mismatch();
    let can_submit = !dialog.sources.is_empty() && !pw_mismatch;

    let (file_bytes_sum, folder_count) = dialog.sources.iter().fold((0u64, 0usize), |(b, f), p| {
        if p.is_dir() {
            (b, f + 1)
        } else {
            (b + estimate_source_size(p).unwrap_or(0), f)
        }
    });
    let source_summary = if dialog.sources.is_empty() {
        "待压缩项目（未添加）".to_string()
    } else if folder_count > 0 && file_bytes_sum > 0 {
        format!(
            "待压缩项目（{} 项 · 含 {} 个文件夹 · 文件 {}）",
            dialog.sources.len(),
            folder_count,
            format_bytes(file_bytes_sum)
        )
    } else if folder_count > 0 {
        format!("待压缩项目（{} 个文件夹）", dialog.sources.len())
    } else {
        format!(
            "待压缩项目（{} 项 · 共 {}）",
            dialog.sources.len(),
            format_bytes(file_bytes_sum)
        )
    };

    let output_preview = shorten_home_path(&dialog.resolved_output_path());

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
                .py(px(13.0))
                .border_b_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .size(px(30.0))
                                .rounded(px(8.0))
                                .bg(theme.accent_primary_subtle)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(IconName::NewArchive, 17.0, theme.accent_primary)),
                        )
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child("新建压缩包"),
                        )
                        .child(super::render_format_badge(&format_label, theme)),
                )
                .child(
                    div()
                        .id("compress-modal-close")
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
        // Scrollable body
        .child(
            div()
                .id("compress-modal-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(20.0))
                .py(px(14.0))
                .flex()
                .flex_col()
                .gap(px(13.0))
                // 1. Source files/folders section
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_secondary)
                                        .child(SharedString::from(source_summary)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .child(toolbar_mini_btn(
                                            "compress-add-files",
                                            IconName::Add,
                                            "添加文件",
                                            true,
                                            theme,
                                            cx.listener(|this, _, _window, cx| {
                                                this.compress_add_files(cx);
                                            }),
                                        ))
                                        .child(toolbar_mini_btn(
                                            "compress-add-folders",
                                            IconName::FolderOpen,
                                            "添加文件夹",
                                            true,
                                            theme,
                                            cx.listener(|this, _, _window, cx| {
                                                this.compress_add_folders(cx);
                                            }),
                                        ))
                                        .child(toolbar_mini_btn(
                                            "compress-clear-sources",
                                            IconName::Delete,
                                            "清空",
                                            !dialog.sources.is_empty(),
                                            theme,
                                            cx.listener(|this, _, _window, cx| {
                                                this.compress_clear_sources(cx);
                                            }),
                                        )),
                                ),
                        )
                        .child(render_source_list(dialog, theme, cx)),
                )
                // 2. Output path & filename
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(section_label("输出位置与文件名", theme))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .w(px(180.0))
                                        .flex()
                                        .child(super::render_text_input(
                                            app,
                                            TextFieldId::CompressOutputName,
                                            "Archive.7z",
                                            false,
                                            true,
                                            false,
                                            theme,
                                            cx,
                                        )),
                                )
                                .child(super::render_text_input(
                                    app,
                                    TextFieldId::CompressOutputDir,
                                    "选择保存目录…",
                                    false,
                                    true,
                                    false,
                                    theme,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .id("compress-pick-dir-btn")
                                        .h(px(30.0))
                                        .px(px(10.0))
                                        .rounded(px(6.0))
                                        .bg(theme.bg_card)
                                        .border_1()
                                        .border_color(theme.border_strong)
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_primary)
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_click(cx.listener(|this, _, _window, cx| {
                                            this.compress_pick_output_dir(cx);
                                        }))
                                        .child("选择位置"),
                                ),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.0))
                                .font_family(MONO_FONT)
                                .text_color(theme.text_muted)
                                .child(SharedString::from(format!("将输出至：{output_preview}"))),
                        ),
                )
                // 3. Format selector pills
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(section_label("压缩格式", theme))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(ArchiveFormat::writable_formats().iter().map(|fmt| {
                                    let active = &dialog.format == fmt;
                                    let fmt_clone = fmt.clone();
                                    let is_amber = *fmt == ArchiveFormat::SevenZ;
                                    let active_bg = if is_amber {
                                        theme.brand_amber
                                    } else {
                                        theme.accent_primary
                                    };
                                    div()
                                        .id(SharedString::from(format!(
                                            "compress-fmt-{}",
                                            fmt.extension()
                                        )))
                                        .px(px(11.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(if active { active_bg } else { theme.bg_card })
                                        .border_1()
                                        .border_color(if active {
                                            active_bg
                                        } else {
                                            theme.border_strong
                                        })
                                        .text_size(px(12.0))
                                        .font_family(MONO_FONT)
                                        .font_weight(if active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(if active {
                                            theme.text_on_accent
                                        } else {
                                            theme.text_primary
                                        })
                                        .cursor_pointer()
                                        .hover(|s| if active { s } else { s.bg(theme.bg_hover) })
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.compress_set_format(fmt_clone.clone(), cx);
                                        }))
                                        .child(SharedString::from(fmt.extension().to_string()))
                                })),
                        ),
                )
                // 4. Compression level selector
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(section_label("压缩级别", theme))
                                .children(is_tar.then(|| {
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(theme.text_muted)
                                        .child("TAR 仅打包不压缩")
                                })),
                        )
                        .child(render_level_selector(dialog.level, is_tar, theme, cx)),
                )
                // 5. Encryption section
                .child(render_encryption_section(
                    app,
                    dialog,
                    supports_enc,
                    supports_mhe,
                    pw_mismatch,
                    theme,
                    cx,
                ))
                // 6. Split volume selector
                .child(render_split_section(app, dialog, theme, cx))
                // 7. Options checkboxes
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
                        .child(render_checkbox(
                            "compress-exclude-junk",
                            dialog.exclude_macos_junk,
                            true,
                            "排除 .DS_Store 与 __MACOSX",
                            None,
                            theme,
                            cx.listener(|this, _, _window, cx| {
                                if let Some(ActiveModal::Compress(ref mut d)) = this.modal {
                                    d.exclude_macos_junk = !d.exclude_macos_junk;
                                    cx.notify();
                                }
                            }),
                        ))
                        .child(render_checkbox(
                            "compress-solid",
                            dialog.solid && is_7z,
                            is_7z,
                            "固实压缩",
                            if is_7z {
                                Some("提升多小文件压缩比")
                            } else {
                                Some("仅 7Z 格式支持")
                            },
                            theme,
                            cx.listener(|this, _, _window, cx| {
                                if let Some(ActiveModal::Compress(ref mut d)) = this.modal
                                    && d.format == ArchiveFormat::SevenZ
                                {
                                    d.solid = !d.solid;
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
                        .id("compress-cancel-btn")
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
                        .id("compress-submit-btn")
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
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon(
                            IconName::NewArchive,
                            14.0,
                            if can_submit {
                                theme.text_on_accent
                            } else {
                                theme.text_disabled
                            },
                        ))
                        .child("开始压缩");
                    if can_submit {
                        btn = btn
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.accent_primary_hover))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.submit_compress_dialog(cx);
                            }));
                    }
                    btn
                }),
        );

    super::render_modal_backdrop(560.0, true, theme, content, cx)
}

fn section_label(label: &'static str, theme: &Theme) -> AnyElement {
    div()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_secondary)
        .child(label)
        .into_any_element()
}

fn toolbar_mini_btn(
    id: &'static str,
    icon_name: IconName,
    label: &'static str,
    enabled: bool,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let fg = if enabled {
        theme.text_primary
    } else {
        theme.text_disabled
    };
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
        .flex()
        .items_center()
        .gap(px(4.0))
        .text_size(px(11.5))
        .text_color(fg)
        .child(icon(icon_name, 12.0, fg))
        .child(label);
    if enabled {
        el = el
            .cursor_pointer()
            .hover(|s| s.bg(theme.bg_hover))
            .on_click(on_click);
    }
    el.into_any_element()
}

fn render_source_list(
    dialog: &CompressDialogState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    if dialog.sources.is_empty() {
        return div()
            .h(px(108.0))
            .rounded(px(8.0))
            .bg(theme.bg_card)
            .border_1()
            .border_dashed()
            .border_color(theme.border_strong)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .child(icon(IconName::Add, 18.0, theme.text_muted))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.text_muted)
                    .child("点击上方按钮添加，或直接将文件 / 文件夹拖入此处"),
            )
            .into_any_element();
    }

    div()
        .id("compress-sources-scroll")
        .h(px(116.0))
        .overflow_y_scroll()
        .rounded(px(8.0))
        .bg(theme.bg_input)
        .border_1()
        .border_color(theme.border_subtle)
        .p(px(4.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .children(dialog.sources.iter().enumerate().map(|(idx, path)| {
            let is_dir = path.is_dir();
            let ext = path.extension().and_then(|s| s.to_str());
            let kind = FileIconKind::from_entry(is_dir, false, ext);
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("item")
                .to_string();
            let parent = path
                .parent()
                .map(shorten_home_path)
                .unwrap_or_default();
            let size_label = if is_dir {
                "文件夹".to_string()
            } else {
                estimate_source_size(path)
                    .map(format_bytes)
                    .unwrap_or_else(|| "—".to_string())
            };

            div()
                .id(SharedString::from(format!("compress-source-row-{idx}")))
                .h(px(27.0))
                .px(px(8.0))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .gap(px(7.0))
                .hover(|s| s.bg(theme.bg_hover))
                .child(file_icon(kind, 14.0, theme))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .child(SharedString::from(name)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.0))
                        .font_family(MONO_FONT)
                        .text_color(theme.text_muted)
                        .child(SharedString::from(parent)),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.0))
                        .font_family(MONO_FONT)
                        .text_color(theme.text_secondary)
                        .child(SharedString::from(size_label)),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("compress-remove-{idx}")))
                        .size(px(20.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.semantic_danger_subtle))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.compress_remove_source(idx, cx);
                        }))
                        .child(icon(IconName::Close, 11.0, theme.text_muted)),
                )
        }))
        .into_any_element()
}

fn render_level_selector(
    current: CompressionLevel,
    disabled: bool,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let labels = [
        (CompressionLevel::Store, "0 存储"),
        (CompressionLevel::Fastest, "1 最快"),
        (CompressionLevel::Fast, "3 快速"),
        (CompressionLevel::Normal, "5 标准"),
        (CompressionLevel::Maximum, "7 最大"),
        (CompressionLevel::Ultra, "9 极限"),
    ];

    let mut row = div()
        .p(px(3.0))
        .rounded(px(7.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .flex()
        .gap(px(3.0));

    if disabled {
        row = row.opacity(0.5);
    }

    row.children(labels.into_iter().map(|(lvl, label)| {
        let active = !disabled && current == lvl;
        let mut el = div()
            .id(SharedString::from(format!("compress-lvl-{}", lvl.as_mx())))
            .flex_1()
            .py(px(5.0))
            .px(px(4.0))
            .rounded(px(5.0))
            .bg(if active {
                theme.accent_primary
            } else {
                theme.transparent()
            })
            .text_size(px(11.5))
            .font_weight(if active {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(if active {
                theme.text_on_accent
            } else if disabled {
                theme.text_disabled
            } else {
                theme.text_primary
            })
            .flex()
            .items_center()
            .justify_center()
            .child(label);
        if !disabled {
            el = el
                .cursor_pointer()
                .hover(|s| if active { s } else { s.bg(theme.bg_hover) })
                .on_click(cx.listener(move |this, _, _window, cx| {
                    if let Some(ActiveModal::Compress(ref mut d)) = this.modal {
                        d.level = lvl;
                        cx.notify();
                    }
                }));
        }
        el
    }))
    .into_any_element()
}

fn render_encryption_section(
    app: &MyZipApp,
    dialog: &CompressDialogState,
    supports_enc: bool,
    supports_mhe: bool,
    pw_mismatch: bool,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    div()
        .p(px(12.0))
        .rounded(px(8.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(9.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon(
                            IconName::Lock,
                            13.0,
                            if supports_enc {
                                theme.icon_lock
                            } else {
                                theme.text_disabled
                            },
                        ))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if supports_enc {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .child("安全加密（可选）"),
                        ),
                )
                .child(if supports_enc {
                    div()
                        .px(px(6.0))
                        .py(px(1.5))
                        .rounded(px(4.0))
                        .bg(theme.brand_amber_subtle)
                        .text_color(theme.brand_amber)
                        .text_size(px(10.5))
                        .font_family(MONO_FONT)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("AES-256")
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child("当前格式不支持密码加密（请切换为 7Z 或 ZIP）")
                        .into_any_element()
                }),
        )
        .children(supports_enc.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(super::render_text_input(
                            app,
                            TextFieldId::CompressPassword,
                            "留空则不加密…",
                            !dialog.show_password,
                            false,
                            false,
                            theme,
                            cx,
                        ))
                        .child(super::render_text_input(
                            app,
                            TextFieldId::CompressPasswordConfirm,
                            "确认密码…",
                            !dialog.show_password,
                            false,
                            pw_mismatch,
                            theme,
                            cx,
                        ))
                        .child(
                            div()
                                .id("compress-toggle-pw")
                                .size(px(30.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_modal)
                                .border_1()
                                .border_color(theme.border_strong)
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    if let Some(ActiveModal::Compress(ref mut d)) = this.modal {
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
                .children(pw_mismatch.then(|| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.5))
                        .text_color(theme.semantic_danger)
                        .child(icon(IconName::AlertCircle, 12.0, theme.semantic_danger))
                        .child("两次输入的密码不一致")
                }))
                .child(render_checkbox(
                    "compress-encrypt-headers",
                    dialog.encrypt_headers && supports_mhe,
                    supports_mhe,
                    "加密文件名 (-mhe=on)",
                    if supports_mhe {
                        Some("未输入密码无法查看文件列表")
                    } else {
                        Some("仅 7Z 格式支持加密文件名")
                    },
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        if let Some(ActiveModal::Compress(ref mut d)) = this.modal
                            && d.format.supports_header_encryption()
                        {
                            d.encrypt_headers = !d.encrypt_headers;
                            cx.notify();
                        }
                    }),
                ))
        }))
        .into_any_element()
}

fn render_split_section(
    app: &MyZipApp,
    dialog: &CompressDialogState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(section_label("分卷压缩", theme))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(5.0))
                .children(SplitVolumePreset::all().iter().copied().map(|preset| {
                    let active = dialog.split_preset == preset;
                    div()
                        .id(SharedString::from(format!("compress-split-{preset:?}")))
                        .px(px(10.0))
                        .py(px(4.5))
                        .rounded(px(6.0))
                        .bg(if active {
                            theme.accent_primary
                        } else {
                            theme.bg_card
                        })
                        .border_1()
                        .border_color(if active {
                            theme.accent_primary
                        } else {
                            theme.border_strong
                        })
                        .text_size(px(11.5))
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
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            if let Some(ActiveModal::Compress(ref mut d)) = this.modal {
                                d.split_preset = preset;
                                if preset == SplitVolumePreset::Custom {
                                    this.active_text_field =
                                        Some(TextFieldId::CompressCustomSplit);
                                }
                                cx.notify();
                            }
                        }))
                        .child(preset.label())
                })),
        )
        .children(
            (dialog.split_preset == SplitVolumePreset::Custom).then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(super::render_text_input(
                        app,
                        TextFieldId::CompressCustomSplit,
                        "例如 50m、200m 或 2g…",
                        false,
                        true,
                        false,
                        theme,
                        cx,
                    ))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_muted)
                            .flex_shrink_0()
                            .child("支持单位 (k/m/g)"),
                    )
            }),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_checkbox(
    id: &'static str,
    checked: bool,
    enabled: bool,
    label: &'static str,
    hint: Option<&'static str>,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let mut row = div().id(id).flex().items_center().gap(px(8.0));
    if enabled {
        row = row.cursor_pointer().on_click(on_click);
    } else {
        row = row.opacity(0.55);
    }

    row.child(
        div()
            .size(px(15.0))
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
            .children(checked.then(|| icon(IconName::CheckCircle, 10.0, theme.text_on_accent))),
    )
    .child(
        div()
            .text_size(px(12.0))
            .text_color(if enabled {
                theme.text_primary
            } else {
                theme.text_muted
            })
            .child(label),
    )
    .children(hint.map(|h| {
        div()
            .text_size(px(11.0))
            .text_color(theme.text_muted)
            .child(format!("· {h}"))
    }))
    .into_any_element()
}

