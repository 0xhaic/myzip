use gpui::{
    AnyElement, BoxShadow, Context, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div,
    point, px,
};
use myzip_core::{SortColumn, SortDirection, TreeNode};

use crate::app::MyZipApp;
use crate::icons::{FileIconKind, IconName, file_icon, icon};
use crate::state::{
    BrowseViewMode, ContextMenuState, OpenArchiveState, format_bytes, format_ratio,
};
use crate::theme::{MONO_FONT, Theme, layout};

/// High-Density Sortable Multi-Select File Table (`docs/bandizip-mac-spec.md` §4.2.D).
pub fn render(
    app: &MyZipApp,
    archive: &OpenArchiveState,
    theme: &Theme,
    _window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let rows = archive.visible_rows();
    let search_query = archive.search_query.trim().to_string();
    let is_searching = !search_query.is_empty();
    let show_parent_hint = is_searching || archive.view_mode == BrowseViewMode::Flat;
    let table_focused = app.active_text_field.is_none() && app.modal.is_none();

    div()
        .id("file-table-container")
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(theme.bg_content)
        .flex()
        .flex_col()
        .overflow_hidden()
        // Optional search active banner
        .children(is_searching.then(|| {
            render_search_banner(&search_query, rows.len(), theme, cx)
        }))
        // Sticky 28px column header
        .child(render_table_header(archive, theme, cx))
        // Scrollable body
        .child(
            div()
                .id("file-table-scroll")
                .flex_1()
                .w_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _window, cx| {
                        this.blur_text_field(cx);
                        this.clear_selection(cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                        this.blur_text_field(cx);
                        this.open_context_menu(event.position, None, cx);
                    }),
                )
                .child(if rows.is_empty() {
                    render_empty_state(archive, &search_query, theme, cx)
                } else {
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .children(rows.into_iter().enumerate().map(|(idx, node)| {
                            render_row(
                                idx,
                                node,
                                archive,
                                show_parent_hint,
                                table_focused,
                                theme,
                                cx,
                            )
                        }))
                        .into_any_element()
                }),
        )
        .into_any_element()
}

fn render_search_banner(
    query: &str,
    match_count: usize,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    div()
        .h(px(28.0))
        .w_full()
        .flex_shrink_0()
        .px(px(12.0))
        .bg(theme.brand_amber_subtle)
        .border_b_1()
        .border_color(theme.border_subtle)
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.0))
                .text_color(theme.text_primary)
                .child(icon(IconName::Search, 12.0, theme.brand_amber))
                .child(format!("搜索 “{query}” · 共匹配 {match_count} 项")),
        )
        .child(
            div()
                .id("search-banner-clear")
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.accent_primary)
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.set_search_query(String::new(), cx);
                    this.blur_text_field(cx);
                }))
                .child("清除"),
        )
        .into_any_element()
}

fn render_table_header(
    archive: &OpenArchiveState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    div()
        .h(px(layout::TABLE_HEADER_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .px(px(10.0))
        .bg(theme.bg_table_header)
        .border_b_1()
        .border_color(theme.border_subtle)
        .flex()
        .items_center()
        .child(render_sort_header_cell(
            "col-name",
            "名称",
            SortColumn::Name,
            None,
            false,
            archive,
            theme,
            cx,
        ))
        .child(render_sort_header_cell(
            "col-packed",
            "压缩后大小",
            SortColumn::PackedSize,
            Some(86.0),
            true,
            archive,
            theme,
            cx,
        ))
        .child(render_sort_header_cell(
            "col-size",
            "原始大小",
            SortColumn::Size,
            Some(86.0),
            true,
            archive,
            theme,
            cx,
        ))
        .child(render_sort_header_cell(
            "col-ratio",
            "压缩率",
            SortColumn::Ratio,
            Some(58.0),
            true,
            archive,
            theme,
            cx,
        ))
        .child(render_sort_header_cell(
            "col-modified",
            "修改日期",
            SortColumn::Modified,
            Some(124.0),
            false,
            archive,
            theme,
            cx,
        ))
        .child(render_sort_header_cell(
            "col-kind",
            "类型",
            SortColumn::Kind,
            Some(92.0),
            false,
            archive,
            theme,
            cx,
        ))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_sort_header_cell(
    id: &'static str,
    label: &'static str,
    column: SortColumn,
    fixed_width: Option<f32>,
    align_right: bool,
    archive: &OpenArchiveState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let is_active = archive.sort_column == column;
    let sort_icon = match archive.sort_direction {
        SortDirection::Ascending => IconName::SortAsc,
        SortDirection::Descending => IconName::SortDesc,
    };

    let mut cell = div()
        .id(id)
        .h_full()
        .px(px(6.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .text_size(px(11.0))
        .font_weight(if is_active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if is_active {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .cursor_pointer()
        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
        .on_click(cx.listener(move |this, _, _window, cx| {
            this.close_context_menu(cx);
            this.set_sort(column, cx);
        }));

    cell = match fixed_width {
        Some(w) => cell.w(px(w)).flex_shrink_0(),
        None => cell.flex_1().min_w(px(120.0)),
    };

    if align_right {
        cell = cell.justify_end();
    }

    cell.child(label)
        .children(is_active.then(|| icon(sort_icon, 11.0, theme.accent_primary)))
        .into_any_element()
}

fn render_row(
    idx: usize,
    node: &TreeNode,
    archive: &OpenArchiveState,
    show_parent_hint: bool,
    table_focused: bool,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let is_selected = archive.selected_paths.contains(&node.path);
    let selected_active = is_selected && table_focused;
    let kind = FileIconKind::from_entry(node.is_dir, node.is_symlink(), node.extension());

    let row_bg: Hsla = if selected_active {
        theme.selection_row
    } else if is_selected {
        theme.selection_row_unfocused
    } else if idx % 2 == 1 {
        theme.bg_table_row_alt
    } else {
        theme.transparent()
    };

    let primary_fg = if selected_active {
        theme.text_on_accent
    } else {
        theme.text_primary
    };
    let secondary_fg = if selected_active {
        gpui::rgba(0xFFFFFFCC).into()
    } else {
        theme.text_secondary
    };
    let muted_fg = if selected_active {
        gpui::rgba(0xFFFFFFA6).into()
    } else {
        theme.text_muted
    };

    let packed_text = if node.is_dir && node.total_packed_size == 0 {
        "—".to_string()
    } else {
        format_bytes(node.total_packed_size)
    };
    let size_text = if node.is_dir && node.total_size == 0 && node.file_count == 0 {
        "—".to_string()
    } else {
        format_bytes(node.total_size)
    };
    let ratio_text = format_ratio(node.compression_ratio());
    let modified_text = format_modified_short(node.modified());
    let kind_text = format_kind_label(node, kind);

    let path_left = node.path.clone();
    let path_right = node.path.clone();

    let row_icon = if selected_active {
        icon(kind.icon_name(), 15.0, theme.text_on_accent)
    } else {
        file_icon(kind, 15.0, theme)
    };

    let lock_color = if selected_active {
        theme.text_on_accent
    } else {
        theme.icon_lock
    };

    div()
        .id(SharedString::from(format!("file-row-{idx}")))
        .h(px(layout::TABLE_ROW_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .px(px(10.0))
        .bg(row_bg)
        .flex()
        .items_center()
        .cursor_default()
        .hover(move |s| {
            if is_selected {
                s
            } else {
                s.bg(theme.bg_hover)
            }
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                this.blur_text_field(cx);
                if event.click_count >= 2 {
                    this.activate_row(path_left.clone(), cx);
                } else if event.modifiers.shift {
                    this.select_range_to(path_left.clone(), cx);
                } else if event.modifiers.platform {
                    this.toggle_select(path_left.clone(), cx);
                } else {
                    this.select_single(path_left.clone(), cx);
                }
                cx.stop_propagation();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                this.blur_text_field(cx);
                this.open_context_menu(event.position, Some(path_right.clone()), cx);
                cx.stop_propagation();
            }),
        )
        // Column 1: Name
        .child(
            div()
                .flex_1()
                .min_w(px(120.0))
                .px(px(6.0))
                .flex()
                .items_center()
                .gap(px(7.0))
                .overflow_hidden()
                .child(row_icon)
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(13.0))
                        .font_weight(if node.is_dir || is_selected {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(primary_fg)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(node.name.clone()),
                )
                .children(node.is_encrypted().then(|| {
                    icon(IconName::Lock, 12.0, lock_color)
                }))
                .children(node.is_symlink().then(|| {
                    div()
                        .px(px(4.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .bg(if selected_active {
                            gpui::rgba(0xFFFFFF29).into()
                        } else {
                            theme.bg_hover
                        })
                        .text_size(px(10.0))
                        .text_color(muted_fg)
                        .flex_shrink_0()
                        .child("链接")
                }))
                .children(
                    (show_parent_hint && !node.parent_path.is_empty()).then(|| {
                        div()
                            .min_w_0()
                            .text_size(px(11.0))
                            .text_color(muted_fg)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(format!("— {}", node.parent_path))
                    }),
                ),
        )
        // Column 2: Packed Size
        .child(
            div()
                .w(px(86.0))
                .flex_shrink_0()
                .px(px(6.0))
                .text_right()
                .font_family(MONO_FONT)
                .text_size(px(12.0))
                .text_color(secondary_fg)
                .child(packed_text),
        )
        // Column 3: Original Size
        .child(
            div()
                .w(px(86.0))
                .flex_shrink_0()
                .px(px(6.0))
                .text_right()
                .font_family(MONO_FONT)
                .text_size(px(12.0))
                .text_color(primary_fg)
                .child(size_text),
        )
        // Column 4: Compression Ratio
        .child(
            div()
                .w(px(58.0))
                .flex_shrink_0()
                .px(px(6.0))
                .text_right()
                .font_family(MONO_FONT)
                .text_size(px(12.0))
                .text_color(muted_fg)
                .child(ratio_text),
        )
        // Column 5: Modified Date
        .child(
            div()
                .w(px(124.0))
                .flex_shrink_0()
                .px(px(6.0))
                .font_family(MONO_FONT)
                .text_size(px(11.5))
                .text_color(secondary_fg)
                .overflow_hidden()
                .whitespace_nowrap()
                .child(modified_text),
        )
        // Column 6: Type / Method
        .child(
            div()
                .w(px(92.0))
                .flex_shrink_0()
                .px(px(6.0))
                .text_size(px(12.0))
                .text_color(secondary_fg)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(kind_text),
        )
        .into_any_element()
}

fn render_empty_state(
    archive: &OpenArchiveState,
    search_query: &str,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let is_searching = !search_query.is_empty();
    let can_go_up = archive.can_go_up();

    div()
        .w_full()
        .py(px(72.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .child(
            div()
                .size(px(44.0))
                .rounded(px(22.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(
                    if is_searching {
                        IconName::Search
                    } else {
                        IconName::FileFolder
                    },
                    20.0,
                    theme.text_muted,
                )),
        )
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_secondary)
                .child(if is_searching {
                    format!("未找到匹配 “{search_query}” 的项目")
                } else {
                    "此文件夹为空".to_string()
                }),
        )
        .children(is_searching.then(|| {
            div()
                .id("empty-clear-search")
                .px(px(12.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(theme.accent_primary_subtle)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.accent_primary)
                .cursor_pointer()
                .hover(|s| s.opacity(0.85))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.set_search_query(String::new(), cx);
                    this.blur_text_field(cx);
                }))
                .child("清除搜索")
        }))
        .children((!is_searching && can_go_up).then(|| {
            div()
                .id("empty-go-up")
                .px(px(12.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_strong)
                .text_size(px(12.0))
                .text_color(theme.text_primary)
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.navigate_up(cx);
                }))
                .child("返回上级目录")
        }))
        .into_any_element()
}

/// Full-window right-click context menu overlay (positioned cleanly in window coordinates).
pub fn render_context_menu(
    archive: &OpenArchiveState,
    menu: &ContextMenuState,
    theme: &Theme,
    window: &Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let viewport = window.viewport_size();
    let menu_width: f32 = 216.0;
    let estimated_height: f32 = if menu.target_path.is_some() {
        296.0
    } else {
        228.0
    };

    let raw_x: f32 = menu.position.x.into();
    let raw_y: f32 = menu.position.y.into();
    let max_x = (f32::from(viewport.width) - menu_width - 8.0).max(8.0);
    let max_y = (f32::from(viewport.height) - estimated_height - 8.0).max(8.0);
    let pos_x = raw_x.clamp(8.0, max_x);
    let pos_y = raw_y.clamp(8.0, max_y);

    let can_modify = archive.can_modify_in_place();
    let has_selection = archive.selected_count() > 0;
    let shadow_color = if theme.is_dark {
        gpui::rgba(0x0000006B).into()
    } else {
        gpui::rgba(0x0F172A24).into()
    };

    let mut card = div()
        .id("file-table-context-menu")
        .absolute()
        .left(px(pos_x))
        .top(px(pos_y))
        .w(px(menu_width))
        .p(px(5.0))
        .rounded(px(8.0))
        .bg(theme.bg_modal)
        .border_1()
        .border_color(theme.border_strong)
        .shadow(vec![BoxShadow {
            color: shadow_color,
            offset: point(px(0.0), px(6.0)),
            blur_radius: px(20.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .flex()
        .flex_col()
        .gap(px(1.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        });

    if let Some(ref target_path) = menu.target_path {
        let is_dir = archive
            .tree
            .node(target_path)
            .map(|n| n.is_dir)
            .unwrap_or(false);
        let open_path = target_path.clone();
        let preview_path = target_path.clone();
        let copy_path = target_path.clone();

        if is_dir {
            card = card.child(render_menu_item(
                "ctx-open-folder",
                IconName::FolderOpen,
                "打开文件夹",
                Some("Enter"),
                true,
                false,
                theme,
                cx.listener(move |this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.activate_row(open_path.clone(), cx);
                }),
            ));
        } else {
            card = card
                .child(render_menu_item(
                    "ctx-open-default",
                    IconName::ExternalLink,
                    "打开",
                    Some("Enter"),
                    true,
                    false,
                    theme,
                    cx.listener(move |this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.activate_row(open_path.clone(), cx);
                    }),
                ))
                .child(render_menu_item(
                    "ctx-preview",
                    IconName::Preview,
                    "快速预览",
                    Some("Space"),
                    true,
                    false,
                    theme,
                    cx.listener(move |this, _, _window, cx| {
                        this.close_context_menu(cx);
                        if let Some(ref mut a) = this.archive {
                            a.preview_visible = true;
                        }
                        this.select_single(preview_path.clone(), cx);
                    }),
                ));
        }

        card = card
            .child(render_menu_item(
                "ctx-extract-selected",
                IconName::Extract,
                "解压选中项",
                Some("⇧⌘E"),
                true,
                false,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.open_extract_dialog(true, cx);
                }),
            ))
            .child(render_menu_item(
                "ctx-smart-extract-all",
                IconName::SmartExtract,
                "智能解压全部",
                Some("⌘E"),
                true,
                false,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.clear_selection(cx);
                    this.trigger_smart_extract(cx);
                }),
            ))
            .child(render_menu_divider(theme))
            .child(render_menu_item(
                "ctx-copy-path",
                IconName::FileText,
                "复制路径",
                None,
                true,
                false,
                theme,
                cx.listener(move |this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.copy_to_clipboard(copy_path.clone(), "已复制条目路径到剪贴板", cx);
                }),
            ))
            .child(render_menu_item(
                "ctx-add-files",
                IconName::Add,
                "添加文件…",
                Some("⇧⌘A"),
                can_modify,
                false,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.trigger_add_files_to_open_archive(cx);
                }),
            ))
            .child(render_menu_item(
                "ctx-delete",
                IconName::Delete,
                "删除",
                Some("⌘⌫"),
                can_modify && has_selection,
                true,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.prompt_delete_selected(cx);
                }),
            ))
            .child(render_menu_divider(theme))
            .child(render_menu_item(
                "ctx-info",
                IconName::Info,
                "压缩包属性",
                Some("⌘I"),
                true,
                false,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.open_info_dialog(cx);
                }),
            ));
    } else {
        card = card
            .child(render_menu_item(
                "ctx-empty-smart-extract",
                IconName::SmartExtract,
                "智能解压全部",
                Some("⌘E"),
                true,
                false,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.trigger_smart_extract(cx);
                }),
            ))
            .child(render_menu_item(
                "ctx-empty-extract-to",
                IconName::Extract,
                "全部解压到…",
                Some("⇧⌘E"),
                true,
                false,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.open_extract_dialog(false, cx);
                }),
            ))
            .child(render_menu_divider(theme))
            .child(render_menu_item(
                "ctx-empty-add",
                IconName::Add,
                "添加文件…",
                Some("⇧⌘A"),
                can_modify,
                false,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.trigger_add_files_to_open_archive(cx);
                }),
            ))
            .child(render_menu_item(
                "ctx-empty-test",
                IconName::Test,
                "完整性测试",
                Some("⌘T"),
                true,
                false,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.run_test_archive(cx);
                }),
            ))
            .child(render_menu_item(
                "ctx-empty-select-all",
                IconName::CheckCircle,
                "全选",
                Some("⌘A"),
                true,
                false,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.select_all(cx);
                }),
            ))
            .child(render_menu_divider(theme))
            .child(render_menu_item(
                "ctx-empty-info",
                IconName::Info,
                "压缩包属性",
                Some("⌘I"),
                true,
                false,
                theme,
                cx.listener(|this, _, _window, cx| {
                    this.close_context_menu(cx);
                    this.open_info_dialog(cx);
                }),
            ));
    }

    div()
        .id("context-menu-scrim")
        .absolute()
        .inset_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _window, cx| {
                this.close_context_menu(cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _, _window, cx| {
                this.close_context_menu(cx);
            }),
        )
        .child(card)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_menu_item(
    id: &'static str,
    icon_name: IconName,
    label: &'static str,
    shortcut: Option<&'static str>,
    enabled: bool,
    danger: bool,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let fg = if !enabled {
        theme.text_disabled
    } else if danger {
        theme.semantic_danger
    } else {
        theme.text_primary
    };
    let icon_color = if !enabled {
        theme.text_disabled
    } else if danger {
        theme.semantic_danger
    } else {
        theme.text_secondary
    };
    let hover_bg = if danger {
        theme.semantic_danger_subtle
    } else {
        theme.bg_hover
    };

    let mut row = div()
        .id(id)
        .h(px(26.0))
        .px(px(8.0))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(icon(icon_name, 14.0, icon_color))
                .child(div().text_size(px(12.0)).text_color(fg).child(label)),
        )
        .children(shortcut.map(|s| {
            div()
                .font_family(MONO_FONT)
                .text_size(px(10.0))
                .text_color(if enabled {
                    theme.text_muted
                } else {
                    theme.text_disabled
                })
                .child(s)
        }));

    if enabled {
        row = row
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .on_click(on_click);
    }

    row.into_any_element()
}

fn render_menu_divider(theme: &Theme) -> AnyElement {
    div()
        .h(px(1.0))
        .my(px(3.0))
        .mx(px(4.0))
        .bg(theme.border_subtle)
        .into_any_element()
}

fn format_modified_short(raw: Option<&str>) -> String {
    let Some(s) = raw else {
        return "—".to_string();
    };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return "—".to_string();
    }
    if trimmed.len() >= 16 {
        trimmed[..16].to_string()
    } else {
        trimmed.to_string()
    }
}

fn format_kind_label(node: &TreeNode, kind: FileIconKind) -> String {
    if node.is_dir {
        return "文件夹".to_string();
    }
    if kind == FileIconKind::Generic
        && let Some(ext) = node.extension()
    {
        let clean = ext.trim_start_matches('.');
        if !clean.is_empty() && clean.len() <= 8 {
            return format!("{} 文件", clean.to_ascii_uppercase());
        }
    }
    if let Some(method) = node
        .method()
        .and_then(|m| m.split_whitespace().next())
        .map(|s| s.split(':').next().unwrap_or(s))
        .filter(|m| !m.is_empty())
    {
        format!("{} · {method}", kind.zh_label())
    } else {
        kind.zh_label().to_string()
    }
}
