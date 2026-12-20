use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AnyWindowHandle, App, BoxShadow, ClipboardItem, Context, ExternalPaths, FocusHandle,
    Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, PathPromptOptions,
    Pixels, Point, Render, SharedString, Styled, Window, div, point, px,
};
use myzip_core::{
    ArchiveEntry, ArchiveError, ArchiveFormat, ArchiveService, CancelToken, CompressOptions,
    ConflictPolicy, DEFAULT_PREVIEW_MAX_BYTES, ExtractMode, ExtractOptions, ProgressEvent,
    SortColumn, SortDirection, detect_extract_conflicts,
};

use crate::icons::{IconName, icon};
use crate::menus::{
    AboutMyZip, AddFiles, CloseArchive, CopyText, CutText, DeleteSelected, DismissOverlay,
    ExtractTo, FocusSearch, MoveSelectionDown, MoveSelectionUp, NavigateBack, NavigateForward,
    NavigateUp, NewArchive, OpenArchive, OpenSelectedItem, OpenSettings, PasteText, QuitApp,
    SelectAll, ShowArchiveInfo, SmartExtract, TestArchive, TogglePreview, ToggleSidebar, UndoText,
    ViewModeFlat, ViewModeTree,
};
use crate::state::{
    ActiveModal, AppView, BrowseViewMode, CompressDialogState, ConflictDialogState,
    ContextMenuState, DefaultArchiveToolStatus, DeleteConfirmState, DoubleClickArchiveAction,
    DragHoverState, ExtractDialogState, FINDER_EXTENSION_BUNDLE_ID, FinderActionRequest,
    FinderExtensionState, FinderExtensionStatus, FinderMenuItemId, InfoDialogMode,
    InitialLaunchEvent, MYZIP_HELPER_BUNDLE_ID, OpenArchiveState, PasswordDialogState,
    PasswordPurpose, PreviewPaneState, ProgressSheetState, SettingsDialogState, TextFieldId,
    ToastKind, ToastNotification, UserPreferences, build_temp_open_dir, default_downloads_dir,
    expand_tilde, friendly_error_message, is_known_archive_path,
    is_myzip_default_handler_for_path, preferred_archive_handler_bundle_id,
    register_myzip_as_default_archive_handler, shorten_home_path, should_silent_launch,
    unique_archive_output_path, validate_extracted_open_file,
};
use crate::theme::{Theme, UI_FONT};
use crate::views;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PostOpenAction {
    None,
    OpenExtractDialog,
    RunTestArchive,
}

/// 一次「智能解压」请求：解压前先检测目标位置同名文件冲突。
struct SmartExtractJob {
    archive_path: PathBuf,
    selected_paths: Option<Vec<String>>,
    password: Option<String>,
    reveal_in_finder: bool,
    /// 当前正在浏览该压缩包时可直接复用已加载的条目，避免重复列目录。
    preloaded_entries: Option<Vec<ArchiveEntry>>,
}

/// Root GPUI view and controller for the MyZip macOS application window.
pub struct MyZipApp {
    pub service: Option<ArchiveService>,
    pub engine_error: Option<String>,
    pub preferences: UserPreferences,
    pub finder_extension_status: FinderExtensionStatus,
    /// Read-only default archive handler detection for the Settings "default tool" card.
    pub default_archive_tool_status: DefaultArchiveToolStatus,
    pub view: AppView,
    pub archive: Option<OpenArchiveState>,
    pub modal: Option<ActiveModal>,
    pub toasts: Vec<ToastNotification>,
    pub drag_hover: Option<DragHoverState>,
    pub active_text_field: Option<TextFieldId>,
    pub text_field_select_all: bool,
    pub focus_handle: FocusHandle,
    pub window_handle: AnyWindowHandle,
    /// 本次进程是否为静默后台启动（隐藏窗口，完成后自动退出，除非需要用户交互/报错）。
    pub launched_silent: bool,
    /// 初始冷启动事件处理完成后置为 `true`；此后来自外部的事件视为「已有运行窗口」。
    pub has_finished_initial_launch: bool,
    /// 记录 `ensure_window_visible` 被调用次数，用于判断外部事件分发期间是否已主动显窗。
    window_surface_count: u64,
    next_toast_id: u64,
    preview_request_seq: u64,
    pending_post_open: PostOpenAction,
    pending_extract_queue: Vec<(PathBuf, ExtractMode)>,
}

impl MyZipApp {
    pub fn new(
        initial_event: Option<InitialLaunchEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let preferences = UserPreferences::load();
        let (service, engine_error) = match ArchiveService::discover() {
            Ok(svc) => (Some(svc), None),
            Err(err) => (None, Some(friendly_error_message(&err))),
        };

        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let silent_launch = should_silent_launch(initial_event.as_ref(), &preferences);
        let window_handle = window.window_handle();

        let mut app = Self {
            service,
            engine_error,
            preferences,
            finder_extension_status: FinderExtensionStatus::default(),
            default_archive_tool_status: DefaultArchiveToolStatus::detect(),
            view: AppView::Home,
            archive: None,
            modal: None,
            toasts: Vec::new(),
            drag_hover: None,
            active_text_field: None,
            text_field_select_all: false,
            focus_handle,
            window_handle,
            launched_silent: silent_launch,
            has_finished_initial_launch: false,
            window_surface_count: 0,
            next_toast_id: 1,
            preview_request_seq: 0,
            pending_post_open: PostOpenAction::None,
            pending_extract_queue: Vec::new(),
        };

        if !silent_launch {
            app.refresh_finder_extension_status(cx);
        }

        if let Some(err) = app.engine_error.clone() {
            if silent_launch {
                window.activate_window();
                cx.activate(true);
                app.launched_silent = false;
            }
            app.push_toast(ToastKind::Error, err, None, cx);
        }

        match initial_event {
            Some(InitialLaunchEvent::OpenPath(path)) => {
                if path.exists() {
                    if is_known_archive_path(&path) {
                        app.open_archive_from_external(path, cx);
                    } else {
                        app.open_compress_dialog(vec![path], cx);
                    }
                }
            }
            Some(InitialLaunchEvent::FinderAction(req)) => {
                app.handle_finder_action(req, cx);
                // 静默启动的访达动作若未能进入后台任务（如源路径不存在或无引擎），立即浮现窗口展示提示。
                if silent_launch && app.modal.is_none() {
                    window.activate_window();
                    cx.activate(true);
                    app.launched_silent = false;
                }
            }
            Some(InitialLaunchEvent::DoubleClickArchive(path)) => {
                app.handle_double_click_archive(path, cx);
            }
            None => {}
        }

        app.has_finished_initial_launch = true;

        app
    }

    pub fn theme(&self, window: &Window) -> Theme {
        Theme::for_mode(self.preferences.theme_mode, window.appearance())
    }

    /// Returns `true` while a blocking 7-Zip background task progress sheet is active.
    pub fn is_task_running(&self) -> bool {
        matches!(self.modal, Some(ActiveModal::Progress(_)))
    }

    /// 将因静默启动而隐藏的窗口浮现并激活，用于需要用户交互或错误提示的分支。
    fn ensure_window_visible(&mut self, cx: &mut Context<Self>) {
        self.launched_silent = false;
        self.window_surface_count = self.window_surface_count.saturating_add(1);
        let handle = self.window_handle;
        let _ = handle.update(cx, |_, window, _| {
            window.activate_window();
        });
        cx.activate(true);
    }

    /// 返回 `ensure_window_visible` 的累计调用次数。
    pub fn window_surface_count(&self) -> u64 {
        self.window_surface_count
    }

    /// Returns a cloned `ArchiveService` or shows an error toast if `7zz` is unavailable.
    fn require_service(&mut self, cx: &mut Context<Self>) -> Option<ArchiveService> {
        if let Some(ref svc) = self.service {
            return Some(svc.clone());
        }
        // Retry discovery in case `7zz` became available.
        match ArchiveService::discover() {
            Ok(svc) => {
                self.engine_error = None;
                self.service = Some(svc.clone());
                Some(svc)
            }
            Err(err) => {
                let msg = friendly_error_message(&err);
                self.engine_error = Some(msg.clone());
                self.ensure_window_visible(cx);
                self.push_toast(ToastKind::Error, msg, None, cx);
                None
            }
        }
    }

    // ========================================================================
    // Opening / Closing / Drag-and-Drop
    // ========================================================================

    pub fn open_archive_picker(&mut self, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择要打开的压缩包".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |app, cx| {
                    app.open_archive_path(path, None, cx);
                });
            }
        })
        .detach();
    }

    pub fn open_archive_path(
        &mut self,
        path: PathBuf,
        password: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.is_task_running() {
            return;
        }
        self.ensure_window_visible(cx);
        let Some(service) = self.require_service(cx) else {
            return;
        };

        if !path.exists() {
            self.push_toast(
                ToastKind::Warning,
                format!("文件不存在：{}", shorten_home_path(&path)),
                None,
                cx,
            );
            return;
        }

        let archive_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive")
            .to_string();

        let cancel_token = CancelToken::new();
        self.active_text_field = None;
        self.modal = Some(ActiveModal::Progress(ProgressSheetState {
            title: format!("正在读取 {archive_name}…"),
            is_smart_extract: false,
            phase: Some(myzip_core::ProgressPhase::Listing),
            percent: 0.0,
            indeterminate: true,
            current_file: None,
            processed_items: None,
            started_at: Instant::now(),
            cancelling: false,
            cancel_token,
        }));
        cx.notify();

        let path_bg = path.clone();
        let pw_bg = password.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { service.list_archive(&path_bg, pw_bg.as_deref()) })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.modal = None;
                match result {
                    Ok(listing) => {
                        app.preferences.record_recent(&path, &listing.info);
                        let state = OpenArchiveState::from_listing(path, listing, password);
                        app.archive = Some(state);
                        app.view = AppView::ArchiveBrowser;
                        app.drag_hover = None;
                        let follow_up =
                            std::mem::replace(&mut app.pending_post_open, PostOpenAction::None);
                        cx.notify();
                        match follow_up {
                            PostOpenAction::None => {}
                            PostOpenAction::OpenExtractDialog => {
                                app.open_extract_dialog(false, cx);
                            }
                            PostOpenAction::RunTestArchive => {
                                app.run_test_archive(cx);
                            }
                        }
                    }
                    Err(ArchiveError::EncryptedHeaderNeedsPassword) => {
                        app.show_password_dialog(
                            PasswordPurpose::OpenArchive(path),
                            archive_name.clone(),
                            format!("「{archive_name}」已加密文件名，请输入密码以打开"),
                            None,
                            cx,
                        );
                    }
                    Err(ArchiveError::WrongPassword) => {
                        app.show_password_dialog(
                            PasswordPurpose::OpenArchive(path),
                            archive_name.clone(),
                            format!("打开「{archive_name}」需要正确的密码"),
                            Some("密码错误，请核对后重新输入。".to_string()),
                            cx,
                        );
                    }
                    Err(err) => {
                        app.pending_post_open = PostOpenAction::None;
                        app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn reload_open_archive(&mut self, cx: &mut Context<Self>) {
        let Some(ref archive) = self.archive else {
            return;
        };
        let path = archive.path.clone();
        let password = archive.cached_password.clone();
        let current_folder = archive.current_folder.clone();
        let sidebar_visible = archive.sidebar_visible;
        let preview_visible = archive.preview_visible;
        let sort_column = archive.sort_column;
        let sort_direction = archive.sort_direction;
        let view_mode = archive.view_mode;

        let Some(service) = self.require_service(cx) else {
            return;
        };

        let path_bg = path.clone();
        let pw_bg = password.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { service.list_archive(&path_bg, pw_bg.as_deref()) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Ok(listing) = result {
                    let mut next = OpenArchiveState::from_listing(path, listing, password);
                    if !current_folder.is_empty() && next.tree.node(&current_folder).is_some() {
                        next.current_folder = current_folder;
                    }
                    next.sidebar_visible = sidebar_visible;
                    next.preview_visible = preview_visible;
                    next.sort_column = sort_column;
                    next.sort_direction = sort_direction;
                    next.view_mode = view_mode;
                    app.archive = Some(next);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn close_archive(&mut self, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        self.archive = None;
        self.view = AppView::Home;
        self.active_text_field = None;
        cx.notify();
    }

    /// Bandizip-style smart drag-and-drop handler for paths dropped directly onto the window.
    /// A single known archive dropped onto the window always opens in ArchiveBrowser (never
    /// triggers the external double-click Smart Extract preference).
    pub fn handle_dropped_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        self.handle_path_batch(paths, false, cx);
    }

    /// OS-level external open handler (macOS `on_open_urls` / file URL delivery).
    /// Applies the configured double-click archive action when MyZip is the default handler.
    pub fn handle_external_open_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        self.handle_path_batch(paths, true, cx);
    }

    fn handle_path_batch(&mut self, paths: &[PathBuf], from_external_open: bool, cx: &mut Context<Self>) {
        self.drag_hover = None;
        if self.is_task_running() {
            cx.notify();
            return;
        }
        if paths.is_empty() {
            cx.notify();
            return;
        }

        // If Compress dialog is currently open, append dropped paths directly into its source list!
        if let Some(ActiveModal::Compress(ref mut dialog)) = self.modal {
            for p in paths {
                if !dialog.sources.contains(p) {
                    dialog.sources.push(p.clone());
                }
            }
            dialog.error_message = None;
            cx.notify();
            return;
        }

        // Single known archive:
        // - OS external open -> follow double-click preference (only when MyZip is the default
        //   handler for this file type);
        // - Window drag-and-drop -> always browse in ArchiveBrowser.
        if paths.len() == 1 && is_known_archive_path(&paths[0]) {
            if from_external_open {
                self.open_archive_from_external(paths[0].clone(), cx);
            } else {
                self.open_archive_path(paths[0].clone(), None, cx);
            }
            return;
        }

        // Dropped files/folders while browsing a writable archive -> add them to the open archive.
        if self.view == AppView::ArchiveBrowser
            && let Some(ref archive) = self.archive
            && archive.can_modify_in_place()
        {
            let archive_path = archive.path.clone();
            let password = archive.cached_password.clone();
            self.run_add_entries(archive_path, paths.to_vec(), password, cx);
            return;
        }

        // Otherwise open the Create Archive dialog pre-populated with dropped items.
        self.open_compress_dialog(paths.to_vec(), cx);
    }

    // ========================================================================
    // Browser Navigation, Selection, Sorting, Search & Preview
    // ========================================================================

    pub fn navigate_to_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive {
            if archive.current_folder == folder {
                return;
            }
            let prev = std::mem::replace(&mut archive.current_folder, folder.clone());
            archive.nav_back.push(prev);
            archive.nav_forward.clear();
            archive.selected_paths.clear();
            archive.selection_anchor = None;
            archive.focused_path = None;
            archive.context_menu = None;
            // Ensure ancestors are expanded in sidebar tree.
            for (_, crumb_path) in myzip_core::ArchiveTree::breadcrumbs(&folder) {
                archive.expanded_folders.insert(crumb_path);
            }
            cx.notify();
        }
    }

    pub fn navigate_up(&mut self, cx: &mut Context<Self>) {
        let parent = match self.archive.as_ref() {
            Some(a) if !a.current_folder.is_empty() => match a.current_folder.rsplit_once('/') {
                Some((p, _)) => p.to_string(),
                None => String::new(),
            },
            _ => return,
        };
        self.navigate_to_folder(parent, cx);
    }

    pub fn navigate_back(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive
            && let Some(prev) = archive.nav_back.pop()
        {
            let current = std::mem::replace(&mut archive.current_folder, prev);
            archive.nav_forward.push(current);
            archive.selected_paths.clear();
            archive.focused_path = None;
            archive.context_menu = None;
            cx.notify();
        }
    }

    pub fn navigate_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive
            && let Some(next) = archive.nav_forward.pop()
        {
            let current = std::mem::replace(&mut archive.current_folder, next);
            archive.nav_back.push(current);
            archive.selected_paths.clear();
            archive.focused_path = None;
            archive.context_menu = None;
            cx.notify();
        }
    }

    pub fn toggle_folder_expanded(&mut self, folder: String, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive {
            if !archive.expanded_folders.remove(&folder) {
                archive.expanded_folders.insert(folder);
            }
            cx.notify();
        }
    }

    pub fn expand_or_collapse_all_folders(&mut self, expand: bool, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive {
            if expand {
                let all: Vec<String> = archive
                    .tree
                    .folder_tree()
                    .into_iter()
                    .map(|f| f.path)
                    .collect();
                archive.expanded_folders.extend(all);
            } else {
                archive.expanded_folders.clear();
            }
            cx.notify();
        }
    }

    pub fn select_single(&mut self, path: String, cx: &mut Context<Self>) {
        let should_refresh_preview = if let Some(ref mut archive) = self.archive {
            archive.selected_paths.clear();
            archive.selected_paths.insert(path.clone());
            archive.selection_anchor = Some(path.clone());
            archive.focused_path = Some(path);
            archive.context_menu = None;
            archive.preview_visible
        } else {
            false
        };
        cx.notify();
        if should_refresh_preview {
            self.trigger_preview_for_selected(cx);
        }
    }

    pub fn toggle_select(&mut self, path: String, cx: &mut Context<Self>) {
        let should_refresh_preview = if let Some(ref mut archive) = self.archive {
            if !archive.selected_paths.remove(&path) {
                archive.selected_paths.insert(path.clone());
                archive.selection_anchor = Some(path.clone());
                archive.focused_path = Some(path);
            }
            archive.context_menu = None;
            archive.preview_visible
        } else {
            false
        };
        cx.notify();
        if should_refresh_preview {
            self.trigger_preview_for_selected(cx);
        }
    }

    pub fn select_range_to(&mut self, target_path: String, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive {
            let row_paths: Vec<String> = archive
                .visible_rows()
                .into_iter()
                .map(|n| n.path.clone())
                .collect();
            let anchor = archive
                .selection_anchor
                .clone()
                .unwrap_or_else(|| target_path.clone());
            let idx_a = row_paths.iter().position(|p| p == &anchor);
            let idx_b = row_paths.iter().position(|p| p == &target_path);
            if let (Some(a), Some(b)) = (idx_a, idx_b) {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                archive.selected_paths.clear();
                for p in &row_paths[lo..=hi] {
                    archive.selected_paths.insert(p.clone());
                }
                archive.focused_path = Some(target_path);
            } else {
                archive.selected_paths.clear();
                archive.selected_paths.insert(target_path.clone());
                archive.selection_anchor = Some(target_path.clone());
                archive.focused_path = Some(target_path);
            }
            archive.context_menu = None;
            cx.notify();
        }
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive {
            let all_paths: Vec<String> = archive
                .visible_rows()
                .into_iter()
                .map(|n| n.path.clone())
                .collect();
            archive.selected_paths = all_paths.into_iter().collect();
            archive.context_menu = None;
            cx.notify();
        }
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive {
            archive.selected_paths.clear();
            archive.focused_path = None;
            archive.context_menu = None;
            cx.notify();
        }
    }

    pub fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let next_path = {
            let Some(ref archive) = self.archive else {
                return;
            };
            let rows: Vec<String> = archive
                .visible_rows()
                .into_iter()
                .map(|n| n.path.clone())
                .collect();
            if rows.is_empty() {
                return;
            }
            let current_idx = archive
                .focused_path
                .as_ref()
                .and_then(|fp| rows.iter().position(|p| p == fp));
            let next_idx = match current_idx {
                Some(i) => {
                    let target = i as isize + delta;
                    target.clamp(0, (rows.len() - 1) as isize) as usize
                }
                None => {
                    if delta >= 0 {
                        0
                    } else {
                        rows.len() - 1
                    }
                }
            };
            rows[next_idx].clone()
        };
        self.select_single(next_path, cx);
    }

    pub fn activate_row(&mut self, path: String, cx: &mut Context<Self>) {
        let is_dir = self
            .archive
            .as_ref()
            .and_then(|a| a.tree.node(&path))
            .map(|n| n.is_dir)
            .unwrap_or(false);
        if is_dir {
            if let Some(ref mut archive) = self.archive {
                archive.view_mode = BrowseViewMode::Tree;
                archive.search_query.clear();
            }
            self.navigate_to_folder(path, cx);
        } else {
            self.select_single(path.clone(), cx);
            self.open_entry_with_default_app(path, None, cx);
        }
    }

    /// Extract a single archived file into `/tmp/myzip-open/<stem>-<unique>/` and open it
    /// with the macOS default application via `/usr/bin/open`.
    pub fn open_entry_with_default_app(
        &mut self,
        entry_path: String,
        password_override: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.is_task_running() {
            return;
        }
        let (archive_path, archive_name, file_name, is_encrypted, is_link, cached_pw) = {
            let Some(ref archive) = self.archive else {
                return;
            };
            let Some(node) = archive.tree.node(&entry_path) else {
                return;
            };
            if node.is_dir {
                return;
            }
            let is_hardlink = node
                .entry
                .as_ref()
                .is_some_and(|e| e.hardlink_target.is_some());
            (
                archive.path.clone(),
                archive.archive_file_name(),
                node.name.clone(),
                node.is_encrypted(),
                node.is_symlink() || is_hardlink,
                archive.cached_password.clone(),
            )
        };

        if is_link {
            self.push_toast(
                ToastKind::Warning,
                format!("安全拦截：拒绝外部打开符号链接或硬链接条目（{file_name}）"),
                None,
                cx,
            );
            return;
        }

        let password = password_override.or(cached_pw);
        if is_encrypted && password.is_none() {
            self.show_password_dialog(
                PasswordPurpose::OpenEntryExternal {
                    archive_path,
                    entry_path,
                },
                archive_name.clone(),
                format!("打开「{archive_name}」中的加密文件「{file_name}」需要输入密码"),
                None,
                cx,
            );
            return;
        }

        let Some(service) = self.require_service(cx) else {
            return;
        };

        let dest_dir = build_temp_open_dir(&archive_path);
        let had_password = password.is_some();

        enum OpenExternalErr {
            Archive(ArchiveError),
            Message(String),
        }

        let archive_bg = archive_path.clone();
        let entry_bg = entry_path.clone();
        let file_name_bg = file_name.clone();
        let pw_bg = password.clone();

        cx.spawn(async move |this, cx| {
            let result: Result<PathBuf, OpenExternalErr> = cx
                .background_executor()
                .spawn(async move {
                    if let Err(e) = fs::create_dir_all(&dest_dir) {
                        return Err(OpenExternalErr::Message(format!(
                            "无法创建临时目录：{e}"
                        )));
                    }
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = fs::set_permissions(&dest_dir, fs::Permissions::from_mode(0o700));
                    }

                    let options = ExtractOptions {
                        destination: dest_dir.clone(),
                        mode: ExtractMode::Direct,
                        conflict_policy: ConflictPolicy::Overwrite,
                        selected_paths: Some(vec![entry_bg]),
                        password: pw_bg,
                        exclude_macos_junk: false,
                        preserve_paths: false,
                        validate_paths: true,
                    };

                    if let Err(err) =
                        service.extract_archive(&archive_bg, &options, None, None)
                    {
                        let _ = fs::remove_dir_all(&dest_dir);
                        return Err(OpenExternalErr::Archive(err));
                    }

                    let extracted_file =
                        match validate_extracted_open_file(&dest_dir, &file_name_bg) {
                            Ok(path) => path,
                            Err(msg) => {
                                let _ = fs::remove_dir_all(&dest_dir);
                                return Err(OpenExternalErr::Message(msg));
                            }
                        };

                    let output = Command::new("/usr/bin/open")
                        .arg(&extracted_file)
                        .output()
                        .map_err(|e| {
                            OpenExternalErr::Message(format!(
                                "调用系统默认程序失败：{e}"
                            ))
                        })?;

                    if !output.status.success() {
                        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                        let detail = if stderr.is_empty() {
                            format!("退出码 {:?}", output.status.code())
                        } else {
                            stderr
                        };
                        return Err(OpenExternalErr::Message(format!(
                            "无法使用系统默认应用打开「{file_name_bg}」：{detail}"
                        )));
                    }

                    Ok(extracted_file)
                })
                .await;

            let _ = this.update(cx, |app, cx| match result {
                Ok(_opened_path) => {
                    if let Some(ref mut a) = app.archive
                        && a.path == archive_path
                        && password.is_some()
                    {
                        a.cached_password = password;
                    }
                    app.push_toast(
                        ToastKind::Success,
                        format!("已打开 {file_name}"),
                        None,
                        cx,
                    );
                }
                Err(OpenExternalErr::Archive(ArchiveError::WrongPassword)) => {
                    if let Some(ref mut a) = app.archive
                        && a.path == archive_path
                    {
                        a.cached_password = None;
                    }
                    if !app.is_task_running() {
                        app.show_password_dialog(
                            PasswordPurpose::OpenEntryExternal {
                                archive_path,
                                entry_path,
                            },
                            archive_name.clone(),
                            format!(
                                "打开「{archive_name}」中的加密文件「{file_name}」需要输入密码"
                            ),
                            Some("密码错误，请核对后重新输入。".to_string()),
                            cx,
                        );
                    }
                }
                Err(OpenExternalErr::Archive(ArchiveError::EncryptedHeaderNeedsPassword)) => {
                    if let Some(ref mut a) = app.archive
                        && a.path == archive_path
                    {
                        a.cached_password = None;
                    }
                    if !app.is_task_running() {
                        app.show_password_dialog(
                            PasswordPurpose::OpenEntryExternal {
                                archive_path,
                                entry_path,
                            },
                            archive_name.clone(),
                            format!(
                                "打开「{archive_name}」中的加密文件「{file_name}」需要输入密码"
                            ),
                            had_password.then(|| "密码错误，请核对后重新输入。".to_string()),
                            cx,
                        );
                    }
                }
                Err(OpenExternalErr::Archive(err)) => {
                    app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                }
                Err(OpenExternalErr::Message(msg)) => {
                    app.push_toast(ToastKind::Error, msg, None, cx);
                }
            });
        })
        .detach();
    }

    pub fn open_selected_item(&mut self, cx: &mut Context<Self>) {
        let primary = self
            .archive
            .as_ref()
            .and_then(|a| a.primary_selected_path());
        if let Some(path) = primary {
            self.activate_row(path, cx);
        }
    }

    pub fn set_sort(&mut self, column: SortColumn, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive {
            if archive.sort_column == column {
                archive.sort_direction = archive.sort_direction.toggled();
            } else {
                archive.sort_column = column;
                archive.sort_direction = SortDirection::Ascending;
            }
            cx.notify();
        }
    }

    pub fn set_view_mode(&mut self, mode: BrowseViewMode, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive {
            archive.view_mode = mode;
            archive.context_menu = None;
            cx.notify();
        }
    }

    pub fn set_search_query(&mut self, query: String, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive {
            archive.search_query = query;
            archive.context_menu = None;
            cx.notify();
        }
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive {
            archive.sidebar_visible = !archive.sidebar_visible;
            cx.notify();
        }
    }

    pub fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        let became_visible = if let Some(ref mut archive) = self.archive {
            archive.preview_visible = !archive.preview_visible;
            archive.preview_visible
        } else {
            false
        };
        cx.notify();
        if became_visible {
            self.trigger_preview_for_selected(cx);
        }
    }

    pub fn open_context_menu(
        &mut self,
        position: Point<Pixels>,
        target_path: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut archive) = self.archive {
            if let Some(ref path) = target_path
                && !archive.selected_paths.contains(path)
            {
                archive.selected_paths.clear();
                archive.selected_paths.insert(path.clone());
                archive.selection_anchor = Some(path.clone());
                archive.focused_path = Some(path.clone());
            }
            archive.context_menu = Some(ContextMenuState {
                position,
                target_path,
            });
            cx.notify();
        }
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut archive) = self.archive
            && archive.context_menu.is_some()
        {
            archive.context_menu = None;
            cx.notify();
        }
    }

    pub fn trigger_preview_for_selected(&mut self, cx: &mut Context<Self>) {
        let Some(ref mut archive) = self.archive else {
            return;
        };
        let Some(entry_path) = archive.primary_selected_path() else {
            archive.preview_state = PreviewPaneState::Idle;
            cx.notify();
            return;
        };
        let Some(node) = archive.tree.node(&entry_path).cloned() else {
            archive.preview_state = PreviewPaneState::Idle;
            cx.notify();
            return;
        };

        if node.is_dir {
            archive.preview_state = PreviewPaneState::Directory { node };
            cx.notify();
            return;
        }

        if node.is_encrypted() && archive.cached_password.is_none() {
            archive.preview_state = PreviewPaneState::Encrypted { entry_path, node };
            cx.notify();
            return;
        }

        if node.total_size > DEFAULT_PREVIEW_MAX_BYTES {
            archive.preview_state = PreviewPaneState::TooLargeOrBinary {
                reason: format!(
                    "文件大小超过 {} 快速预览上限，请单独解压后查看。",
                    crate::state::format_bytes(DEFAULT_PREVIEW_MAX_BYTES)
                ),
                node,
            };
            cx.notify();
            return;
        }

        let archive_path = archive.path.clone();
        let password = archive.cached_password.clone();
        archive.preview_state = PreviewPaneState::Loading {
            entry_path: entry_path.clone(),
        };
        cx.notify();

        let Some(service) = self.require_service(cx) else {
            return;
        };

        self.preview_request_seq += 1;
        let req_seq = self.preview_request_seq;

        let had_password = password.is_some();
        cx.spawn(async move |this, cx| {
            let entry_bg = entry_path.clone();
            let archive_bg = archive_path.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    service.extract_entry_for_preview(
                        &archive_bg,
                        &entry_bg,
                        password.as_deref(),
                        Some(DEFAULT_PREVIEW_MAX_BYTES),
                        None,
                    )
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.preview_request_seq != req_seq {
                    return;
                }
                let archive_name = match app.archive.as_mut() {
                    Some(archive) => {
                        let name = archive.archive_file_name();
                        match result {
                            Ok(preview) => {
                                archive.preview_state = PreviewPaneState::Loaded { node, preview };
                                cx.notify();
                                return;
                            }
                            Err(ArchiveError::WrongPassword) => {
                                archive.cached_password = None;
                                archive.preview_state = PreviewPaneState::Encrypted {
                                    entry_path: entry_path.clone(),
                                    node,
                                };
                                Some((name, true))
                            }
                            Err(ArchiveError::EncryptedHeaderNeedsPassword) => {
                                archive.cached_password = None;
                                archive.preview_state = PreviewPaneState::Encrypted {
                                    entry_path: entry_path.clone(),
                                    node,
                                };
                                Some((name, had_password))
                            }
                            Err(ArchiveError::EntryTooLarge { .. }) => {
                                archive.preview_state = PreviewPaneState::TooLargeOrBinary {
                                    node,
                                    reason:
                                        "文件体积超出快速预览上限（16 MB），请单独解压后查看。"
                                            .to_string(),
                                };
                                cx.notify();
                                return;
                            }
                            Err(err) => {
                                archive.preview_state = PreviewPaneState::Error {
                                    entry_path,
                                    message: friendly_error_message(&err),
                                };
                                cx.notify();
                                return;
                            }
                        }
                    }
                    None => return,
                };

                if let Some((name, show_wrong_pw_err)) = archive_name
                    && !app.is_task_running()
                {
                    app.show_password_dialog(
                        PasswordPurpose::PreviewEntry {
                            archive_path,
                            entry_path,
                        },
                        name.clone(),
                        format!("预览「{name}」中的加密文件需要密码"),
                        show_wrong_pw_err
                            .then(|| "密码错误，请核对后重新输入。".to_string()),
                        cx,
                    );
                } else {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn prompt_password_for_preview(&mut self, entry_path: String, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        let Some(ref archive) = self.archive else {
            return;
        };
        let archive_path = archive.path.clone();
        let archive_name = archive.archive_file_name();
        self.show_password_dialog(
            PasswordPurpose::PreviewEntry {
                archive_path,
                entry_path,
            },
            archive_name.clone(),
            format!("预览「{archive_name}」中的加密文件需要密码"),
            None,
            cx,
        );
    }

    // ========================================================================
    // Extraction (Smart Extract + Extract Dialog)
    // ========================================================================

    pub fn trigger_smart_extract(&mut self, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        // From Home view: let the user pick an archive and immediately Smart Extract it!
        if self.view == AppView::Home || self.archive.is_none() {
            let rx = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("选择要智能解压的压缩包".into()),
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(Some(paths))) = rx.await
                    && let Some(path) = paths.into_iter().next()
                {
                    let _ = this.update(cx, |app, cx| {
                        app.trigger_smart_extract_path(path, cx);
                    });
                }
            })
            .detach();
            return;
        }

        // From ArchiveBrowser: follow user preference (`smart_extract_direct`).
        if !self.preferences.smart_extract_direct {
            self.open_extract_dialog(false, cx);
            return;
        }

        let Some(ref archive) = self.archive else {
            return;
        };
        let selected = if archive.selected_count() > 0 {
            Some(archive.selected_paths_sorted())
        } else {
            None
        };
        let job = SmartExtractJob {
            archive_path: archive.path.clone(),
            selected_paths: selected,
            password: archive.cached_password.clone(),
            reveal_in_finder: self.preferences.reveal_after_extract,
            preloaded_entries: Some(archive.entries.clone()),
        };
        self.begin_smart_extract(job, cx);
    }

    pub fn trigger_smart_extract_path(&mut self, archive_path: PathBuf, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        let job = SmartExtractJob {
            archive_path,
            selected_paths: None,
            password: None,
            reveal_in_finder: self.preferences.reveal_after_extract,
            preloaded_entries: None,
        };
        self.begin_smart_extract(job, cx);
    }

    /// 双击压缩包 / 外部系统打开压缩包的统一入口（包括访达「打开方式」、Dock 拖放与系统文件打开）。
    /// - 仅当 MyZip 是该文件类型的系统默认打开程序且偏好为 `SmartExtract` 时：
    ///   - 已有运行窗口（`has_finished_initial_launch`）：后台静默解压（不弹进度/冲突窗、不激活不退出窗口）；
    ///   - 冷启动：隐藏窗口执行智能解压（无冲突/按默认策略完成后退出；需密码/报错时浮现窗口）。
    /// - 否则（包括右键「打开方式 → MyZip」打开非默认类型）：一律打开 ArchiveBrowser 浏览。
    fn open_archive_from_external(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if is_known_archive_path(&path)
            && self.preferences.double_click_archive_action == DoubleClickArchiveAction::SmartExtract
            && is_myzip_default_handler_for_path(&path)
        {
            let dest_dir = path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from(default_downloads_dir()));
            let policy = self.preferences.default_conflict_policy;
            let exclude_junk = self.preferences.exclude_macos_junk;
            let reveal = self.preferences.reveal_after_extract;
            if self.has_finished_initial_launch {
                let options = ExtractOptions {
                    destination: dest_dir,
                    mode: ExtractMode::SmartAuto,
                    conflict_policy: policy,
                    selected_paths: None,
                    password: None,
                    exclude_macos_junk: exclude_junk,
                    preserve_paths: true,
                    validate_paths: true,
                };
                self.run_silent_background_extract(path, options, reveal, cx);
            } else {
                if self.is_task_running() {
                    return;
                }
                self.launch_smart_extract(
                    path,
                    dest_dir,
                    None,
                    None,
                    policy,
                    exclude_junk,
                    reveal,
                    cx,
                );
            }
        } else {
            self.open_archive_path(path, None, cx);
        }
    }

    /// 双击压缩包助手派发入口（`myzip://double-click?path=...`）。
    /// 助手以 `activates = NO` 派发，不激活主程序；按偏好决定静默解压或正常浏览。
    pub fn handle_double_click_archive(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if is_known_archive_path(&path)
            && self.preferences.double_click_archive_action == DoubleClickArchiveAction::SmartExtract
        {
            let dest_dir = path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from(default_downloads_dir()));
            let policy = self.preferences.default_conflict_policy;
            let exclude_junk = self.preferences.exclude_macos_junk;
            let reveal = self.preferences.reveal_after_extract;
            if self.has_finished_initial_launch {
                let options = ExtractOptions {
                    destination: dest_dir,
                    mode: ExtractMode::SmartAuto,
                    conflict_policy: policy,
                    selected_paths: None,
                    password: None,
                    exclude_macos_junk: exclude_junk,
                    preserve_paths: true,
                    validate_paths: true,
                };
                self.run_silent_background_extract(path, options, reveal, cx);
            } else {
                self.launch_smart_extract(
                    path,
                    dest_dir,
                    None,
                    None,
                    policy,
                    exclude_junk,
                    reveal,
                    cx,
                );
            }
        } else {
            self.open_archive_path(path, None, cx);
        }
    }

    /// 智能解压统一入口：先在后台检测目标位置同名文件冲突。
    /// 无冲突直接解压（零打扰），有冲突弹出「覆盖 / 跳过」确认弹窗，加密文件头先走密码弹窗。
    fn begin_smart_extract(&mut self, job: SmartExtractJob, cx: &mut Context<Self>) {
        let Some(service) = self.require_service(cx) else {
            self.pending_extract_queue.clear();
            return;
        };
        let dest_dir = job
            .archive_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(default_downloads_dir()));
        let exclude_junk = self.preferences.exclude_macos_junk;
        let archive_name = job
            .archive_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive")
            .to_string();

        self.active_text_field = None;
        self.modal = Some(ActiveModal::Progress(ProgressSheetState {
            title: format!("正在检查 {archive_name} 的解压目标位置…"),
            is_smart_extract: true,
            phase: Some(myzip_core::ProgressPhase::Listing),
            percent: 0.0,
            indeterminate: true,
            current_file: None,
            processed_items: None,
            started_at: Instant::now(),
            cancelling: false,
            cancel_token: CancelToken::new(),
        }));
        cx.notify();

        let path_bg = job.archive_path.clone();
        let password_bg = job.password.clone();
        let selected_bg = job.selected_paths.clone();
        let dest_bg = dest_dir.clone();
        let preloaded = job.preloaded_entries.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let entries = match preloaded {
                        Some(entries) => entries,
                        None => service.list_archive(&path_bg, password_bg.as_deref())?.entries,
                    };
                    Ok::<_, ArchiveError>(detect_extract_conflicts(
                        &path_bg,
                        &entries,
                        &dest_bg,
                        ExtractMode::SmartAuto,
                        selected_bg.as_deref(),
                        exclude_junk,
                    ))
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                // 用户在检查期间点了取消：放弃本次解压及后续队列。
                if matches!(&app.modal, Some(ActiveModal::Progress(p)) if p.cancelling) {
                    app.modal = None;
                    app.pending_extract_queue.clear();
                    cx.notify();
                    return;
                }
                app.modal = None;

                match result {
                    Ok((decision, conflicts)) => {
                        if conflicts.is_empty() {
                            app.launch_smart_extract(
                                job.archive_path,
                                dest_dir,
                                job.selected_paths,
                                job.password,
                                app.preferences.default_conflict_policy,
                                exclude_junk,
                                job.reveal_in_finder,
                                cx,
                            );
                        } else {
                            let remaining_archives = std::mem::take(&mut app.pending_extract_queue)
                                .into_iter()
                                .map(|(path, _)| path)
                                .collect();
                            app.modal = Some(ActiveModal::Conflict(ConflictDialogState {
                                archive_path: job.archive_path,
                                archive_name,
                                dest_dir,
                                target_output_dir: decision.target_dir,
                                conflicts,
                                selected_paths: job.selected_paths,
                                password: job.password,
                                reveal_in_finder: job.reveal_in_finder,
                                exclude_macos_junk: exclude_junk,
                                remaining_archives,
                            }));
                            app.ensure_window_visible(cx);
                            cx.notify();
                        }
                    }
                    Err(err @ (ArchiveError::EncryptedHeaderNeedsPassword
                    | ArchiveError::WrongPassword)) => {
                        let wrong = matches!(err, ArchiveError::WrongPassword);
                        app.show_password_dialog(
                            PasswordPurpose::SmartExtractUnlock {
                                archive_path: job.archive_path,
                                selected_paths: job.selected_paths,
                                reveal_in_finder: job.reveal_in_finder,
                            },
                            archive_name.clone(),
                            format!("解压「{archive_name}」需要输入密码"),
                            wrong.then(|| "密码错误，请核对后重新输入。".to_string()),
                            cx,
                        );
                    }
                    Err(err) => {
                        app.pending_extract_queue.clear();
                        app.ensure_window_visible(cx);
                        app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// 以指定冲突策略真正执行智能解压。
    #[allow(clippy::too_many_arguments)]
    fn launch_smart_extract(
        &mut self,
        archive_path: PathBuf,
        dest_dir: PathBuf,
        selected_paths: Option<Vec<String>>,
        password: Option<String>,
        conflict_policy: ConflictPolicy,
        exclude_macos_junk: bool,
        reveal_in_finder: bool,
        cx: &mut Context<Self>,
    ) {
        let options = ExtractOptions {
            destination: dest_dir,
            mode: ExtractMode::SmartAuto,
            conflict_policy,
            selected_paths,
            password,
            exclude_macos_junk,
            preserve_paths: true,
            validate_paths: true,
        };
        self.run_extract(archive_path, options, reveal_in_finder, true, cx);
    }

    /// 冲突弹窗「覆盖 / 跳过已存在」的回调：关闭弹窗并按所选策略立即智能解压。
    pub fn resolve_conflict_dialog(&mut self, policy: ConflictPolicy, cx: &mut Context<Self>) {
        let Some(ActiveModal::Conflict(dialog)) = self.modal.take() else {
            return;
        };
        self.active_text_field = None;
        // 访达多选场景：后续压缩包继续按同样的智能解压流程逐个处理。
        self.pending_extract_queue = dialog
            .remaining_archives
            .into_iter()
            .map(|p| (p, ExtractMode::SmartAuto))
            .collect();
        let reveal = dialog.reveal_in_finder && self.pending_extract_queue.is_empty();
        self.launch_smart_extract(
            dialog.archive_path,
            dialog.dest_dir,
            dialog.selected_paths,
            dialog.password,
            policy,
            dialog.exclude_macos_junk,
            reveal,
            cx,
        );
    }

    pub fn open_extract_dialog(&mut self, selected_only: bool, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        let Some(ref archive) = self.archive else {
            self.push_toast(ToastKind::Info, "请先打开一个压缩包。", None, cx);
            return;
        };
        let destination = archive
            .path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(crate::state::default_downloads_dir);
        let selected_paths = archive.selected_paths_sorted();
        let has_selection = !selected_paths.is_empty();
        let needs_password = archive.info.is_encrypted && archive.cached_password.is_none();

        let dialog = ExtractDialogState {
            archive_path: archive.path.clone(),
            archive_name: archive.archive_file_name(),
            entries: archive.entries.clone(),
            destination,
            mode: self.preferences.default_extract_mode,
            conflict_policy: self.preferences.default_conflict_policy,
            selected_only: selected_only && has_selection,
            selected_paths,
            total_entry_count: archive.entries.len(),
            password: archive.cached_password.clone().unwrap_or_default(),
            show_password: false,
            needs_password,
            reveal_in_finder: self.preferences.reveal_after_extract,
            exclude_macos_junk: self.preferences.exclude_macos_junk,
            error_message: None,
        };

        self.active_text_field = None;
        self.modal = Some(ActiveModal::Extract(dialog));
        cx.notify();
    }

    pub fn pick_extract_destination(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择解压目标文件夹".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dir) = paths.into_iter().next()
            {
                let _ = this.update(cx, |app, cx| {
                    if let Some(ActiveModal::Extract(ref mut dialog)) = app.modal {
                        dialog.destination = dir.to_string_lossy().to_string();
                        dialog.error_message = None;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn submit_extract_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(ActiveModal::Extract(dialog)) = self.modal.clone() else {
            return;
        };
        let dest_str = expand_tilde(&dialog.destination);
        if dest_str.is_empty() {
            if let Some(ActiveModal::Extract(ref mut d)) = self.modal {
                d.error_message = Some("请选择或输入有效的目标文件夹路径。".to_string());
            }
            cx.notify();
            return;
        }
        let selected_paths = if dialog.selected_only && !dialog.selected_paths.is_empty() {
            Some(dialog.selected_paths)
        } else {
            None
        };
        let password = if dialog.password.is_empty() {
            None
        } else {
            Some(dialog.password)
        };
        let options = ExtractOptions {
            destination: PathBuf::from(dest_str),
            mode: dialog.mode,
            conflict_policy: dialog.conflict_policy,
            selected_paths,
            password,
            exclude_macos_junk: dialog.exclude_macos_junk,
            preserve_paths: true,
            validate_paths: true,
        };
        let is_smart = dialog.mode == ExtractMode::SmartAuto;
        self.run_extract(
            dialog.archive_path,
            options,
            dialog.reveal_in_finder,
            is_smart,
            cx,
        );
    }

    pub fn extract_single_entry_to_picker(&mut self, entry_path: String, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        let Some(ref archive) = self.archive else {
            return;
        };
        let archive_path = archive.path.clone();
        let password = archive.cached_password.clone();
        let is_dir = archive
            .tree
            .node(&entry_path)
            .map(|n| n.is_dir)
            .unwrap_or(false);
        let conflict = self.preferences.default_conflict_policy;
        let exclude_junk = self.preferences.exclude_macos_junk;
        let reveal = self.preferences.reveal_after_extract;

        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择保存该项目的文件夹".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dest) = paths.into_iter().next()
            {
                let _ = this.update(cx, |app, cx| {
                    let options = ExtractOptions {
                        destination: dest,
                        mode: ExtractMode::Direct,
                        conflict_policy: conflict,
                        selected_paths: Some(vec![entry_path]),
                        password,
                        exclude_macos_junk: exclude_junk,
                        preserve_paths: is_dir,
                        validate_paths: true,
                    };
                    app.run_extract(archive_path, options, reveal, false, cx);
                });
            }
        })
        .detach();
    }

    fn run_extract(
        &mut self,
        archive_path: PathBuf,
        options: ExtractOptions,
        reveal_in_finder: bool,
        is_smart: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.require_service(cx) else {
            return;
        };
        let archive_name = archive_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive")
            .to_string();
        // 仅「解压全部文件」成功后自动关闭窗口；仅选中项/单文件解压不关窗。
        let close_on_complete = options.selected_paths.is_none();

        let cancel_token = CancelToken::new();
        let latest_progress: Arc<Mutex<Option<ProgressEvent>>> = Arc::new(Mutex::new(None));
        let done_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));

        self.active_text_field = None;
        self.modal = Some(ActiveModal::Progress(ProgressSheetState {
            title: format!("正在解压 {archive_name}…"),
            is_smart_extract: is_smart,
            phase: Some(myzip_core::ProgressPhase::Extracting),
            percent: 0.0,
            indeterminate: true,
            current_file: None,
            processed_items: None,
            started_at: Instant::now(),
            cancelling: false,
            cancel_token: cancel_token.clone(),
        }));
        cx.notify();

        self.spawn_progress_poller(latest_progress.clone(), done_flag.clone(), cx);

        let archive_bg = archive_path.clone();
        let options_bg = options.clone();
        let progress_sink = latest_progress.clone();
        let done_bg = done_flag.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut on_progress = |ev: ProgressEvent| {
                        if let Ok(mut guard) = progress_sink.lock() {
                            *guard = Some(ev);
                        }
                    };
                    let res = service.extract_archive(
                        &archive_bg,
                        &options_bg,
                        Some(&mut on_progress),
                        Some(&cancel_token),
                    );
                    done_bg.store(true, std::sync::atomic::Ordering::SeqCst);
                    res
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.modal = None;
                match result {
                    Ok(extract_res) => {
                        if let Some(ref mut a) = app.archive
                            && a.path == archive_path
                            && options.password.is_some()
                        {
                            a.cached_password = options.password.clone();
                        }
                        let has_more_queued = !app.pending_extract_queue.is_empty();
                        let will_close = close_on_complete && !has_more_queued;
                        if reveal_in_finder {
                            if will_close {
                                // 退出前同步触发 Finder 定位，避免随进程退出丢失请求。
                                let _ = Command::new("/usr/bin/open")
                                    .arg("-R")
                                    .arg(&extract_res.output_dir)
                                    .status();
                            } else {
                                app.reveal_in_finder(&extract_res.output_dir, cx);
                            }
                        }
                        let msg = format!(
                            "解压完成，已输出至 {}",
                            shorten_home_path(&extract_res.output_dir)
                        );
                        app.push_toast(
                            ToastKind::Success,
                            msg,
                            Some(extract_res.output_dir),
                            cx,
                        );
                        if has_more_queued {
                            app.drain_next_queued_extract(cx);
                        } else if will_close {
                            app.modal = None;
                            app.active_text_field = None;
                            app.pending_extract_queue.clear();
                            cx.quit();
                        }
                    }
                    Err(ArchiveError::EncryptedHeaderNeedsPassword) => {
                        app.show_password_dialog(
                            PasswordPurpose::ExtractArchive {
                                archive_path,
                                options,
                                reveal_in_finder,
                                silent_background: false,
                            },
                            archive_name.clone(),
                            format!("解压「{archive_name}」需要输入密码"),
                            None,
                            cx,
                        );
                    }
                    Err(ArchiveError::WrongPassword) => {
                        let had_pw = options.password.is_some();
                        app.show_password_dialog(
                            PasswordPurpose::ExtractArchive {
                                archive_path,
                                options,
                                reveal_in_finder,
                                silent_background: false,
                            },
                            archive_name.clone(),
                            format!("解压「{archive_name}」需要输入密码"),
                            if had_pw {
                                Some("密码错误，请核对后重新输入。".to_string())
                            } else {
                                None
                            },
                            cx,
                        );
                    }
                    Err(ArchiveError::Cancelled) => {
                        app.pending_extract_queue.clear();
                        app.ensure_window_visible(cx);
                        app.push_toast(
                            ToastKind::Info,
                            friendly_error_message(&ArchiveError::Cancelled),
                            None,
                            cx,
                        );
                    }
                    Err(err) => {
                        app.pending_extract_queue.clear();
                        app.ensure_window_visible(cx);
                        app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                    }
                }
            });
        })
        .detach();
    }

    // ========================================================================
    // Compression / Add / Delete
    // ========================================================================

    pub fn open_compress_dialog(&mut self, initial_sources: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        self.ensure_window_visible(cx);
        let dialog = CompressDialogState::new(initial_sources, &self.preferences);
        self.active_text_field = None;
        self.modal = Some(ActiveModal::Compress(dialog));
        cx.notify();
    }

    pub fn compress_add_files(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("选择要压缩的文件".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |app, cx| {
                    app.append_compress_sources(paths, cx);
                });
            }
        })
        .detach();
    }

    pub fn compress_add_folders(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("选择要压缩的文件夹".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |app, cx| {
                    app.append_compress_sources(paths, cx);
                });
            }
        })
        .detach();
    }

    fn append_compress_sources(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if let Some(ActiveModal::Compress(ref mut dialog)) = self.modal {
            let was_empty = dialog.sources.is_empty();
            for p in paths {
                if !dialog.sources.contains(&p) {
                    dialog.sources.push(p);
                }
            }
            if was_empty && !dialog.sources.is_empty() {
                if let Some(parent) = dialog.sources[0].parent() {
                    dialog.output_dir = parent.to_string_lossy().to_string();
                }
                if dialog.sources.len() == 1
                    && let Some(stem) = dialog.sources[0].file_stem().and_then(|s| s.to_str())
                    && !stem.is_empty()
                {
                    dialog.output_name = format!("{}.{}", stem, dialog.format.extension());
                }
            }
            dialog.error_message = None;
            cx.notify();
        }
    }

    pub fn compress_pick_output_dir(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择压缩包保存位置".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dir) = paths.into_iter().next()
            {
                let _ = this.update(cx, |app, cx| {
                    if let Some(ActiveModal::Compress(ref mut dialog)) = app.modal {
                        dialog.output_dir = dir.to_string_lossy().to_string();
                        dialog.error_message = None;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn compress_remove_source(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(ActiveModal::Compress(ref mut dialog)) = self.modal
            && index < dialog.sources.len()
        {
            dialog.sources.remove(index);
            cx.notify();
        }
    }

    pub fn compress_clear_sources(&mut self, cx: &mut Context<Self>) {
        if let Some(ActiveModal::Compress(ref mut dialog)) = self.modal {
            dialog.sources.clear();
            cx.notify();
        }
    }

    pub fn compress_set_format(&mut self, format: ArchiveFormat, cx: &mut Context<Self>) {
        if let Some(ActiveModal::Compress(ref mut dialog)) = self.modal {
            dialog.apply_format(format);
            cx.notify();
        }
    }

    pub fn submit_compress_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(ActiveModal::Compress(dialog)) = self.modal.clone() else {
            return;
        };
        if dialog.sources.is_empty() {
            if let Some(ActiveModal::Compress(ref mut d)) = self.modal {
                d.error_message = Some("请至少添加一个待压缩的文件或文件夹。".to_string());
            }
            cx.notify();
            return;
        }
        if dialog.passwords_mismatch() {
            if let Some(ActiveModal::Compress(ref mut d)) = self.modal {
                d.error_message = Some("两次输入的密码不一致，请核对。".to_string());
            }
            cx.notify();
            return;
        }

        let Some(service) = self.require_service(cx) else {
            return;
        };

        let output_path = dialog.resolved_output_path();
        let output_name = output_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Archive")
            .to_string();

        let password = if dialog.format.supports_encryption() && !dialog.password.is_empty() {
            Some(dialog.password.clone())
        } else {
            None
        };
        let options = CompressOptions {
            format: dialog.format.clone(),
            level: dialog.level,
            password: password.clone(),
            encrypt_headers: dialog.format.supports_header_encryption()
                && password.is_some()
                && dialog.encrypt_headers,
            use_aes256: true,
            split_volume: dialog.split_preset.to_7z_value(&dialog.custom_split),
            exclude_macos_junk: dialog.exclude_macos_junk,
            threads: None,
            solid: if dialog.format == ArchiveFormat::SevenZ {
                Some(dialog.solid)
            } else {
                None
            },
            store_symlinks: false,
        };

        let cancel_token = CancelToken::new();
        let latest_progress: Arc<Mutex<Option<ProgressEvent>>> = Arc::new(Mutex::new(None));
        let done_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));

        self.active_text_field = None;
        self.modal = Some(ActiveModal::Progress(ProgressSheetState {
            title: format!("正在创建 {output_name}…"),
            is_smart_extract: false,
            phase: Some(myzip_core::ProgressPhase::Compressing),
            percent: 0.0,
            indeterminate: true,
            current_file: None,
            processed_items: None,
            started_at: Instant::now(),
            cancelling: false,
            cancel_token: cancel_token.clone(),
        }));
        cx.notify();

        self.spawn_progress_poller(latest_progress.clone(), done_flag.clone(), cx);

        let sources = dialog.sources;
        let out_bg = output_path.clone();
        let progress_sink = latest_progress.clone();
        let done_bg = done_flag.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut on_progress = |ev: ProgressEvent| {
                        if let Ok(mut guard) = progress_sink.lock() {
                            *guard = Some(ev);
                        }
                    };
                    let res = service.create_archive(
                        &sources,
                        &out_bg,
                        &options,
                        Some(&mut on_progress),
                        Some(&cancel_token),
                    );
                    done_bg.store(true, std::sync::atomic::Ordering::SeqCst);
                    res
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.modal = None;
                match result {
                    Ok(created_path) => {
                        let msg = format!("已创建压缩包：{}", shorten_home_path(&created_path));
                        app.push_toast(
                            ToastKind::Success,
                            msg,
                            Some(created_path.clone()),
                            cx,
                        );
                        if created_path.exists() {
                            app.open_archive_path(created_path, password, cx);
                        }
                    }
                    Err(ArchiveError::Cancelled) => {
                        app.push_toast(
                            ToastKind::Info,
                            friendly_error_message(&ArchiveError::Cancelled),
                            None,
                            cx,
                        );
                    }
                    Err(err) => {
                        app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn trigger_add_files_to_open_archive(&mut self, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        let Some(ref archive) = self.archive else {
            return;
        };
        if !archive.can_modify_in_place() {
            self.push_toast(
                ToastKind::Warning,
                "该压缩包格式不支持直接添加文件（仅 7Z / ZIP / TAR 支持原地修改）。",
                None,
                cx,
            );
            return;
        }
        let archive_path = archive.path.clone();
        let password = archive.cached_password.clone();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("选择要添加到压缩包的文件或文件夹".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let _ = this.update(cx, |app, cx| {
                    app.run_add_entries(archive_path, paths, password, cx);
                });
            }
        })
        .detach();
    }

    fn run_add_entries(
        &mut self,
        archive_path: PathBuf,
        sources: Vec<PathBuf>,
        password: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.require_service(cx) else {
            return;
        };
        let count = sources.len();
        let exclude_junk = self.preferences.exclude_macos_junk;
        let cancel_token = CancelToken::new();
        let latest_progress: Arc<Mutex<Option<ProgressEvent>>> = Arc::new(Mutex::new(None));
        let done_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));

        self.active_text_field = None;
        self.modal = Some(ActiveModal::Progress(ProgressSheetState {
            title: format!("正在添加 {count} 个项目…"),
            is_smart_extract: false,
            phase: Some(myzip_core::ProgressPhase::Updating),
            percent: 0.0,
            indeterminate: true,
            current_file: None,
            processed_items: None,
            started_at: Instant::now(),
            cancelling: false,
            cancel_token: cancel_token.clone(),
        }));
        cx.notify();

        self.spawn_progress_poller(latest_progress.clone(), done_flag.clone(), cx);

        let path_bg = archive_path.clone();
        let sources_bg = sources.clone();
        let pw_bg = password.clone();
        let progress_sink = latest_progress.clone();
        let done_bg = done_flag.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut on_progress = |ev: ProgressEvent| {
                        if let Ok(mut guard) = progress_sink.lock() {
                            *guard = Some(ev);
                        }
                    };
                    let res = service.add_entries(
                        &path_bg,
                        &sources_bg,
                        pw_bg.as_deref(),
                        exclude_junk,
                        Some(&mut on_progress),
                        Some(&cancel_token),
                    );
                    done_bg.store(true, std::sync::atomic::Ordering::SeqCst);
                    res
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.modal = None;
                match result {
                    Ok(()) => {
                        app.push_toast(
                            ToastKind::Success,
                            format!("已添加 {count} 个项目到压缩包"),
                            None,
                            cx,
                        );
                        app.reload_open_archive(cx);
                    }
                    Err(ArchiveError::WrongPassword)
                    | Err(ArchiveError::EncryptedHeaderNeedsPassword) => {
                        let name = archive_path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("archive")
                            .to_string();
                        app.show_password_dialog(
                            PasswordPurpose::AddEntries {
                                archive_path,
                                sources,
                            },
                            name.clone(),
                            format!("向加密压缩包「{name}」添加文件需要密码"),
                            password.map(|_| "密码错误，请重新输入。".to_string()),
                            cx,
                        );
                    }
                    Err(err) => {
                        app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn prompt_delete_selected(&mut self, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        let Some(ref archive) = self.archive else {
            return;
        };
        if !archive.can_modify_in_place() {
            self.push_toast(
                ToastKind::Warning,
                "该压缩包格式不支持直接删除条目。",
                None,
                cx,
            );
            return;
        }
        let selected = archive.selected_paths_sorted();
        if selected.is_empty() {
            return;
        }
        self.active_text_field = None;
        self.modal = Some(ActiveModal::DeleteConfirm(DeleteConfirmState {
            entry_paths: selected,
        }));
        cx.notify();
    }

    pub fn confirm_delete_entries(&mut self, cx: &mut Context<Self>) {
        let Some(ActiveModal::DeleteConfirm(confirm)) = self.modal.clone() else {
            return;
        };
        let Some(ref archive) = self.archive else {
            self.modal = None;
            return;
        };
        let archive_path = archive.path.clone();
        let password = archive.cached_password.clone();
        self.run_delete_entries(archive_path, confirm.entry_paths, password, cx);
    }

    fn run_delete_entries(
        &mut self,
        archive_path: PathBuf,
        entry_paths: Vec<String>,
        password: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.require_service(cx) else {
            return;
        };
        let count = entry_paths.len();
        let cancel_token = CancelToken::new();
        let latest_progress: Arc<Mutex<Option<ProgressEvent>>> = Arc::new(Mutex::new(None));
        let done_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));

        self.modal = Some(ActiveModal::Progress(ProgressSheetState {
            title: format!("正在删除 {count} 个项目…"),
            is_smart_extract: false,
            phase: Some(myzip_core::ProgressPhase::Deleting),
            percent: 0.0,
            indeterminate: true,
            current_file: None,
            processed_items: None,
            started_at: Instant::now(),
            cancelling: false,
            cancel_token: cancel_token.clone(),
        }));
        cx.notify();

        self.spawn_progress_poller(latest_progress.clone(), done_flag.clone(), cx);

        let path_bg = archive_path.clone();
        let entries_bg = entry_paths.clone();
        let pw_bg = password.clone();
        let progress_sink = latest_progress.clone();
        let done_bg = done_flag.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut on_progress = |ev: ProgressEvent| {
                        if let Ok(mut guard) = progress_sink.lock() {
                            *guard = Some(ev);
                        }
                    };
                    let res = service.delete_entries(
                        &path_bg,
                        &entries_bg,
                        pw_bg.as_deref(),
                        Some(&mut on_progress),
                        Some(&cancel_token),
                    );
                    done_bg.store(true, std::sync::atomic::Ordering::SeqCst);
                    res
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.modal = None;
                match result {
                    Ok(()) => {
                        app.push_toast(
                            ToastKind::Success,
                            format!("已从压缩包中删除 {count} 个项目"),
                            None,
                            cx,
                        );
                        app.reload_open_archive(cx);
                    }
                    Err(ArchiveError::WrongPassword)
                    | Err(ArchiveError::EncryptedHeaderNeedsPassword) => {
                        let name = archive_path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("archive")
                            .to_string();
                        app.show_password_dialog(
                            PasswordPurpose::DeleteEntries {
                                archive_path,
                                entry_paths,
                            },
                            name.clone(),
                            format!("修改加密压缩包「{name}」需要密码"),
                            password.map(|_| "密码错误，请重新输入。".to_string()),
                            cx,
                        );
                    }
                    Err(err) => {
                        app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                    }
                }
            });
        })
        .detach();
    }

    // ========================================================================
    // Test / Info / Settings / Password / Progress Cancellation
    // ========================================================================

    pub fn run_test_archive(&mut self, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        let Some(ref archive) = self.archive else {
            return;
        };
        let path = archive.path.clone();
        let password = archive.cached_password.clone();
        self.run_test_archive_with_password(path, password, cx);
    }

    fn run_test_archive_with_password(
        &mut self,
        archive_path: PathBuf,
        password: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.require_service(cx) else {
            return;
        };
        let archive_name = archive_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive")
            .to_string();

        let started_at = Instant::now();
        let cancel_token = CancelToken::new();
        let latest_progress: Arc<Mutex<Option<ProgressEvent>>> = Arc::new(Mutex::new(None));
        let done_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));

        self.active_text_field = None;
        self.modal = Some(ActiveModal::Progress(ProgressSheetState {
            title: format!("正在测试 {archive_name} 的完整性…"),
            is_smart_extract: false,
            phase: Some(myzip_core::ProgressPhase::Testing),
            percent: 0.0,
            indeterminate: true,
            current_file: None,
            processed_items: None,
            started_at,
            cancelling: false,
            cancel_token: cancel_token.clone(),
        }));
        cx.notify();

        self.spawn_progress_poller(latest_progress.clone(), done_flag.clone(), cx);

        let path_bg = archive_path.clone();
        let pw_bg = password.clone();
        let progress_sink = latest_progress.clone();
        let done_bg = done_flag.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut on_progress = |ev: ProgressEvent| {
                        if let Ok(mut guard) = progress_sink.lock() {
                            *guard = Some(ev);
                        }
                    };
                    let res = service.test_archive(
                        &path_bg,
                        pw_bg.as_deref(),
                        Some(&mut on_progress),
                        Some(&cancel_token),
                    );
                    done_bg.store(true, std::sync::atomic::Ordering::SeqCst);
                    res
                })
                .await;

            let elapsed = started_at.elapsed();
            let _ = this.update(cx, |app, cx| {
                app.modal = None;
                match result {
                    Ok(test_res) => {
                        if let Some(ref mut a) = app.archive
                            && a.path == archive_path
                            && password.is_some()
                        {
                            a.cached_password = password;
                        }
                        app.modal = Some(ActiveModal::Info(InfoDialogMode::TestResult {
                            result: test_res,
                            elapsed,
                        }));
                        cx.notify();
                    }
                    Err(ArchiveError::WrongPassword)
                    | Err(ArchiveError::EncryptedHeaderNeedsPassword) => {
                        let had_pw = password.is_some();
                        app.show_password_dialog(
                            PasswordPurpose::TestArchive(archive_path),
                            archive_name.clone(),
                            format!("测试加密压缩包「{archive_name}」需要输入密码"),
                            if had_pw {
                                Some("密码错误，请核对后重新输入。".to_string())
                            } else {
                                None
                            },
                            cx,
                        );
                    }
                    Err(ArchiveError::Cancelled) => {
                        app.push_toast(
                            ToastKind::Info,
                            friendly_error_message(&ArchiveError::Cancelled),
                            None,
                            cx,
                        );
                    }
                    Err(err) => {
                        app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn open_info_dialog(&mut self, cx: &mut Context<Self>) {
        if self.is_task_running() || self.archive.is_none() {
            return;
        }
        self.active_text_field = None;
        self.modal = Some(ActiveModal::Info(InfoDialogMode::ArchiveProperties));
        cx.notify();
    }

    pub fn open_settings_dialog(&mut self, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        self.active_text_field = None;
        self.modal = Some(ActiveModal::Settings(SettingsDialogState::default()));
        self.refresh_finder_extension_status(cx);
        self.refresh_default_archive_handler_status(cx);
        cx.notify();
    }

    pub fn open_about_dialog(&mut self, cx: &mut Context<Self>) {
        if self.is_task_running() {
            return;
        }
        self.active_text_field = None;
        self.modal = Some(ActiveModal::About);
        cx.notify();
    }

    fn show_password_dialog(
        &mut self,
        purpose: PasswordPurpose,
        archive_name: String,
        subtitle: String,
        error_message: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.ensure_window_visible(cx);
        self.modal = Some(ActiveModal::Password(PasswordDialogState {
            purpose,
            archive_name,
            subtitle,
            password: String::new(),
            show_password: false,
            error_message,
        }));
        self.active_text_field = Some(TextFieldId::PasswordDialog);
        self.text_field_select_all = false;
        cx.notify();
    }

    pub fn submit_password_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(ActiveModal::Password(dialog)) = self.modal.clone() else {
            return;
        };
        if dialog.password.is_empty() {
            if let Some(ActiveModal::Password(ref mut d)) = self.modal {
                d.error_message = Some("请输入密码。".to_string());
            }
            cx.notify();
            return;
        }

        let pw = dialog.password;
        self.modal = None;
        self.active_text_field = None;

        match dialog.purpose {
            PasswordPurpose::OpenArchive(path) => {
                self.open_archive_path(path, Some(pw), cx);
            }
            PasswordPurpose::ExtractArchive {
                archive_path,
                mut options,
                reveal_in_finder,
                silent_background,
            } => {
                options.password = Some(pw);
                if silent_background {
                    self.run_silent_background_extract(archive_path, options, reveal_in_finder, cx);
                } else {
                    let is_smart = options.mode == ExtractMode::SmartAuto;
                    self.run_extract(archive_path, options, reveal_in_finder, is_smart, cx);
                }
            }
            PasswordPurpose::TestArchive(path) => {
                self.run_test_archive_with_password(path, Some(pw), cx);
            }
            PasswordPurpose::PreviewEntry {
                archive_path,
                entry_path,
            } => {
                if let Some(ref mut archive) = self.archive
                    && archive.path == archive_path
                {
                    archive.cached_password = Some(pw);
                    archive.selected_paths.clear();
                    archive.selected_paths.insert(entry_path.clone());
                    archive.focused_path = Some(entry_path);
                }
                self.trigger_preview_for_selected(cx);
            }
            PasswordPurpose::OpenEntryExternal {
                archive_path,
                entry_path,
            } => {
                if let Some(ref archive) = self.archive
                    && archive.path == archive_path
                {
                    self.open_entry_with_default_app(entry_path, Some(pw), cx);
                }
            }
            PasswordPurpose::SmartExtractUnlock {
                archive_path,
                selected_paths,
                reveal_in_finder,
            } => {
                self.begin_smart_extract(
                    SmartExtractJob {
                        archive_path,
                        selected_paths,
                        password: Some(pw),
                        reveal_in_finder,
                        preloaded_entries: None,
                    },
                    cx,
                );
            }
            PasswordPurpose::AddEntries {
                archive_path,
                sources,
            } => {
                self.run_add_entries(archive_path, sources, Some(pw), cx);
            }
            PasswordPurpose::DeleteEntries {
                archive_path,
                entry_paths,
            } => {
                self.run_delete_entries(archive_path, entry_paths, Some(pw), cx);
            }
        }
    }

    pub fn cancel_active_task(&mut self, cx: &mut Context<Self>) {
        if let Some(ActiveModal::Progress(ref mut progress)) = self.modal
            && !progress.cancelling
        {
            progress.cancelling = true;
            progress.cancel_token.cancel();
            cx.notify();
        }
    }

    pub fn dismiss_modal(&mut self, cx: &mut Context<Self>) {
        // Don't silently dismiss an active background task; trigger cooperative cancel instead.
        if matches!(self.modal, Some(ActiveModal::Progress(_))) {
            self.cancel_active_task(cx);
            return;
        }
        self.modal = None;
        self.active_text_field = None;
        self.text_field_select_all = false;
        self.pending_post_open = PostOpenAction::None;
        // 取消密码/冲突弹窗时同时放弃访达多选的后续解压队列。
        self.pending_extract_queue.clear();
        cx.notify();
    }

    // ========================================================================
    // Finder Context Menu Extension & Custom URL (`myzip://finder?...`)
    // ========================================================================

    pub fn toggle_finder_menu_item(&mut self, id: FinderMenuItemId, cx: &mut Context<Self>) {
        self.preferences.finder_menu.toggle(id);
        self.preferences.save();
        cx.notify();
    }

    pub fn set_all_finder_menu_items(&mut self, enable: bool, cx: &mut Context<Self>) {
        self.preferences.finder_menu.set_all(enable);
        self.preferences.save();
        cx.notify();
    }

    pub fn reset_finder_menu_defaults(&mut self, cx: &mut Context<Self>) {
        self.preferences.finder_menu.reset_defaults();
        self.preferences.save();
        cx.notify();
    }

    pub fn refresh_finder_extension_status(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { FinderExtensionStatus::detect() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.finder_extension_status = status;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_default_archive_handler_status(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { DefaultArchiveToolStatus::detect() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.default_archive_tool_status = status;
                cx.notify();
            });
        })
        .detach();
    }

    /// Set MyZip (preferring the embedded background helper) as the system default archive
    /// handler. Invoked only from the Settings "设为默认压缩工具" button.
    /// LaunchServices writes are asynchronous and may show a system confirmation prompt;
    /// poll read-only status afterwards without re-issuing writes.
    pub fn set_as_default_archive_tool(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let expect_helper = preferred_archive_handler_bundle_id() == MYZIP_HELPER_BUNDLE_ID;
            let result = cx
                .background_executor()
                .spawn(async move { register_myzip_as_default_archive_handler() })
                .await;

            let (status, toast_kind, toast_msg) = match result {
                Ok(utis) => {
                    let mut status = cx
                        .background_executor()
                        .spawn(async move { DefaultArchiveToolStatus::detect() })
                        .await;
                    for _ in 0..25 {
                        if status.is_default && (!expect_helper || status.uses_helper) {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(400))
                            .await;
                        status = cx
                            .background_executor()
                            .spawn(async move { DefaultArchiveToolStatus::detect() })
                            .await;
                    }
                    let effective = status.is_default && (!expect_helper || status.uses_helper);
                    let status_label = status.label();
                    if effective {
                        (
                            status,
                            ToastKind::Success,
                            format!(
                                "已将 MyZip 设为 {} 种常用压缩包格式的默认压缩工具（{}）",
                                utis.len(),
                                status_label
                            ),
                        )
                    } else {
                        (
                            status,
                            ToastKind::Info,
                            "已向系统请求设为默认压缩工具，请在系统确认弹窗中点击确认后生效。".to_string(),
                        )
                    }
                }
                Err(err) => (
                    DefaultArchiveToolStatus::detect(),
                    ToastKind::Error,
                    format!("设置默认压缩工具失败：{err}"),
                ),
            };

            let _ = this.update(cx, |app, cx| {
                app.default_archive_tool_status = status;
                app.push_toast(toast_kind, toast_msg, None, cx);
            });
        })
        .detach();
    }

    pub fn enable_finder_extension(&mut self, cx: &mut Context<Self>) {
        self.preferences.finder_menu.sync_to_extension();

        let bundled_appex = std::env::current_exe().ok().and_then(|exe| {
            let candidate = exe
                .parent()?
                .join("../PlugIns/MyZipFinderSync.appex");
            if candidate.exists() {
                candidate.canonicalize().ok().or(Some(candidate))
            } else {
                None
            }
        });

        cx.spawn(async move |this, cx| {
            let (status, err_msg) = cx
                .background_executor()
                .spawn(async move {
                    if let Some(appex) = bundled_appex {
                        let _ = Command::new("/usr/bin/pluginkit")
                            .args(["-a", &appex.to_string_lossy()])
                            .output();
                    }
                    let enable_out = Command::new("/usr/bin/pluginkit")
                        .args(["-e", "use", "-i", FINDER_EXTENSION_BUNDLE_ID])
                        .output();
                    let err_msg = match enable_out {
                        Ok(out) if !out.status.success() => {
                            let s = String::from_utf8_lossy(&out.stderr).trim().to_string();
                            if s.is_empty() { None } else { Some(s) }
                        }
                        Err(e) => Some(e.to_string()),
                        _ => None,
                    };
                    (FinderExtensionStatus::detect(), err_msg)
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                let enabled = status.state == FinderExtensionState::Enabled;
                app.finder_extension_status = status;
                if enabled {
                    app.push_toast(
                        ToastKind::Success,
                        "已启用访达右键菜单扩展，右键点击文件即可看到「MyZip ▸」",
                        None,
                        cx,
                    );
                } else if let Some(detail) = err_msg {
                    app.push_toast(
                        ToastKind::Warning,
                        format!("请在系统设置中勾选开启 MyZip 访达扩展（{detail}）"),
                        None,
                        cx,
                    );
                } else {
                    app.push_toast(
                        ToastKind::Info,
                        "请通过 MyZip.app 启动并在系统设置「访达扩展」中启用 MyZip",
                        None,
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub fn disable_finder_extension(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let (status, err_msg) = cx
                .background_executor()
                .spawn(async move {
                    let disable_out = Command::new("/usr/bin/pluginkit")
                        .args(["-e", "ignore", "-i", FINDER_EXTENSION_BUNDLE_ID])
                        .output();
                    let err_msg = match disable_out {
                        Ok(out) if out.status.success() => {
                            // Terminate any resident extension process so Finder drops the menu immediately.
                            let _ = Command::new("/usr/bin/killall")
                                .arg("MyZipFinderSync")
                                .output();
                            None
                        }
                        Ok(out) => {
                            let s = String::from_utf8_lossy(&out.stderr).trim().to_string();
                            Some(if s.is_empty() {
                                format!("退出码 {:?}", out.status.code())
                            } else {
                                s
                            })
                        }
                        Err(e) => Some(e.to_string()),
                    };
                    (FinderExtensionStatus::detect(), err_msg)
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                let disabled = status.state != FinderExtensionState::Enabled;
                app.finder_extension_status = status;
                if err_msg.is_none() && disabled {
                    app.push_toast(ToastKind::Info, "已停用访达右键扩展", None, cx);
                } else if let Some(detail) = err_msg {
                    app.push_toast(
                        ToastKind::Error,
                        format!("停用访达扩展失败：{detail}"),
                        None,
                        cx,
                    );
                } else {
                    app.push_toast(
                        ToastKind::Warning,
                        "未能停用访达扩展，请在系统设置「访达扩展」中取消勾选 MyZip",
                        None,
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub fn open_finder_extension_settings(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .spawn(async move {
                    let ok = Command::new("/usr/bin/open")
                        .arg("x-apple.systempreferences:com.apple.ExtensionsPreferences")
                        .status()
                        .map(|s| s.success())
                        .unwrap_or(false);
                    if !ok {
                        let _ = Command::new("/usr/bin/open")
                            .arg("x-apple.systempreferences:com.apple.LoginItems-Settings.extension")
                            .status();
                    }
                })
                .await;
        })
        .detach();
    }

    /// 重启访达以重新加载 `MyZipFinderSync.appex` 的右键菜单与工具栏按钮。
    pub fn restart_finder_to_reload_extension(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match Command::new("/usr/bin/killall").arg("Finder").output() {
                        Ok(out) if out.status.success() => Ok(()),
                        Ok(out) => {
                            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                            // Finder not running is harmless; system relaunches it on demand.
                            if stderr.is_empty()
                                || stderr
                                    .to_ascii_lowercase()
                                    .contains("no matching processes")
                            {
                                Ok(())
                            } else {
                                Err(stderr)
                            }
                        }
                        Err(e) => Err(e.to_string()),
                    }
                })
                .await;

            cx.background_executor()
                .timer(Duration::from_millis(800))
                .await;

            let _ = this.update(cx, |app, cx| {
                match result {
                    Ok(()) => {
                        app.push_toast(
                            ToastKind::Success,
                            "已重启访达，右键菜单与工具栏按钮已重新加载",
                            None,
                            cx,
                        );
                    }
                    Err(detail) => {
                        app.push_toast(
                            ToastKind::Error,
                            format!("重启访达失败：{detail}"),
                            None,
                            cx,
                        );
                    }
                }
                app.refresh_finder_extension_status(cx);
            });
        })
        .detach();
    }

    /// Execute an action triggered by `MyZipFinderSync.appex` via `myzip://finder?...`.
    pub fn handle_finder_action(&mut self, req: FinderActionRequest, cx: &mut Context<Self>) {
        if self.is_task_running() {
            self.ensure_window_visible(cx);
            self.push_toast(
                ToastKind::Info,
                "当前有任务正在进行，请等待完成后再执行访达操作。",
                None,
                cx,
            );
            return;
        }

        let existing: Vec<PathBuf> = req.paths.into_iter().filter(|p| p.exists()).collect();
        if existing.is_empty() {
            self.ensure_window_visible(cx);
            self.push_toast(
                ToastKind::Warning,
                "未接收到有效的文件或文件夹路径。",
                None,
                cx,
            );
            return;
        }

        let archives: Vec<PathBuf> = existing
            .iter()
            .filter(|p| is_known_archive_path(p))
            .cloned()
            .collect();

        match req.action {
            FinderMenuItemId::CompressDialog => {
                self.open_compress_dialog(existing, cx);
            }
            FinderMenuItemId::CompressEncrypted => {
                self.open_compress_dialog(existing, cx);
                self.focus_text_field(TextFieldId::CompressPassword, cx);
            }
            FinderMenuItemId::Compress7z => {
                if self.has_finished_initial_launch {
                    self.run_quick_compress_silent_background(
                        existing,
                        ArchiveFormat::SevenZ,
                        cx,
                    );
                } else {
                    self.run_quick_compress(existing, ArchiveFormat::SevenZ, cx);
                }
            }
            FinderMenuItemId::CompressZip => {
                if self.has_finished_initial_launch {
                    self.run_quick_compress_silent_background(existing, ArchiveFormat::Zip, cx);
                } else {
                    self.run_quick_compress(existing, ArchiveFormat::Zip, cx);
                }
            }
            FinderMenuItemId::CompressTarGz => {
                if self.has_finished_initial_launch {
                    self.run_quick_compress_silent_background(
                        existing,
                        ArchiveFormat::TarGz,
                        cx,
                    );
                } else {
                    self.run_quick_compress(existing, ArchiveFormat::TarGz, cx);
                }
            }
            FinderMenuItemId::SmartExtract => {
                let targets = if archives.is_empty() { existing } else { archives };
                if self.has_finished_initial_launch {
                    self.run_finder_extract_batch_silent_background(
                        targets,
                        ExtractMode::SmartAuto,
                        cx,
                    );
                } else {
                    self.start_extract_batch(targets, ExtractMode::SmartAuto, cx);
                }
            }
            FinderMenuItemId::ExtractToFolder => {
                let targets = if archives.is_empty() { existing } else { archives };
                if self.has_finished_initial_launch {
                    self.run_finder_extract_batch_silent_background(
                        targets,
                        ExtractMode::AlwaysCreateFolder,
                        cx,
                    );
                } else {
                    self.start_extract_batch(targets, ExtractMode::AlwaysCreateFolder, cx);
                }
            }
            FinderMenuItemId::ExtractDialog => {
                let target = archives.into_iter().next().unwrap_or_else(|| existing[0].clone());
                self.pending_post_open = PostOpenAction::OpenExtractDialog;
                self.open_archive_path(target, None, cx);
            }
            FinderMenuItemId::BrowseArchive => {
                let target = archives.into_iter().next().unwrap_or_else(|| existing[0].clone());
                self.pending_post_open = PostOpenAction::None;
                self.open_archive_path(target, None, cx);
            }
            FinderMenuItemId::TestArchive => {
                let target = archives.into_iter().next().unwrap_or_else(|| existing[0].clone());
                self.pending_post_open = PostOpenAction::RunTestArchive;
                self.open_archive_path(target, None, cx);
            }
        }
    }

    fn start_extract_batch(
        &mut self,
        archives: Vec<PathBuf>,
        mode: ExtractMode,
        cx: &mut Context<Self>,
    ) {
        if archives.is_empty() {
            return;
        }
        self.pending_extract_queue = archives.into_iter().map(|p| (p, mode)).collect();
        self.drain_next_queued_extract(cx);
    }

    fn drain_next_queued_extract(&mut self, cx: &mut Context<Self>) {
        if self.pending_extract_queue.is_empty() || self.is_task_running() {
            return;
        }
        let (archive_path, mode) = self.pending_extract_queue.remove(0);
        let reveal = self.preferences.reveal_after_extract && self.pending_extract_queue.is_empty();
        if mode == ExtractMode::SmartAuto {
            self.begin_smart_extract(
                SmartExtractJob {
                    archive_path,
                    selected_paths: None,
                    password: None,
                    reveal_in_finder: reveal,
                    preloaded_entries: None,
                },
                cx,
            );
            return;
        }
        let destination = archive_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(default_downloads_dir()));
        let options = ExtractOptions {
            destination,
            mode,
            conflict_policy: self.preferences.default_conflict_policy,
            selected_paths: None,
            password: None,
            exclude_macos_junk: self.preferences.exclude_macos_junk,
            preserve_paths: true,
            validate_paths: true,
        };
        self.run_extract(archive_path, options, reveal, false, cx);
    }

    /// 计算快速压缩的输出路径、名称与选项（供前台进度压缩与运行中静默后台压缩共用）。
    fn build_quick_compress_plan(
        &self,
        sources: &[PathBuf],
        format: &ArchiveFormat,
    ) -> Option<(PathBuf, String, CompressOptions)> {
        let first = sources.first()?;
        let out_dir = first
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(default_downloads_dir()));
        let stem = if sources.len() == 1 {
            first
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Archive")
                .to_string()
        } else {
            out_dir
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Archive")
                .to_string()
        };
        let output_path = unique_archive_output_path(&out_dir, &stem, format.extension());
        let output_name = output_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Archive")
            .to_string();
        let options = CompressOptions {
            format: format.clone(),
            level: self.preferences.default_compress_level,
            password: None,
            encrypt_headers: false,
            use_aes256: true,
            split_volume: None,
            exclude_macos_junk: self.preferences.exclude_macos_junk,
            threads: None,
            solid: if *format == ArchiveFormat::SevenZ {
                Some(true)
            } else {
                None
            },
            store_symlinks: false,
        };
        Some((output_path, output_name, options))
    }

    /// 已有运行窗口时，访达触发的快速压缩在后台静默执行（不弹进度层、不激活/退出窗口）。
    fn run_quick_compress_silent_background(
        &mut self,
        sources: Vec<PathBuf>,
        format: ArchiveFormat,
        cx: &mut Context<Self>,
    ) {
        if sources.is_empty() {
            return;
        }
        let Some((output_path, _output_name, options)) =
            self.build_quick_compress_plan(&sources, &format)
        else {
            return;
        };
        let Some(service) = self.require_service(cx) else {
            return;
        };

        let out_bg = output_path;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let res = service.create_archive(&sources, &out_bg, &options, None, None);
                    if let Ok(ref created) = res {
                        let _ = Command::new("/usr/bin/open")
                            .arg("-R")
                            .arg(created)
                            .status();
                    }
                    res
                })
                .await;

            if let Err(err) = result {
                let _ = this.update(cx, |app, cx| {
                    app.ensure_window_visible(cx);
                    app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                });
            }
        })
        .detach();
    }

    /// 已有运行窗口时，外部触发的智能解压静默在后台执行（不弹进度层、不激活/退出窗口）。
    fn run_silent_background_extract(
        &mut self,
        archive_path: PathBuf,
        options: ExtractOptions,
        reveal_in_finder: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.require_service(cx) else {
            return;
        };
        let archive_name_for_dialog = archive_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive")
            .to_string();
        let path_for_dialog = archive_path.clone();
        let options_for_dialog = options.clone();

        cx.spawn(async move |this, cx| {
            let path_bg = archive_path;
            let options_bg = options;
            let result = cx
                .background_executor()
                .spawn(async move {
                    let res = service.extract_archive(&path_bg, &options_bg, None, None);
                    if let Ok(ref extract_res) = res
                        && reveal_in_finder
                    {
                        let _ = Command::new("/usr/bin/open")
                            .arg("-R")
                            .arg(&extract_res.output_dir)
                            .status();
                    }
                    res
                })
                .await;

            if let Err(err) = result {
                let _ = this.update(cx, |app, cx| match err {
                    err @ (ArchiveError::EncryptedHeaderNeedsPassword
                    | ArchiveError::WrongPassword) => {
                        let wrong = matches!(err, ArchiveError::WrongPassword);
                        app.show_password_dialog(
                            PasswordPurpose::ExtractArchive {
                                archive_path: path_for_dialog,
                                options: options_for_dialog,
                                reveal_in_finder,
                                silent_background: true,
                            },
                            archive_name_for_dialog.clone(),
                            format!("解压「{archive_name_for_dialog}」需要输入密码"),
                            wrong.then(|| "密码错误，请核对后重新输入。".to_string()),
                            cx,
                        );
                    }
                    err => {
                        app.ensure_window_visible(cx);
                        app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                    }
                });
            }
        })
        .detach();
    }

    /// 已有运行窗口时，访达右键/工具栏 `smart_extract` 与 `extract_to_folder` 静默批量解压。
    fn run_finder_extract_batch_silent_background(
        &mut self,
        archives: Vec<PathBuf>,
        mode: ExtractMode,
        cx: &mut Context<Self>,
    ) {
        if archives.is_empty() {
            return;
        }
        let Some(service) = self.require_service(cx) else {
            return;
        };
        let conflict_policy = self.preferences.default_conflict_policy;
        let exclude_macos_junk = self.preferences.exclude_macos_junk;
        let reveal_after_extract = self.preferences.reveal_after_extract;

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut last_output_dir: Option<PathBuf> = None;
                    for archive_path in &archives {
                        let destination = archive_path
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or_else(|| PathBuf::from(default_downloads_dir()));
                        let options = ExtractOptions {
                            destination,
                            mode,
                            conflict_policy,
                            selected_paths: None,
                            password: None,
                            exclude_macos_junk,
                            preserve_paths: true,
                            validate_paths: true,
                        };
                        match service.extract_archive(archive_path, &options, None, None) {
                            Ok(res) => last_output_dir = Some(res.output_dir),
                            Err(err) => return Err((err, archive_path.clone(), options)),
                        }
                    }
                    if reveal_after_extract
                        && let Some(output_dir) = last_output_dir
                    {
                        let _ = Command::new("/usr/bin/open")
                            .arg("-R")
                            .arg(&output_dir)
                            .status();
                    }
                    Ok(())
                })
                .await;

            if let Err((err, archive_path, options)) = result {
                let archive_name = archive_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("archive")
                    .to_string();
                let _ = this.update(cx, |app, cx| match err {
                    err @ (ArchiveError::EncryptedHeaderNeedsPassword
                    | ArchiveError::WrongPassword) => {
                        let wrong = matches!(err, ArchiveError::WrongPassword);
                        app.show_password_dialog(
                            PasswordPurpose::ExtractArchive {
                                archive_path,
                                options,
                                reveal_in_finder: reveal_after_extract,
                                silent_background: true,
                            },
                            archive_name.clone(),
                            format!("解压「{archive_name}」需要输入密码"),
                            wrong.then(|| "密码错误，请核对后重新输入。".to_string()),
                            cx,
                        );
                    }
                    err => {
                        app.ensure_window_visible(cx);
                        app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn run_quick_compress(
        &mut self,
        sources: Vec<PathBuf>,
        format: ArchiveFormat,
        cx: &mut Context<Self>,
    ) {
        if sources.is_empty() || self.is_task_running() {
            return;
        }
        let close_on_complete = self.launched_silent;
        let Some(service) = self.require_service(cx) else {
            return;
        };
        let Some((output_path, output_name, options)) =
            self.build_quick_compress_plan(&sources, &format)
        else {
            return;
        };

        let cancel_token = CancelToken::new();
        let latest_progress: Arc<Mutex<Option<ProgressEvent>>> = Arc::new(Mutex::new(None));
        let done_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));

        self.active_text_field = None;
        self.modal = Some(ActiveModal::Progress(ProgressSheetState {
            title: format!("正在快速压缩为 {output_name}…"),
            is_smart_extract: false,
            phase: Some(myzip_core::ProgressPhase::Compressing),
            percent: 0.0,
            indeterminate: true,
            current_file: None,
            processed_items: None,
            started_at: Instant::now(),
            cancelling: false,
            cancel_token: cancel_token.clone(),
        }));
        cx.notify();

        self.spawn_progress_poller(latest_progress.clone(), done_flag.clone(), cx);

        let out_bg = output_path.clone();
        let progress_sink = latest_progress.clone();
        let done_bg = done_flag.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut on_progress = |ev: ProgressEvent| {
                        if let Ok(mut guard) = progress_sink.lock() {
                            *guard = Some(ev);
                        }
                    };
                    let res = service.create_archive(
                        &sources,
                        &out_bg,
                        &options,
                        Some(&mut on_progress),
                        Some(&cancel_token),
                    );
                    done_bg.store(true, std::sync::atomic::Ordering::SeqCst);
                    res
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.modal = None;
                match result {
                    Ok(created_path) => {
                        if close_on_complete {
                            // 静默后台快速压缩：退出前同步触发 Finder 定位，避免随进程退出丢失请求。
                            let _ = Command::new("/usr/bin/open")
                                .arg("-R")
                                .arg(&created_path)
                                .status();
                            app.modal = None;
                            app.active_text_field = None;
                            app.pending_extract_queue.clear();
                            cx.quit();
                        } else {
                            app.reveal_in_finder(&created_path, cx);
                            app.push_toast(
                                ToastKind::Success,
                                format!("快速压缩完成：{}", shorten_home_path(&created_path)),
                                Some(created_path),
                                cx,
                            );
                        }
                    }
                    Err(ArchiveError::Cancelled) => {
                        app.ensure_window_visible(cx);
                        app.push_toast(
                            ToastKind::Info,
                            friendly_error_message(&ArchiveError::Cancelled),
                            None,
                            cx,
                        );
                    }
                    Err(err) => {
                        app.ensure_window_visible(cx);
                        app.push_toast(ToastKind::Error, friendly_error_message(&err), None, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn spawn_progress_poller(
        &self,
        latest: Arc<Mutex<Option<ProgressEvent>>>,
        done: Arc<std::sync::atomic::AtomicBool>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let snapshot = latest.lock().ok().and_then(|mut g| g.take());
                let keep_going = this
                    .update(cx, |app, cx| {
                        let Some(ActiveModal::Progress(ref mut prog)) = app.modal else {
                            return false;
                        };
                        if let Some(ev) = snapshot {
                            prog.phase = Some(ev.phase);
                            if ev.percent > 0.0 || !prog.indeterminate {
                                prog.indeterminate = false;
                                prog.percent = ev.percent.clamp(0.0, 100.0);
                            }
                            if ev.current_file.is_some() {
                                prog.current_file = ev.current_file;
                            }
                            if ev.processed_items.is_some() {
                                prog.processed_items = ev.processed_items;
                            }
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    // ========================================================================
    // Preferences, Recents, Finder, Clipboard & Toasts
    // ========================================================================

    pub fn set_double_click_archive_action(
        &mut self,
        action: DoubleClickArchiveAction,
        cx: &mut Context<Self>,
    ) {
        self.preferences.double_click_archive_action = action;
        self.preferences.save();
        cx.notify();
    }

    pub fn update_preferences(
        &mut self,
        updater: impl FnOnce(&mut UserPreferences),
        cx: &mut Context<Self>,
    ) {
        updater(&mut self.preferences);
        self.preferences.save();
        cx.notify();
    }

    pub fn clear_recent_archives(&mut self, cx: &mut Context<Self>) {
        self.preferences.recent_archives.clear();
        self.preferences.save();
        cx.notify();
    }

    pub fn remove_recent_archive(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.preferences.recent_archives.retain(|r| r.path != path);
        self.preferences.save();
        cx.notify();
    }

    pub fn reveal_in_finder(&self, path: &Path, cx: &App) {
        cx.reveal_path(path);
    }

    pub fn copy_to_clipboard(&mut self, text: String, toast_msg: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.push_toast(ToastKind::Info, toast_msg, None, cx);
    }

    pub fn push_toast(
        &mut self,
        kind: ToastKind,
        message: impl Into<String>,
        reveal_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        let ttl = if kind == ToastKind::Error {
            Duration::from_secs(6)
        } else {
            Duration::from_millis(3800)
        };
        self.toasts.push(ToastNotification {
            id,
            kind,
            message: message.into(),
            reveal_path,
        });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ttl).await;
            let _ = this.update(cx, |app, cx| {
                app.dismiss_toast(id, cx);
            });
        })
        .detach();
    }

    pub fn dismiss_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        let before = self.toasts.len();
        self.toasts.retain(|t| t.id != id);
        if self.toasts.len() != before {
            cx.notify();
        }
    }

    // ========================================================================
    // Unified Text Field Focus & Keyboard Editing (for Search & Modals)
    // ========================================================================

    pub fn focus_text_field(&mut self, field: TextFieldId, cx: &mut Context<Self>) {
        self.active_text_field = Some(field);
        self.text_field_select_all = false;
        cx.notify();
    }

    pub fn blur_text_field(&mut self, cx: &mut Context<Self>) {
        if self.active_text_field.is_some() {
            self.active_text_field = None;
            self.text_field_select_all = false;
            cx.notify();
        }
    }

    pub fn is_text_field_focused(&self, field: TextFieldId) -> bool {
        self.active_text_field == Some(field)
    }

    pub fn is_text_field_selected_all(&self, field: TextFieldId) -> bool {
        self.active_text_field == Some(field) && self.text_field_select_all
    }

    pub fn text_field_value(&self, field: TextFieldId) -> String {
        match field {
            TextFieldId::Search => self
                .archive
                .as_ref()
                .map(|a| a.search_query.clone())
                .unwrap_or_default(),
            TextFieldId::PasswordDialog => match self.modal.as_ref() {
                Some(ActiveModal::Password(d)) => d.password.clone(),
                _ => String::new(),
            },
            TextFieldId::ExtractDestination => match self.modal.as_ref() {
                Some(ActiveModal::Extract(d)) => d.destination.clone(),
                _ => String::new(),
            },
            TextFieldId::ExtractPassword => match self.modal.as_ref() {
                Some(ActiveModal::Extract(d)) => d.password.clone(),
                _ => String::new(),
            },
            TextFieldId::CompressOutputDir => match self.modal.as_ref() {
                Some(ActiveModal::Compress(d)) => d.output_dir.clone(),
                _ => String::new(),
            },
            TextFieldId::CompressOutputName => match self.modal.as_ref() {
                Some(ActiveModal::Compress(d)) => d.output_name.clone(),
                _ => String::new(),
            },
            TextFieldId::CompressPassword => match self.modal.as_ref() {
                Some(ActiveModal::Compress(d)) => d.password.clone(),
                _ => String::new(),
            },
            TextFieldId::CompressPasswordConfirm => match self.modal.as_ref() {
                Some(ActiveModal::Compress(d)) => d.password_confirm.clone(),
                _ => String::new(),
            },
            TextFieldId::CompressCustomSplit => match self.modal.as_ref() {
                Some(ActiveModal::Compress(d)) => d.custom_split.clone(),
                _ => String::new(),
            },
        }
    }

    pub fn set_text_field_value(&mut self, field: TextFieldId, value: String, cx: &mut Context<Self>) {
        match field {
            TextFieldId::Search => {
                if let Some(ref mut a) = self.archive {
                    a.search_query = value;
                }
            }
            TextFieldId::PasswordDialog => {
                if let Some(ActiveModal::Password(ref mut d)) = self.modal {
                    d.password = value;
                    d.error_message = None;
                }
            }
            TextFieldId::ExtractDestination => {
                if let Some(ActiveModal::Extract(ref mut d)) = self.modal {
                    d.destination = value;
                    d.error_message = None;
                }
            }
            TextFieldId::ExtractPassword => {
                if let Some(ActiveModal::Extract(ref mut d)) = self.modal {
                    d.password = value;
                    d.error_message = None;
                }
            }
            TextFieldId::CompressOutputDir => {
                if let Some(ActiveModal::Compress(ref mut d)) = self.modal {
                    d.output_dir = value;
                    d.error_message = None;
                }
            }
            TextFieldId::CompressOutputName => {
                if let Some(ActiveModal::Compress(ref mut d)) = self.modal {
                    d.output_name = value;
                    d.error_message = None;
                }
            }
            TextFieldId::CompressPassword => {
                if let Some(ActiveModal::Compress(ref mut d)) = self.modal {
                    d.password = value;
                    d.error_message = None;
                }
            }
            TextFieldId::CompressPasswordConfirm => {
                if let Some(ActiveModal::Compress(ref mut d)) = self.modal {
                    d.password_confirm = value;
                    d.error_message = None;
                }
            }
            TextFieldId::CompressCustomSplit => {
                if let Some(ActiveModal::Compress(ref mut d)) = self.modal {
                    d.custom_split = value;
                    d.error_message = None;
                }
            }
        }
        cx.notify();
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.active_text_field else {
            return;
        };

        let ks = &event.keystroke;
        let cmd = ks.modifiers.platform;
        let ctrl = ks.modifiers.control;

        // Cmd+A: select all text in active input
        if cmd && ks.key.eq_ignore_ascii_case("a") {
            self.text_field_select_all = true;
            cx.notify();
            cx.stop_propagation();
            return;
        }

        // Cmd+C: copy non-password text field
        if cmd && ks.key.eq_ignore_ascii_case("c") {
            if !field.is_masked_password() {
                let val = self.text_field_value(field);
                cx.write_to_clipboard(ClipboardItem::new_string(val));
            }
            cx.stop_propagation();
            return;
        }

        // Cmd+V: paste from macOS clipboard
        if cmd && ks.key.eq_ignore_ascii_case("v") {
            if let Some(item) = cx.read_from_clipboard()
                && let Some(pasted) = item.text()
            {
                let clean: String = pasted.chars().filter(|c| *c != '\n' && *c != '\r').collect();
                let mut val = if self.text_field_select_all {
                    String::new()
                } else {
                    self.text_field_value(field)
                };
                val.push_str(&clean);
                self.text_field_select_all = false;
                self.set_text_field_value(field, val, cx);
            }
            cx.stop_propagation();
            return;
        }

        if cmd || ctrl {
            return;
        }

        match ks.key.as_str() {
            "backspace" => {
                let mut val = self.text_field_value(field);
                if self.text_field_select_all {
                    val.clear();
                    self.text_field_select_all = false;
                } else {
                    val.pop();
                }
                self.set_text_field_value(field, val, cx);
                cx.stop_propagation();
            }
            "enter" => {
                self.text_field_select_all = false;
                match field {
                    TextFieldId::Search => {
                        self.blur_text_field(cx);
                    }
                    TextFieldId::PasswordDialog => {
                        self.submit_password_dialog(cx);
                    }
                    TextFieldId::ExtractDestination | TextFieldId::ExtractPassword => {
                        self.submit_extract_dialog(cx);
                    }
                    TextFieldId::CompressOutputDir
                    | TextFieldId::CompressOutputName
                    | TextFieldId::CompressPassword
                    | TextFieldId::CompressPasswordConfirm
                    | TextFieldId::CompressCustomSplit => {
                        self.submit_compress_dialog(cx);
                    }
                }
                cx.stop_propagation();
            }
            "escape" => {
                self.text_field_select_all = false;
                if field == TextFieldId::Search {
                    self.set_text_field_value(TextFieldId::Search, String::new(), cx);
                    self.blur_text_field(cx);
                } else {
                    self.dismiss_modal(cx);
                }
                cx.stop_propagation();
            }
            "tab" => {
                self.text_field_select_all = false;
                if let Some(next) = self.next_modal_text_field(field) {
                    self.active_text_field = Some(next);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            _ => {
                if let Some(ref ch) = ks.key_char
                    && !ch.is_empty()
                    && !ch.chars().all(|c| c.is_control())
                {
                    let mut val = if self.text_field_select_all {
                        String::new()
                    } else {
                        self.text_field_value(field)
                    };
                    val.push_str(ch);
                    self.text_field_select_all = false;
                    self.set_text_field_value(field, val, cx);
                    cx.stop_propagation();
                }
            }
        }
    }

    fn next_modal_text_field(&self, current: TextFieldId) -> Option<TextFieldId> {
        match self.modal.as_ref() {
            Some(ActiveModal::Extract(d)) if d.needs_password => match current {
                TextFieldId::ExtractDestination => Some(TextFieldId::ExtractPassword),
                _ => Some(TextFieldId::ExtractDestination),
            },
            Some(ActiveModal::Compress(d)) => {
                let mut ring = vec![
                    TextFieldId::CompressOutputDir,
                    TextFieldId::CompressOutputName,
                ];
                if d.format.supports_encryption() {
                    ring.push(TextFieldId::CompressPassword);
                    ring.push(TextFieldId::CompressPasswordConfirm);
                }
                if d.split_preset == crate::state::SplitVolumePreset::Custom {
                    ring.push(TextFieldId::CompressCustomSplit);
                }
                let pos = ring.iter().position(|f| *f == current).unwrap_or(0);
                Some(ring[(pos + 1) % ring.len()])
            }
            _ => None,
        }
    }

    // ========================================================================
    // GPUI Action Handlers
    // ========================================================================

    fn on_copy_text(&mut self, _: &CopyText, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.active_text_field {
            if !field.is_masked_password() {
                let val = self.text_field_value(field);
                cx.write_to_clipboard(ClipboardItem::new_string(val));
            }
            return;
        }
        if let Some(ref archive) = self.archive {
            let selected = archive.selected_paths_sorted();
            if !selected.is_empty() {
                let joined = selected.join("\n");
                self.copy_to_clipboard(joined, "已复制所选路径", cx);
            }
        }
    }

    fn on_cut_text(&mut self, _: &CutText, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.active_text_field
            && !field.is_masked_password()
        {
            let val = self.text_field_value(field);
            cx.write_to_clipboard(ClipboardItem::new_string(val));
            self.text_field_select_all = false;
            self.set_text_field_value(field, String::new(), cx);
        }
    }

    fn on_paste_text(&mut self, _: &PasteText, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.active_text_field
            && let Some(item) = cx.read_from_clipboard()
            && let Some(pasted) = item.text()
        {
            let clean: String = pasted.chars().filter(|c| *c != '\n' && *c != '\r').collect();
            let mut val = if self.text_field_select_all {
                String::new()
            } else {
                self.text_field_value(field)
            };
            val.push_str(&clean);
            self.text_field_select_all = false;
            self.set_text_field_value(field, val, cx);
        }
    }

    fn on_dismiss_overlay(&mut self, _: &DismissOverlay, _window: &mut Window, cx: &mut Context<Self>) {
        if self.modal.is_some() {
            self.dismiss_modal(cx);
            return;
        }
        if self.archive.as_ref().and_then(|a| a.context_menu.as_ref()).is_some() {
            self.close_context_menu(cx);
            return;
        }
        if self.active_text_field == Some(TextFieldId::Search) {
            self.set_text_field_value(TextFieldId::Search, String::new(), cx);
            self.blur_text_field(cx);
            return;
        }
        if let Some(ref archive) = self.archive
            && !archive.search_query.is_empty()
        {
            self.set_search_query(String::new(), cx);
        }
    }

    fn render_drag_overlay(&self, drag: &DragHoverState, theme: &Theme) -> AnyElement {
        let title: SharedString = if drag.will_open_archive {
            let name = drag
                .paths
                .first()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("压缩包");
            format!("松开以打开「{name}」").into()
        } else if self.view == AppView::ArchiveBrowser
            && self.archive.as_ref().is_some_and(|a| a.can_modify_in_place())
        {
            format!("松开以将 {} 个项目添加到当前压缩包", drag.paths.len()).into()
        } else {
            format!("松开以将 {} 个项目打包为新压缩包", drag.paths.len()).into()
        };

        div()
            .absolute()
            .inset_0()
            .bg(theme.bg_modal_scrim)
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .child(
                div()
                    .w(px(460.0))
                    .py(px(32.0))
                    .px(px(24.0))
                    .rounded(px(12.0))
                    .bg(theme.bg_modal)
                    .border_2()
                    .border_color(theme.border_dropzone)
                    .shadow(vec![BoxShadow {
                        color: theme.bg_modal_scrim,
                        offset: point(px(0.0), px(12.0)),
                        blur_radius: px(32.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }])
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .size(px(48.0))
                            .rounded(px(12.0))
                            .bg(theme.brand_amber_subtle)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(IconName::SmartExtract, 24.0, theme.brand_amber)),
                    )
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.text_secondary)
                            .child("支持 7z · ZIP · RAR · TAR · GZ · BZ2 · XZ · ZST · ISO"),
                    ),
            )
            .into_any_element()
    }
}

impl Focusable for MyZipApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for MyZipApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme(window);
        let browser_context_active = self.view == AppView::ArchiveBrowser
            && self.modal.is_none()
            && self.active_text_field.is_none();

        let main_view = match self.view {
            AppView::Home => views::home::render(self, &theme, window, cx),
            AppView::ArchiveBrowser => views::browser::render(self, &theme, window, cx),
        };

        let modal_layer = self.modal.clone().map(|modal| match modal {
            ActiveModal::Conflict(ref d) => {
                views::conflict_dialog::render(self, d, &theme, window, cx)
            }
            ActiveModal::Extract(ref d) => views::extract_dialog::render(self, d, &theme, window, cx),
            ActiveModal::Compress(ref d) => views::compress_dialog::render(self, d, &theme, window, cx),
            ActiveModal::Password(ref d) => views::password_dialog::render(self, d, &theme, window, cx),
            ActiveModal::Progress(ref p) => views::progress_sheet::render(self, p, &theme, window, cx),
            ActiveModal::Info(ref m) => views::info_dialog::render(self, m, &theme, window, cx),
            ActiveModal::Settings(ref s) => views::settings_dialog::render(self, s, &theme, window, cx),
            ActiveModal::DeleteConfirm(ref c) => views::render_delete_confirm_dialog(self, c, &theme, cx),
            ActiveModal::About => views::render_about_dialog(self, &theme, cx),
        });

        let drag_layer = self
            .drag_hover
            .as_ref()
            .map(|d| self.render_drag_overlay(d, &theme));

        let toast_layer = if !self.toasts.is_empty() {
            Some(views::render_toast_stack(self, &theme, cx))
        } else {
            None
        };

        let mut root = div()
            .id("myzip-root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(theme.bg_window)
            .text_color(theme.text_primary)
            .font_family(UI_FONT)
            .text_size(px(13.0))
            .track_focus(&self.focus_handle);

        if browser_context_active {
            root = root.key_context("ArchiveBrowser");
        }

        root.on_key_down(cx.listener(Self::handle_key_down))
            // Global & menu actions
            .on_action(cx.listener(|_, _: &QuitApp, _, cx| cx.quit()))
            .on_action(cx.listener(|this, _: &AboutMyZip, _, cx| this.open_about_dialog(cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.open_settings_dialog(cx)))
            .on_action(cx.listener(|this, _: &OpenArchive, _, cx| this.open_archive_picker(cx)))
            .on_action(cx.listener(|this, _: &NewArchive, _, cx| this.open_compress_dialog(Vec::new(), cx)))
            .on_action(cx.listener(|this, _: &CloseArchive, _, cx| this.close_archive(cx)))
            .on_action(cx.listener(|_, _: &UndoText, _, _| {}))
            .on_action(cx.listener(Self::on_cut_text))
            .on_action(cx.listener(Self::on_copy_text))
            .on_action(cx.listener(Self::on_paste_text))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                if this.active_text_field.is_some() {
                    this.text_field_select_all = true;
                    cx.notify();
                } else {
                    this.select_all(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, _, cx| {
                if !this.is_task_running()
                    && this.modal.is_none()
                    && this.view == AppView::ArchiveBrowser
                {
                    this.focus_text_field(TextFieldId::Search, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SmartExtract, _, cx| this.trigger_smart_extract(cx)))
            .on_action(cx.listener(|this, _: &ExtractTo, _, cx| this.open_extract_dialog(false, cx)))
            .on_action(cx.listener(|this, _: &TestArchive, _, cx| this.run_test_archive(cx)))
            .on_action(cx.listener(|this, _: &AddFiles, _, cx| this.trigger_add_files_to_open_archive(cx)))
            .on_action(cx.listener(|this, _: &DeleteSelected, _, cx| this.prompt_delete_selected(cx)))
            .on_action(cx.listener(|this, _: &ShowArchiveInfo, _, cx| this.open_info_dialog(cx)))
            .on_action(cx.listener(|this, _: &TogglePreview, _, cx| this.toggle_preview(cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &ViewModeTree, _, cx| this.set_view_mode(BrowseViewMode::Tree, cx)))
            .on_action(cx.listener(|this, _: &ViewModeFlat, _, cx| this.set_view_mode(BrowseViewMode::Flat, cx)))
            .on_action(cx.listener(|this, _: &NavigateUp, _, cx| this.navigate_up(cx)))
            .on_action(cx.listener(|this, _: &NavigateBack, _, cx| this.navigate_back(cx)))
            .on_action(cx.listener(|this, _: &NavigateForward, _, cx| this.navigate_forward(cx)))
            .on_action(cx.listener(|this, _: &MoveSelectionUp, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &MoveSelectionDown, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &OpenSelectedItem, _, cx| this.open_selected_item(cx)))
            .on_action(cx.listener(Self::on_dismiss_overlay))
            // External Finder drag-and-drop
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.border_2().border_color(theme.border_dropzone)
            })
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                this.handle_dropped_paths(paths.paths(), cx);
            }))
            .child(main_view)
            .children(modal_layer)
            .children(drag_layer)
            .children(toast_layer)
    }
}
