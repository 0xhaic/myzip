use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use myzip_core::{ArchiveTree, FolderTreeItem};

use crate::app::MyZipApp;
use crate::icons::{FileIconKind, IconName, file_icon, icon};
use crate::state::{BrowseViewMode, OpenArchiveState, format_bytes, format_ratio};
use crate::theme::{MONO_FONT, Theme, layout};
use crate::views::render_format_badge;

/// Collapsible Left Directory Tree Sidebar + Bottom Archive Summary Card
/// (`docs/bandizip-mac-spec.md` §4.2.C).
pub fn render(
    _app: &MyZipApp,
    archive: &OpenArchiveState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let all_folders = archive.tree.folder_tree();
    let visible_folders: Vec<&FolderTreeItem> = all_folders
        .iter()
        .filter(|item| is_folder_visible(item, archive))
        .collect();
    let has_any_folders = !all_folders.is_empty();
    let any_expanded = !archive.expanded_folders.is_empty();

    div()
        .id("sidebar-panel")
        .w(px(layout::SIDEBAR_DEFAULT_WIDTH))
        .flex_shrink_0()
        .h_full()
        .bg(theme.bg_sidebar)
        .border_r_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _window, cx| {
                this.close_context_menu(cx);
            }),
        )
        // Header row
        .child(
            div()
                .h(px(30.0))
                .px(px(10.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child("目录结构"),
                )
                .children(has_any_folders.then(|| {
                    div()
                        .id("sidebar-toggle-all-folders")
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .text_size(px(10.0))
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.expand_or_collapse_all_folders(!any_expanded, cx);
                        }))
                        .child(if any_expanded { "全部折叠" } else { "全部展开" })
                })),
        )
        // Scrollable folder tree
        .child(
            div()
                .id("sidebar-tree-scroll")
                .flex_1()
                .overflow_y_scroll()
                .px(px(6.0))
                .py(px(6.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(render_root_node(archive, theme, cx))
                .children(visible_folders.into_iter().enumerate().map(|(idx, item)| {
                    render_folder_row(idx, item, archive, theme, cx)
                })),
        )
        // Bottom Archive Quick Summary Card
        .child(render_summary_card(archive, theme, cx))
        .into_any_element()
}

fn is_folder_visible(item: &FolderTreeItem, archive: &OpenArchiveState) -> bool {
    if item.parent_path.is_empty() {
        return true;
    }
    ArchiveTree::breadcrumbs(&item.parent_path)
        .iter()
        .all(|(_, ancestor_path)| archive.expanded_folders.contains(ancestor_path))
}

fn render_root_node(
    archive: &OpenArchiveState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let is_active =
        archive.current_folder.is_empty() && archive.view_mode == BrowseViewMode::Tree;
    let total_files = archive.tree.total_files();

    div()
        .id("sidebar-root-node")
        .h(px(26.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .bg(if is_active {
            theme.accent_primary_subtle
        } else {
            theme.transparent()
        })
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .hover(move |s| {
            if is_active {
                s
            } else {
                s.bg(theme.bg_hover)
            }
        })
        .on_click(cx.listener(|this, _, _window, cx| {
            this.set_view_mode(BrowseViewMode::Tree, cx);
            this.navigate_to_folder(String::new(), cx);
        }))
        .child(icon(
            IconName::FileArchive,
            14.0,
            if is_active {
                theme.accent_primary
            } else {
                theme.icon_archive
            },
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.0))
                .font_weight(if is_active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if is_active {
                    theme.accent_primary
                } else {
                    theme.text_primary
                })
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(archive.archive_file_name()),
        )
        .child(
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(999.0))
                .bg(if is_active {
                    theme.accent_primary_subtle
                } else {
                    theme.bg_hover
                })
                .font_family(MONO_FONT)
                .text_size(px(10.0))
                .text_color(if is_active {
                    theme.accent_primary
                } else {
                    theme.text_muted
                })
                .flex_shrink_0()
                .child(format!("{total_files}")),
        )
        .into_any_element()
}

fn render_folder_row(
    idx: usize,
    item: &FolderTreeItem,
    archive: &OpenArchiveState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let is_active =
        archive.current_folder == item.path && archive.view_mode == BrowseViewMode::Tree;
    let is_expanded = archive.expanded_folders.contains(&item.path);
    let indent_px = 10.0 + (item.depth as f32 * 14.0);
    let path_nav = item.path.clone();
    let path_toggle = item.path.clone();

    let chevron = if item.has_subfolders {
        div()
            .id(SharedString::from(format!("sidebar-chevron-{idx}")))
            .size(px(16.0))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .cursor_pointer()
            .hover(|s| s.bg(theme.bg_active))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |this, _, _window, cx| {
                this.toggle_folder_expanded(path_toggle.clone(), cx);
            }))
            .child(icon(
                if is_expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
                11.0,
                if is_active {
                    theme.accent_primary
                } else {
                    theme.text_muted
                },
            ))
            .into_any_element()
    } else {
        div().w(px(16.0)).flex_shrink_0().into_any_element()
    };

    let folder_icon_el = if is_active {
        icon(
            if is_expanded {
                IconName::FolderOpen
            } else {
                IconName::FileFolder
            },
            14.0,
            theme.accent_primary,
        )
    } else {
        file_icon(
            if is_expanded {
                FileIconKind::FolderOpen
            } else {
                FileIconKind::Folder
            },
            14.0,
            theme,
        )
    };

    div()
        .id(SharedString::from(format!("sidebar-folder-{idx}")))
        .h(px(26.0))
        .pl(px(indent_px))
        .pr(px(8.0))
        .rounded(px(6.0))
        .bg(if is_active {
            theme.accent_primary_subtle
        } else {
            theme.transparent()
        })
        .flex()
        .items_center()
        .gap(px(4.0))
        .cursor_pointer()
        .hover(move |s| {
            if is_active {
                s
            } else {
                s.bg(theme.bg_hover)
            }
        })
        .on_click(cx.listener(move |this, _, _window, cx| {
            this.set_view_mode(BrowseViewMode::Tree, cx);
            this.navigate_to_folder(path_nav.clone(), cx);
        }))
        .child(chevron)
        .child(folder_icon_el)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(2.0))
                .text_size(px(12.0))
                .font_weight(if is_active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if is_active {
                    theme.accent_primary
                } else {
                    theme.text_primary
                })
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(item.name.clone()),
        )
        .children((item.file_count > 0).then(|| {
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(999.0))
                .font_family(MONO_FONT)
                .text_size(px(10.0))
                .text_color(if is_active {
                    theme.accent_primary
                } else {
                    theme.text_muted
                })
                .flex_shrink_0()
                .child(format!("{}", item.file_count))
        }))
        .into_any_element()
}

fn render_summary_card(
    archive: &OpenArchiveState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let info = &archive.info;
    let unpacked = if info.uncompressed_size > 0 {
        info.uncompressed_size
    } else {
        archive.tree.total_size()
    };
    let packed = if info.packed_size > 0 {
        info.packed_size
    } else if info.physical_size > 0 {
        info.physical_size
    } else {
        archive.tree.total_packed_size()
    };
    let ratio_opt = if unpacked > 0 {
        Some(packed as f64 / unpacked as f64)
    } else {
        None
    };
    let ratio_bar_fraction = ratio_opt.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
    let savings = info.space_savings_percent().round() as i64;
    let method_short = info
        .method
        .as_deref()
        .and_then(|m| m.split_whitespace().next())
        .map(|s| s.split(':').next().unwrap_or(s).to_string());

    div()
        .flex_shrink_0()
        .p(px(10.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .id("sidebar-summary-card")
                .p(px(10.0))
                .rounded(px(8.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .flex_col()
                .gap(px(7.0))
                .cursor_pointer()
                .hover(|s| s.border_color(theme.border_strong))
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.open_info_dialog(cx);
                }))
                // Badges row
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(px(5.0))
                        .child(render_format_badge(info.format.display_name(), theme))
                        .children(method_short.map(|m| {
                            div()
                                .px(px(5.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .bg(theme.bg_hover)
                                .font_family(MONO_FONT)
                                .text_size(px(10.0))
                                .text_color(theme.text_secondary)
                                .child(m)
                        }))
                        .children(info.solid.then(|| {
                            div()
                                .px(px(5.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .bg(theme.accent_primary_subtle)
                                .text_size(px(10.0))
                                .text_color(theme.accent_primary)
                                .child("固实")
                        }))
                        .children((info.is_encrypted || info.headers_encrypted).then(|| {
                            div()
                                .px(px(5.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .bg(theme.semantic_warning_subtle)
                                .flex()
                                .items_center()
                                .gap(px(3.0))
                                .child(icon(IconName::Lock, 10.0, theme.icon_lock))
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(theme.semantic_warning)
                                        .child("加密"),
                                )
                        })),
                )
                // Counts row
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .child(format!(
                            "{} 个文件 · {} 个文件夹",
                            archive.tree.total_files(),
                            archive.tree.total_folders()
                        )),
                )
                // Size comparison + compression bar
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .font_family(MONO_FONT)
                                .text_size(px(11.0))
                                .child(
                                    div()
                                        .text_color(theme.text_primary)
                                        .child(format!("{} → {}", format_bytes(unpacked), format_bytes(packed))),
                                )
                                .child(
                                    div()
                                        .text_color(theme.text_muted)
                                        .child(format_ratio(ratio_opt)),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(4.0))
                                .rounded(px(999.0))
                                .bg(theme.bg_hover)
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(ratio_bar_fraction))
                                        .rounded(px(999.0))
                                        .bg(theme.brand_amber),
                                ),
                        )
                        .children((savings > 0 && unpacked > 0).then(|| {
                            div()
                                .text_size(px(10.0))
                                .text_color(theme.text_muted)
                                .child(format!("已节省约 {savings}% 存储空间"))
                        })),
                ),
        )
        .into_any_element()
}
