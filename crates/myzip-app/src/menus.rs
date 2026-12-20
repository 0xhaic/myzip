use gpui::{App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, actions};

actions!(
    myzip,
    [
        // Application menu
        AboutMyZip,
        OpenSettings,
        QuitApp,
        // File menu
        OpenArchive,
        NewArchive,
        CloseArchive,
        // Edit menu
        UndoText,
        CutText,
        CopyText,
        PasteText,
        SelectAll,
        FocusSearch,
        // Archive menu
        SmartExtract,
        ExtractTo,
        TestArchive,
        AddFiles,
        DeleteSelected,
        ShowArchiveInfo,
        // View menu
        TogglePreview,
        ToggleSidebar,
        ViewModeTree,
        ViewModeFlat,
        NavigateUp,
        NavigateBack,
        NavigateForward,
        // Navigation & Modal
        MoveSelectionUp,
        MoveSelectionDown,
        OpenSelectedItem,
        DismissOverlay,
    ]
);

/// Register all macOS keyboard shortcuts with GPUI.
pub fn register_keybindings(cx: &mut App) {
    cx.bind_keys([
        // Global shortcuts
        KeyBinding::new("cmd-q", QuitApp, None),
        KeyBinding::new("cmd-,", OpenSettings, None),
        KeyBinding::new("cmd-o", OpenArchive, None),
        KeyBinding::new("cmd-n", NewArchive, None),
        KeyBinding::new("cmd-w", CloseArchive, None),
        KeyBinding::new("cmd-e", SmartExtract, None),
        KeyBinding::new("shift-cmd-e", ExtractTo, None),
        KeyBinding::new("cmd-t", TestArchive, None),
        KeyBinding::new("shift-cmd-a", AddFiles, None),
        KeyBinding::new("cmd-i", ShowArchiveInfo, None),
        KeyBinding::new("cmd-f", FocusSearch, None),
        KeyBinding::new("alt-cmd-s", ToggleSidebar, None),
        KeyBinding::new("cmd-1", ViewModeTree, None),
        KeyBinding::new("cmd-2", ViewModeFlat, None),
        KeyBinding::new("cmd-[", NavigateBack, None),
        KeyBinding::new("cmd-]", NavigateForward, None),
        KeyBinding::new("cmd-up", NavigateUp, None),
        KeyBinding::new("escape", DismissOverlay, None),
        // File-browser specific shortcuts (don't steal keys from text inputs)
        KeyBinding::new("cmd-a", SelectAll, Some("ArchiveBrowser")),
        KeyBinding::new("cmd-backspace", DeleteSelected, Some("ArchiveBrowser")),
        KeyBinding::new("space", TogglePreview, Some("ArchiveBrowser")),
        KeyBinding::new("backspace", NavigateUp, Some("ArchiveBrowser")),
        KeyBinding::new("up", MoveSelectionUp, Some("ArchiveBrowser")),
        KeyBinding::new("down", MoveSelectionDown, Some("ArchiveBrowser")),
        KeyBinding::new("enter", OpenSelectedItem, Some("ArchiveBrowser")),
    ]);
}

/// Install the native macOS menu bar (`MyZip`, `文件`, `编辑`, `压缩包`, `视图`, `窗口`).
pub fn install_menus(cx: &mut App) {
    cx.set_menus(vec![
        Menu::new("MyZip").items([
            MenuItem::action("关于 MyZip", AboutMyZip),
            MenuItem::separator(),
            MenuItem::action("偏好设置…", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("服务", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("退出 MyZip", QuitApp),
        ]),
        Menu::new("文件").items([
            MenuItem::action("打开压缩包…", OpenArchive),
            MenuItem::action("新建压缩包…", NewArchive),
            MenuItem::separator(),
            MenuItem::action("关闭当前压缩包", CloseArchive),
        ]),
        Menu::new("编辑").items([
            MenuItem::os_action("撤销", UndoText, OsAction::Undo),
            MenuItem::separator(),
            MenuItem::os_action("剪切", CutText, OsAction::Cut),
            MenuItem::os_action("拷贝", CopyText, OsAction::Copy),
            MenuItem::os_action("粘贴", PasteText, OsAction::Paste),
            MenuItem::separator(),
            MenuItem::action("全选", SelectAll),
            MenuItem::action("搜索文件名…", FocusSearch),
        ]),
        Menu::new("压缩包").items([
            MenuItem::action("智能解压", SmartExtract),
            MenuItem::action("解压到…", ExtractTo),
            MenuItem::separator(),
            MenuItem::action("完整性测试", TestArchive),
            MenuItem::separator(),
            MenuItem::action("添加文件…", AddFiles),
            MenuItem::action("删除所选项目", DeleteSelected),
            MenuItem::separator(),
            MenuItem::action("压缩包属性", ShowArchiveInfo),
        ]),
        Menu::new("视图").items([
            MenuItem::action("快速预览", TogglePreview),
            MenuItem::action("显示/隐藏侧边栏", ToggleSidebar),
            MenuItem::separator(),
            MenuItem::action("目录视图", ViewModeTree),
            MenuItem::action("平铺视图", ViewModeFlat),
            MenuItem::separator(),
            MenuItem::action("返回上级目录", NavigateUp),
            MenuItem::action("后退", NavigateBack),
            MenuItem::action("前进", NavigateForward),
        ]),
        Menu::new("窗口").items([
            MenuItem::action("关闭窗口", CloseArchive),
        ]),
    ]);
}
