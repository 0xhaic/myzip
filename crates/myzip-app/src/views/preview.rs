use std::fs::File;
use std::io::Read;
use std::path::Path;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px,
};
use myzip_core::{PreviewResult, TreeNode};

use crate::app::MyZipApp;
use crate::icons::{FileIconKind, IconName, file_icon, icon, is_previewable_image};
use crate::state::{OpenArchiveState, PreviewPaneState, format_bytes, format_ratio};
use crate::theme::{MONO_FONT, Theme, layout};

/// Maximum text lines rendered directly in the Quick Preview viewport to keep layout snappy.
const MAX_RENDERED_TEXT_LINES: usize = 400;

/// Bandizip Quick Preview right drawer (`docs/bandizip-mac-spec.md` §4.2.E).
pub fn render(
    _app: &MyZipApp,
    archive: &OpenArchiveState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let inner = match &archive.preview_state {
        PreviewPaneState::Idle => render_idle(theme, cx),
        PreviewPaneState::Loading { entry_path } => render_loading(entry_path, theme, cx),
        PreviewPaneState::Directory { node } => render_directory(node, theme, cx),
        PreviewPaneState::Encrypted { entry_path, node } => {
            render_encrypted(entry_path, node, theme, cx)
        }
        PreviewPaneState::Loaded { node, preview } => render_loaded(node, preview, theme, cx),
        PreviewPaneState::TooLargeOrBinary { node, reason } => {
            render_too_large_or_binary(node, reason, theme, cx)
        }
        PreviewPaneState::Error {
            entry_path,
            message,
        } => render_error(entry_path, message, theme, cx),
    };

    div()
        .id("quick-preview-drawer")
        .w(px(layout::PREVIEW_DEFAULT_WIDTH))
        .flex_shrink_0()
        .h_full()
        .bg(theme.bg_preview)
        .border_l_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(inner)
        .into_any_element()
}

fn render_header(
    icon_el: AnyElement,
    title: String,
    subtitle: Option<String>,
    is_encrypted: bool,
    extract_path: Option<String>,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    div()
        .flex_shrink_0()
        .px(px(12.0))
        .py(px(10.0))
        .border_b_1()
        .border_color(theme.border_subtle)
        .bg(theme.bg_toolbar)
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(icon_el)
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
                        .gap(px(5.0))
                        .min_w_0()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child(SharedString::from(title)),
                        )
                        .children(
                            is_encrypted.then(|| icon(IconName::Lock, 12.0, theme.icon_lock)),
                        ),
                )
                .children(subtitle.map(|sub| {
                    div()
                        .truncate()
                        .text_size(px(11.0))
                        .font_family(MONO_FONT)
                        .text_color(theme.text_muted)
                        .child(SharedString::from(sub))
                })),
        )
        .children(extract_path.map(|path| {
            div()
                .id("preview-header-extract-btn")
                .px(px(7.0))
                .py(px(4.0))
                .rounded(px(5.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_strong)
                .flex()
                .items_center()
                .gap(px(4.0))
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .on_click(cx.listener(move |this, _, _window, cx| {
                    this.extract_single_entry_to_picker(path.clone(), cx);
                }))
                .child(icon(IconName::Extract, 12.0, theme.text_secondary))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .child("解压"),
                )
        }))
        .child(
            div()
                .id("preview-close-btn")
                .size(px(24.0))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.toggle_preview(cx);
                }))
                .child(icon(IconName::Close, 14.0, theme.text_muted)),
        )
        .into_any_element()
}

fn render_footer(
    entry_path: String,
    meta_text: String,
    button_label: &'static str,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    div()
        .flex_shrink_0()
        .h(px(44.0))
        .px(px(12.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .bg(theme.bg_toolbar)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(11.0))
                .font_family(MONO_FONT)
                .text_color(theme.text_muted)
                .child(SharedString::from(meta_text)),
        )
        .child(
            div()
                .id("preview-footer-extract-btn")
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(theme.accent_primary)
                .text_color(theme.text_on_accent)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .flex()
                .items_center()
                .gap(px(5.0))
                .flex_shrink_0()
                .cursor_pointer()
                .hover(|s| s.bg(theme.accent_primary_hover))
                .on_click(cx.listener(move |this, _, _window, cx| {
                    this.extract_single_entry_to_picker(entry_path.clone(), cx);
                }))
                .child(icon(IconName::Extract, 13.0, theme.text_on_accent))
                .child(button_label),
        )
        .into_any_element()
}

fn node_subtitle(node: &TreeNode) -> String {
    let size = format_bytes(node.total_size);
    match node.modified() {
        Some(m) if !m.is_empty() => format!("{size} · {m}"),
        _ => size,
    }
}

fn render_idle(theme: &Theme, cx: &mut Context<MyZipApp>) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(render_header(
            icon(IconName::Preview, 16.0, theme.text_secondary).into_any_element(),
            "快速预览".to_string(),
            None,
            false,
            None,
            theme,
            cx,
        ))
        .child(
            div()
                .flex_1()
                .p(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(
                    div()
                        .size(px(44.0))
                        .rounded(px(12.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(IconName::Preview, 22.0, theme.text_muted)),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_secondary)
                        .child("未选择预览项目"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.text_muted)
                        .child("选择一个文件，按空格键快速预览"),
                ),
        )
        .into_any_element()
}

fn render_loading(entry_path: &str, theme: &Theme, cx: &mut Context<MyZipApp>) -> AnyElement {
    let file_name = entry_path
        .rsplit('/')
        .next()
        .unwrap_or(entry_path)
        .to_string();
    let ext = Path::new(&file_name).extension().and_then(|e| e.to_str());
    let kind = FileIconKind::from_entry(false, false, ext);

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(render_header(
            file_icon(kind, 16.0, theme).into_any_element(),
            file_name,
            Some("正在加载预览…".to_string()),
            false,
            None,
            theme,
            cx,
        ))
        .child(
            div()
                .flex_1()
                .p(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .child(
                    div()
                        .size(px(44.0))
                        .rounded(px(22.0))
                        .bg(theme.accent_primary_subtle)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(IconName::Preview, 20.0, theme.accent_primary)),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .child("正在提取临时预览内容…"),
                )
                .child(
                    div()
                        .max_w(px(260.0))
                        .truncate()
                        .text_size(px(11.0))
                        .font_family(MONO_FONT)
                        .text_color(theme.text_muted)
                        .child(SharedString::from(entry_path.to_string())),
                ),
        )
        .into_any_element()
}

fn render_directory(node: &TreeNode, theme: &Theme, cx: &mut Context<MyZipApp>) -> AnyElement {
    let subtitle = format!("{} 个文件 · {} 个子文件夹", node.file_count, node.folder_count);
    let summary = format!("文件夹 · {}", format_bytes(node.total_size));

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(render_header(
            file_icon(FileIconKind::Folder, 18.0, theme).into_any_element(),
            node.name.clone(),
            Some(subtitle),
            false,
            Some(node.path.clone()),
            theme,
            cx,
        ))
        .child(
            div()
                .id("preview-dir-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .p(px(18.0))
                        .rounded(px(8.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.0))
                        .child(file_icon(FileIconKind::FolderOpen, 36.0, theme))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child(SharedString::from(node.name.clone())),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_secondary)
                                .child(format!(
                                    "共含 {} 个文件，{} 个子文件夹",
                                    node.file_count, node.folder_count
                                )),
                        ),
                )
                .child(render_metadata_card(
                    &[
                        ("原始总大小", format_bytes(node.total_size)),
                        (
                            "压缩后大小",
                            if node.total_packed_size > 0 {
                                format_bytes(node.total_packed_size)
                            } else {
                                "—".to_string()
                            },
                        ),
                        ("压缩率", format_ratio(node.compression_ratio())),
                        ("内部路径", node.path.clone()),
                    ],
                    theme,
                )),
        )
        .child(render_footer(
            node.path.clone(),
            summary,
            "解压此文件夹…",
            theme,
            cx,
        ))
        .into_any_element()
}

fn render_encrypted(
    entry_path: &str,
    node: &TreeNode,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let kind = FileIconKind::from_entry(node.is_dir, node.is_symlink(), node.extension());
    let unlock_path = entry_path.to_string();

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(render_header(
            file_icon(kind, 16.0, theme).into_any_element(),
            node.name.clone(),
            Some(node_subtitle(node)),
            true,
            Some(node.path.clone()),
            theme,
            cx,
        ))
        .child(
            div()
                .id("preview-encrypted-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .p(px(16.0))
                        .rounded(px(8.0))
                        .bg(theme.brand_amber_subtle)
                        .border_1()
                        .border_color(theme.brand_amber)
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .size(px(40.0))
                                .rounded(px(20.0))
                                .bg(theme.bg_modal)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(IconName::Lock, 20.0, theme.brand_amber)),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child("该文件已加密"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_secondary)
                                .child("输入密码解锁后即可直接预览文件内容"),
                        )
                        .child(
                            div()
                                .id("preview-unlock-btn")
                                .mt(px(2.0))
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.brand_amber)
                                .text_color(theme.text_on_accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.brand_amber_hover))
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    this.prompt_password_for_preview(unlock_path.clone(), cx);
                                }))
                                .child("输入密码以预览"),
                        ),
                )
                .child(render_node_metadata_card(node, theme)),
        )
        .child(render_footer(
            node.path.clone(),
            format!("已加密 · {}", format_bytes(node.total_size)),
            "解压此文件",
            theme,
            cx,
        ))
        .into_any_element()
}

fn render_loaded(
    node: &TreeNode,
    preview: &PreviewResult,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let kind = FileIconKind::from_entry(node.is_dir, node.is_symlink(), node.extension());
    let is_image = is_previewable_image(node.extension()) && preview.temp_file.exists();

    let (body, footer_meta) = if is_image {
        let dims = probe_image_dimensions(&preview.temp_file);
        let ext_label = node
            .extension()
            .unwrap_or("IMG")
            .trim_start_matches('.')
            .to_ascii_uppercase();
        let dim_caption = match dims {
            Some((w, h)) => format!("{ext_label} · {w} × {h} px · {}", format_bytes(preview.size)),
            None => format!("{ext_label} · {}", format_bytes(preview.size)),
        };

        let body = div()
            .id("preview-image-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .min_h(px(180.0))
                    .p(px(12.0))
                    .rounded(px(8.0))
                    .bg(theme.bg_card)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(
                        img(preview.temp_file.clone())
                            .max_w_full()
                            .max_h(px(280.0))
                            .object_fit(ObjectFit::Contain)
                            .rounded(px(4.0)),
                    ),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_card)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_muted)
                            .child("图像规格"),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_family(MONO_FONT)
                            .text_color(theme.text_primary)
                            .child(SharedString::from(dim_caption.clone())),
                    ),
            )
            .child(render_node_metadata_card(node, theme))
            .into_any_element();

        (body, dim_caption)
    } else if preview.is_text {
        let text = preview.text_preview.as_deref().unwrap_or("");
        let all_lines: Vec<&str> = text.lines().collect();
        let total_lines = all_lines.len();
        let line_capped = total_lines > MAX_RENDERED_TEXT_LINES;
        let visible_lines = &all_lines[..total_lines.min(MAX_RENDERED_TEXT_LINES)];
        let copy_text = text.to_string();

        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .bg(theme.bg_card)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(theme.accent_primary_subtle)
                                    .text_color(theme.accent_primary)
                                    .text_size(px(10.0))
                                    .font_family(MONO_FONT)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(format!("{} 行", total_lines.max(1))),
                            )
                            .children((preview.truncated || line_capped).then(|| {
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(theme.semantic_warning_subtle)
                                    .text_color(theme.semantic_warning)
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(if preview.truncated {
                                        "已截断 · 前 256 KB"
                                    } else {
                                        "已折叠 · 前 400 行"
                                    })
                            })),
                    )
                    .child(
                        div()
                            .id("preview-copy-text-btn")
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(theme.bg_modal)
                            .border_1()
                            .border_color(theme.border_strong)
                            .text_size(px(11.0))
                            .text_color(theme.text_primary)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.bg_hover))
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.copy_to_clipboard(
                                    copy_text.clone(),
                                    "已复制预览文本到剪贴板",
                                    cx,
                                );
                            }))
                            .child("复制内容"),
                    ),
            )
            .child(
                div()
                    .id("preview-text-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .bg(theme.bg_content)
                    .p(px(10.0))
                    .font_family(MONO_FONT)
                    .text_size(px(11.5))
                    .line_height(px(17.0))
                    .child(if visible_lines.is_empty() {
                        div()
                            .text_color(theme.text_muted)
                            .child("（空文本文件）")
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .children(visible_lines.iter().enumerate().map(|(idx, line)| {
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .w(px(28.0))
                                            .flex_shrink_0()
                                            .text_right()
                                            .text_size(px(10.5))
                                            .text_color(theme.text_muted)
                                            .child(format!("{}", idx + 1)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_color(theme.text_primary)
                                            .child(SharedString::from((*line).to_string())),
                                    )
                            }))
                            .children((preview.truncated || line_capped).then(|| {
                                div()
                                    .mt(px(10.0))
                                    .px(px(8.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(theme.semantic_warning_subtle)
                                    .text_size(px(11.0))
                                    .text_color(theme.semantic_warning)
                                    .child("内容过长已截断，点击下方「解压此文件」可查看完整文档。")
                            }))
                            .into_any_element()
                    }),
            )
            .into_any_element();

        let footer_meta = format!("UTF-8 · {}", format_bytes(preview.size));
        (body, footer_meta)
    } else {
        let body = render_fallback_body(
            node,
            "此文件为二进制或暂不支持内联渲染的格式，请解压后使用系统应用打开。",
            theme,
            cx,
        );
        let footer_meta = format!("{} · {}", kind.zh_label(), format_bytes(preview.size));
        (body, footer_meta)
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(render_header(
            file_icon(kind, 16.0, theme).into_any_element(),
            node.name.clone(),
            Some(node_subtitle(node)),
            node.is_encrypted(),
            Some(node.path.clone()),
            theme,
            cx,
        ))
        .child(body)
        .child(render_footer(
            node.path.clone(),
            footer_meta,
            "解压此文件",
            theme,
            cx,
        ))
        .into_any_element()
}

fn render_too_large_or_binary(
    node: &TreeNode,
    reason: &str,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let kind = FileIconKind::from_entry(node.is_dir, node.is_symlink(), node.extension());
    let summary = format!("{} · {}", kind.zh_label(), format_bytes(node.total_size));

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(render_header(
            file_icon(kind, 16.0, theme).into_any_element(),
            node.name.clone(),
            Some(node_subtitle(node)),
            node.is_encrypted(),
            Some(node.path.clone()),
            theme,
            cx,
        ))
        .child(render_fallback_body(node, reason, theme, cx))
        .child(render_footer(
            node.path.clone(),
            summary,
            "解压查看",
            theme,
            cx,
        ))
        .into_any_element()
}

fn render_fallback_body(
    node: &TreeNode,
    reason: &str,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let kind = FileIconKind::from_entry(node.is_dir, node.is_symlink(), node.extension());
    let extract_path = node.path.clone();

    div()
        .id("preview-fallback-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .p(px(16.0))
                .rounded(px(8.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.0))
                .child(file_icon(kind, 34.0, theme))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(SharedString::from(kind.zh_label())),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child(SharedString::from(reason.to_string())),
                )
                .child(
                    div()
                        .id("preview-fallback-extract-btn")
                        .mt(px(4.0))
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(theme.accent_primary)
                        .text_color(theme.text_on_accent)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.accent_primary_hover))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.extract_single_entry_to_picker(extract_path.clone(), cx);
                        }))
                        .child("单独解压查看…"),
                ),
        )
        .child(render_node_metadata_card(node, theme))
        .into_any_element()
}

fn render_error(
    entry_path: &str,
    message: &str,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let file_name = entry_path
        .rsplit('/')
        .next()
        .unwrap_or(entry_path)
        .to_string();
    let extract_path = entry_path.to_string();

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(render_header(
            icon(IconName::AlertCircle, 16.0, theme.semantic_danger).into_any_element(),
            file_name,
            Some("预览加载失败".to_string()),
            false,
            Some(entry_path.to_string()),
            theme,
            cx,
        ))
        .child(
            div()
                .flex_1()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .p(px(14.0))
                        .rounded(px(8.0))
                        .bg(theme.semantic_danger_subtle)
                        .border_1()
                        .border_color(theme.semantic_danger)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(icon(IconName::AlertCircle, 16.0, theme.semantic_danger))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.semantic_danger)
                                        .child("无法预览该文件"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .child(SharedString::from(message.to_string())),
                        )
                        .child(
                            div()
                                .pt(px(4.0))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("preview-retry-btn")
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
                                            this.trigger_preview_for_selected(cx);
                                        }))
                                        .child("重试"),
                                )
                                .child(
                                    div()
                                        .id("preview-error-extract-btn")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(theme.accent_primary)
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_on_accent)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.accent_primary_hover))
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.extract_single_entry_to_picker(
                                                extract_path.clone(),
                                                cx,
                                            );
                                        }))
                                        .child("解压查看"),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

fn render_node_metadata_card(node: &TreeNode, theme: &Theme) -> AnyElement {
    let packed = node
        .entry
        .as_ref()
        .and_then(|e| e.packed_size)
        .map(format_bytes)
        .unwrap_or_else(|| "—".to_string());
    let method = node.method().unwrap_or("—").to_string();
    let crc = node.crc().unwrap_or("—").to_string();
    let modified = node.modified().unwrap_or("—").to_string();

    render_metadata_card(
        &[
            ("原始大小", format_bytes(node.total_size)),
            ("压缩后大小", packed),
            ("压缩率", format_ratio(node.compression_ratio())),
            ("压缩方式", method),
            ("CRC32", crc),
            ("修改日期", modified),
        ],
        theme,
    )
}

fn render_metadata_card(rows: &[(&str, String)], theme: &Theme) -> AnyElement {
    div()
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(6.0))
        .children(rows.iter().map(|(label, value)| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .flex_shrink_0()
                        .child(SharedString::from((*label).to_string())),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.0))
                        .font_family(MONO_FONT)
                        .text_color(theme.text_primary)
                        .child(SharedString::from(value.clone())),
                )
        }))
        .into_any_element()
}

/// Lightweight image header dimension parser (PNG / GIF / BMP / JPEG) for Quick Preview captions.
fn probe_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut file = File::open(path).ok()?;
    let mut buf = [0u8; 32];
    let n = file.read(&mut buf).ok()?;
    if n >= 24 && &buf[0..8] == b"\x89PNG\r\n\x1a\n" {
        let w = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
        let h = u32::from_be_bytes([buf[20], buf[21], buf[22], buf[23]]);
        return Some((w, h));
    }
    if n >= 10 && (&buf[0..6] == b"GIF87a" || &buf[0..6] == b"GIF89a") {
        let w = u16::from_le_bytes([buf[6], buf[7]]) as u32;
        let h = u16::from_le_bytes([buf[8], buf[9]]) as u32;
        return Some((w, h));
    }
    if n >= 26 && &buf[0..2] == b"BM" {
        let w = i32::from_le_bytes([buf[18], buf[19], buf[20], buf[21]]).unsigned_abs();
        let h = i32::from_le_bytes([buf[22], buf[23], buf[24], buf[25]]).unsigned_abs();
        return Some((w, h));
    }
    if n >= 30 && &buf[0..4] == b"RIFF" && &buf[8..12] == b"WEBP" {
        if &buf[12..16] == b"VP8X" {
            let w = 1 + (buf[24] as u32 | ((buf[25] as u32) << 8) | ((buf[26] as u32) << 16));
            let h = 1 + (buf[27] as u32 | ((buf[28] as u32) << 8) | ((buf[29] as u32) << 16));
            return Some((w, h));
        }
        if &buf[12..16] == b"VP8 " && buf[23] == 0x9D && buf[24] == 0x01 && buf[25] == 0x2A {
            let w = (u16::from_le_bytes([buf[26], buf[27]]) & 0x3FFF) as u32;
            let h = (u16::from_le_bytes([buf[28], buf[29]]) & 0x3FFF) as u32;
            return Some((w, h));
        }
        if &buf[12..16] == b"VP8L" && buf[20] == 0x2F {
            let bits = u32::from_le_bytes([buf[21], buf[22], buf[23], buf[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            return Some((w, h));
        }
    }
    // JPEG SOF scan (up to first 64 KiB)
    if n >= 2 && buf[0] == 0xFF && buf[1] == 0xD8 {
        let mut full = Vec::new();
        let mut f = File::open(path).ok()?;
        let mut handle = f.by_ref().take(64 * 1024);
        handle.read_to_end(&mut full).ok()?;
        let mut i = 2;
        while i + 9 < full.len() {
            if full[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = full[i + 1];
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            let seg_len = u16::from_be_bytes([full[i + 2], full[i + 3]]) as usize;
            if seg_len < 2 || i + 2 + seg_len > full.len() {
                break;
            }
            if matches!(
                marker,
                0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE
                    | 0xCF
            ) {
                let h = u16::from_be_bytes([full[i + 5], full[i + 6]]) as u32;
                let w = u16::from_be_bytes([full[i + 7], full[i + 8]]) as u32;
                return Some((w, h));
            }
            i += 2 + seg_len;
        }
    }
    None
}
