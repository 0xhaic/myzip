use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use myzip_core::ArchiveTree;

use crate::app::MyZipApp;
use crate::icons::{IconName, icon};
use crate::state::{BrowseViewMode, OpenArchiveState, TextFieldId};
use crate::theme::{Theme, layout};
use crate::views::render_text_input;

/// Main Archive Browser Window (`docs/bandizip-mac-spec.md` §4.2).
/// Orchestrates:
/// 1. Unified macOS Titlebar + Bandizip Toolbar (`toolbar.rs`)
/// 2. 36px Breadcrumb + Navigation + View Mode + Search Bar
/// 3. Middle horizontal split (`sidebar.rs` + `file_table.rs` + `preview.rs`)
/// 4. 26px Bottom Status Bar (`status_bar.rs`)
/// 5. Full-window right-click Context Menu overlay
pub fn render(
    app: &MyZipApp,
    theme: &Theme,
    window: &mut Window,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let Some(ref archive) = app.archive else {
        return div().into_any_element();
    };

    let context_menu_overlay = archive
        .context_menu
        .as_ref()
        .map(|menu| super::file_table::render_context_menu(archive, menu, theme, window, cx));

    div()
        .id("browser-root")
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_content)
        .overflow_hidden()
        .child(super::toolbar::render(app, archive, theme, window, cx))
        .child(render_breadcrumb_bar(app, archive, theme, cx))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .overflow_hidden()
                .children(
                    archive
                        .sidebar_visible
                        .then(|| super::sidebar::render(app, archive, theme, window, cx)),
                )
                .child(super::file_table::render(app, archive, theme, window, cx))
                .children(
                    archive
                        .preview_visible
                        .then(|| super::preview::render(app, archive, theme, window, cx)),
                ),
        )
        .child(super::status_bar::render(app, archive, theme, window, cx))
        .children(context_menu_overlay)
        .into_any_element()
}

fn render_breadcrumb_bar(
    app: &MyZipApp,
    archive: &OpenArchiveState,
    theme: &Theme,
    cx: &mut Context<MyZipApp>,
) -> AnyElement {
    let can_back = archive.can_go_back();
    let can_forward = archive.can_go_forward();
    let can_up = archive.can_go_up();
    let is_tree = archive.view_mode == BrowseViewMode::Tree;
    let sidebar_on = archive.sidebar_visible;
    let search_focused = app.is_text_field_focused(TextFieldId::Search);
    let has_search = !archive.search_query.is_empty();

    let all_crumbs = ArchiveTree::breadcrumbs(&archive.current_folder);
    let collapsed = all_crumbs.len() > 4;
    let visible_crumbs: Vec<(String, String)> = if collapsed {
        let mut v = Vec::with_capacity(3);
        v.push(all_crumbs[0].clone());
        let len = all_crumbs.len();
        v.push(all_crumbs[len - 2].clone());
        v.push(all_crumbs[len - 1].clone());
        v
    } else {
        all_crumbs
    };

    let at_root = archive.current_folder.is_empty();

    div()
        .id("browser-breadcrumb-bar")
        .h(px(layout::BREADCRUMB_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .px(px(10.0))
        .bg(theme.bg_window)
        .border_b_1()
        .border_color(theme.border_subtle)
        .flex()
        .items_center()
        .gap(px(8.0))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _window, cx| {
                this.close_context_menu(cx);
                this.blur_text_field(cx);
            }),
        )
        // Left: Back / Forward / Up nav buttons
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .flex_shrink_0()
                .child(render_nav_button(
                    "nav-back",
                    IconName::ChevronLeft,
                    can_back,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.navigate_back(cx);
                    }),
                ))
                .child(render_nav_button(
                    "nav-forward",
                    IconName::ChevronRight,
                    can_forward,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.navigate_forward(cx);
                    }),
                ))
                .child(render_nav_button(
                    "nav-up",
                    IconName::ArrowUp,
                    can_up,
                    theme,
                    cx.listener(|this, _, _window, cx| {
                        this.close_context_menu(cx);
                        this.navigate_up(cx);
                    }),
                )),
        )
        // Middle: Clickable breadcrumb path segments
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(28.0))
                .px(px(6.0))
                .rounded(px(6.0))
                .bg(theme.bg_content)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .gap(px(3.0))
                .overflow_hidden()
                // Archive root segment
                .child(
                    div()
                        .id("crumb-root")
                        .h(px(20.0))
                        .px(px(5.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.set_view_mode(BrowseViewMode::Tree, cx);
                            this.navigate_to_folder(String::new(), cx);
                        }))
                        .child(icon(IconName::FileArchive, 13.0, theme.icon_archive))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(if at_root && is_tree {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if at_root && is_tree {
                                    theme.text_primary
                                } else {
                                    theme.text_secondary
                                })
                                .child(archive.archive_file_name()),
                        ),
                )
                // Flat mode badge or folder path segments
                .children((!is_tree).then(|| {
                    div()
                        .ml(px(4.0))
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(theme.accent_primary_subtle)
                        .text_size(px(10.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.accent_primary)
                        .flex_shrink_0()
                        .child("平铺视图（全部条目）")
                }))
                .children(is_tree.then(|| {
                    let last_idx = visible_crumbs.len().saturating_sub(1);
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .min_w_0()
                        .overflow_hidden()
                        .children(visible_crumbs.into_iter().enumerate().map(|(i, (name, path))| {
                            let is_last = i == last_idx;
                            let show_ellipsis_before = collapsed && i == 1;
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.0))
                                .children(show_ellipsis_before.then(|| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(2.0))
                                        .child(icon(IconName::ChevronRight, 11.0, theme.text_muted))
                                        .child(
                                            div()
                                                .px(px(4.0))
                                                .text_size(px(12.0))
                                                .text_color(theme.text_muted)
                                                .child("…"),
                                        )
                                }))
                                .child(icon(IconName::ChevronRight, 11.0, theme.text_muted))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("crumb-seg-{i}")))
                                        .h(px(20.0))
                                        .px(px(5.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.navigate_to_folder(path.clone(), cx);
                                        }))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(if is_last {
                                                    FontWeight::SEMIBOLD
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_color(if is_last {
                                                    theme.text_primary
                                                } else {
                                                    theme.text_secondary
                                                })
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(name),
                                        ),
                                )
                        }))
                })),
        )
        // Right: Sidebar collapse toggle + Flat/Tree segmented toggle + Search input
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .flex_shrink_0()
                // Sidebar toggle
                .child(
                    div()
                        .id("breadcrumb-toggle-sidebar")
                        .size(px(28.0))
                        .rounded(px(6.0))
                        .bg(if sidebar_on {
                            theme.accent_primary_subtle
                        } else {
                            theme.bg_content
                        })
                        .border_1()
                        .border_color(if sidebar_on {
                            theme.accent_primary
                        } else {
                            theme.border_subtle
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
                            14.0,
                            if sidebar_on {
                                theme.accent_primary
                            } else {
                                theme.text_secondary
                            },
                        )),
                )
                // Tree / Flat segmented toggle
                .child(
                    div()
                        .h(px(28.0))
                        .p(px(2.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_content)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(render_mode_segment(
                            "view-mode-tree",
                            IconName::ViewTree,
                            "目录",
                            is_tree,
                            theme,
                            cx.listener(|this, _, _window, cx| {
                                this.set_view_mode(BrowseViewMode::Tree, cx);
                            }),
                        ))
                        .child(render_mode_segment(
                            "view-mode-flat",
                            IconName::ViewFlat,
                            "平铺",
                            !is_tree,
                            theme,
                            cx.listener(|this, _, _window, cx| {
                                this.set_view_mode(BrowseViewMode::Flat, cx);
                            }),
                        )),
                )
                // Search box using shared render_text_input + search icon + clear button
                .child(
                    div()
                        .w(px(if search_focused || has_search {
                            236.0
                        } else {
                            200.0
                        }))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(icon(
                            IconName::Search,
                            14.0,
                            if search_focused {
                                theme.accent_primary
                            } else {
                                theme.text_muted
                            },
                        ))
                        .child(render_text_input(
                            app,
                            TextFieldId::Search,
                            "搜索文件名… (⌘F)",
                            false,
                            false,
                            false,
                            theme,
                            cx,
                        ))
                        .children(has_search.then(|| {
                            div()
                                .id("search-clear-btn")
                                .size(px(22.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.set_search_query(String::new(), cx);
                                    this.blur_text_field(cx);
                                }))
                                .child(icon(IconName::Close, 12.0, theme.text_muted))
                        })),
                ),
        )
        .into_any_element()
}

fn render_nav_button(
    id: &'static str,
    icon_name: IconName,
    enabled: bool,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let mut btn = div()
        .id(id)
        .size(px(24.0))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(
            icon_name,
            14.0,
            if enabled {
                theme.text_primary
            } else {
                theme.text_disabled
            },
        ));

    if enabled {
        btn = btn
            .cursor_pointer()
            .hover(|s| s.bg(theme.bg_hover))
            .on_click(on_click);
    }

    btn.into_any_element()
}

fn render_mode_segment(
    id: &'static str,
    icon_name: IconName,
    label: &'static str,
    active: bool,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .h(px(22.0))
        .px(px(6.0))
        .rounded(px(4.0))
        .bg(if active {
            theme.accent_primary_subtle
        } else {
            theme.transparent()
        })
        .flex()
        .items_center()
        .gap(px(4.0))
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(theme.bg_hover)
            }
        })
        .on_click(on_click)
        .child(icon(
            icon_name,
            12.0,
            if active {
                theme.accent_primary
            } else {
                theme.text_secondary
            },
        ))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    theme.accent_primary
                } else {
                    theme.text_secondary
                })
                .child(label),
        )
        .into_any_element()
}
