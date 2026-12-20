mod app;
mod icons;
mod menus;
mod state;
mod theme;
mod views;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{
    App, AppContext, Bounds, Entity, TitlebarOptions, WindowBounds, WindowOptions, point, px, size,
};

use crate::app::MyZipApp;
use crate::icons::MyZipAssets;
use crate::state::{
    FinderActionRequest, InitialLaunchEvent, deactivate_myzip_app_if_active,
    default_handler_bundle_id_for_content_type, finder_action_requires_ui,
    is_silent_double_click_archive, is_silent_external_file_open, is_silent_launch_event,
    parse_double_click_url, parse_finder_url, percent_decode_query,
    register_default_handler_for_utis, register_myzip_as_default_archive_handler,
};
use crate::theme::layout;

#[derive(Debug, Clone)]
enum IncomingUrlEvent {
    FinderAction(FinderActionRequest),
    FilePath(PathBuf),
    /// `myzip://double-click?path=...` dispatched by the embedded background helper.
    DoubleClickArchive(PathBuf),
}

fn incoming_event_is_silent_external(event: &IncomingUrlEvent) -> bool {
    match event {
        IncomingUrlEvent::FinderAction(req) => {
            !finder_action_requires_ui(req.action) && !req.paths.is_empty()
        }
        IncomingUrlEvent::FilePath(path) => is_silent_external_file_open(path),
        IncomingUrlEvent::DoubleClickArchive(path) => is_silent_double_click_archive(path),
    }
}

fn parse_cli_initial_event() -> Option<InitialLaunchEvent> {
    std::env::args().skip(1).find_map(|arg| {
        if arg.starts_with('-') {
            return None;
        }
        if let Some(path) = parse_double_click_url(&arg) {
            return Some(InitialLaunchEvent::DoubleClickArchive(path));
        }
        if let Some(req) = parse_finder_url(&arg) {
            return Some(InitialLaunchEvent::FinderAction(req));
        }
        let path = PathBuf::from(&arg);
        if path.exists() {
            Some(InitialLaunchEvent::OpenPath(path))
        } else {
            None
        }
    })
}

/// Convert a macOS `myzip://...` or `file://...` URL from `on_open_urls` into an event.
fn parse_incoming_url(raw: &str) -> Option<IncomingUrlEvent> {
    if let Some(path) = parse_double_click_url(raw) {
        return Some(IncomingUrlEvent::DoubleClickArchive(path));
    }
    if let Some(req) = parse_finder_url(raw) {
        return Some(IncomingUrlEvent::FinderAction(req));
    }
    let stripped = raw
        .strip_prefix("file://localhost")
        .or_else(|| raw.strip_prefix("file://"))
        .unwrap_or(raw);
    let decoded = percent_decode_query(stripped);
    if decoded.is_empty() {
        None
    } else {
        Some(IncomingUrlEvent::FilePath(PathBuf::from(decoded)))
    }
}

/// How long to wait after `applicationDidFinishLaunching` for cold-launch AppleEvents
/// (`application:openURLs:`) before treating the launch as a regular Welcome window open.
/// Without this wait, LaunchServices cold-launch `openURLs` can arrive after `app.run` has
/// already decided to show a visible window (flashing a window for silent Finder actions).
const STARTUP_OPEN_URL_WAIT_MS: u64 = 200;

fn drain_first_pending_event(
    pending: &Arc<Mutex<Vec<IncomingUrlEvent>>>,
) -> Option<InitialLaunchEvent> {
    let mut queue = pending.lock().ok()?;
    if queue.is_empty() {
        return None;
    }
    Some(match queue.remove(0) {
        IncomingUrlEvent::FinderAction(req) => InitialLaunchEvent::FinderAction(req),
        IncomingUrlEvent::FilePath(path) => InitialLaunchEvent::OpenPath(path),
        IncomingUrlEvent::DoubleClickArchive(path) => {
            InitialLaunchEvent::DoubleClickArchive(path)
        }
    })
}

fn default_window_options(cx: &App, show: bool) -> WindowOptions {
    let bounds = Bounds::centered(
        None,
        size(
            px(layout::WINDOW_DEFAULT_WIDTH),
            px(layout::WINDOW_DEFAULT_HEIGHT),
        ),
        cx,
    );
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(
            px(layout::WINDOW_MIN_WIDTH),
            px(layout::WINDOW_MIN_HEIGHT),
        )),
        titlebar: Some(TitlebarOptions {
            title: Some("MyZip".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(12.0), px(10.0))),
        }),
        show,
        focus: show,
        ..WindowOptions::default()
    }
}

fn main() {
    if std::env::args()
        .skip(1)
        .any(|arg| arg == "--set-default-archive-handlers" || arg == "--register-default-handlers")
    {
        match register_myzip_as_default_archive_handler() {
            Ok(utis) => {
                println!(
                    "已提交 {} 种常用压缩包格式的默认打开程序关联请求（LaunchServices 可能异步生效并弹出系统确认）：",
                    utis.len()
                );
                for uti in utis {
                    let current = default_handler_bundle_id_for_content_type(uti)
                        .unwrap_or_else(|| "未设置".to_string());
                    println!("  - {uti} (当前默认处理程序：{current})");
                }
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("关联压缩包默认打开程序失败：{err}");
                std::process::exit(1);
            }
        }
    }

    let raw_args: Vec<String> = std::env::args().collect();
    if raw_args.get(1).map(String::as_str) == Some("--set-default-handler-for-utis") {
        let bundle_id = raw_args.get(2).map(String::as_str).unwrap_or_default();
        let utis: Vec<&str> = raw_args
            .iter()
            .skip(3)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .collect();
        if bundle_id.is_empty() || utis.is_empty() {
            eprintln!(
                "Usage: myzip-app --set-default-handler-for-utis <bundle_id> <uti> [<uti>...]"
            );
            std::process::exit(2);
        }
        match register_default_handler_for_utis(&utis, bundle_id) {
            Ok(registered) => {
                println!(
                    "已提交 {} 个 UTI 的默认处理器请求 -> {}（LaunchServices 可能异步生效）：",
                    registered.len(),
                    bundle_id
                );
                for uti in registered {
                    let current = default_handler_bundle_id_for_content_type(&uti)
                        .unwrap_or_else(|| "未设置".to_string());
                    println!("  - {uti} (当前默认处理程序：{current})");
                }
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("设置默认处理器失败：{err}");
                std::process::exit(1);
            }
        }
    }

    let cli_event = parse_cli_initial_event();
    let pending_events: Arc<Mutex<Vec<IncomingUrlEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let active_entity: Arc<Mutex<Option<Entity<MyZipApp>>>> = Arc::new(Mutex::new(None));
    let app_running_ready = Arc::new(AtomicBool::new(false));

    let app = gpui_platform::application().with_assets(MyZipAssets);

    // Handle macOS Finder "Open With MyZip", Dock drop, and `myzip://finder?...` custom URLs.
    let pending_for_urls = pending_events.clone();
    let running_ready_for_urls = app_running_ready.clone();
    let foreground = app.foreground_executor();
    let background = app.background_executor();
    app.on_open_urls(move |urls| {
        let events: Vec<IncomingUrlEvent> =
            urls.iter().filter_map(|u| parse_incoming_url(u)).collect();
        if events.is_empty() {
            return;
        }
        let has_silent_external = events.iter().any(incoming_event_is_silent_external);
        if let Ok(mut queue) = pending_for_urls.lock() {
            queue.extend(events);
        }
        // macOS/LaunchServices may activate an already-running app when delivering openURLs
        // (especially for default-handler double-click file opens). For silent background
        // actions, immediately return focus and keep returning it while LaunchServices/AppKit
        // may still complete an asynchronous activation on upcoming runloop turns.
        if running_ready_for_urls.load(Ordering::Relaxed) && has_silent_external {
            deactivate_myzip_app_if_active();
            let bg = background.clone();
            foreground
                .spawn(async move {
                    for _ in 0..30 {
                        bg.timer(std::time::Duration::from_millis(6)).await;
                        deactivate_myzip_app_if_active();
                    }
                })
                .detach();
        }
    });

    // Re-open window when clicking Dock icon after closing all windows, or surface a hidden window.
    let entity_for_reopen = active_entity.clone();
    app.on_reopen(move |cx: &mut App| {
        let windows = cx.windows();
        if windows.is_empty() {
            let options = default_window_options(cx, true);
            let entity_slot = entity_for_reopen.clone();
            cx.spawn(async move |cx| {
                let _ = cx
                    .open_window(options, move |window, cx| {
                        let entity = cx.new(|cx| MyZipApp::new(None, window, cx));
                        if let Ok(mut slot) = entity_slot.lock() {
                            *slot = Some(entity.clone());
                        }
                        entity
                    })
                    .await;
            })
            .detach();
        } else {
            for handle in windows {
                let _ = handle.update(cx, |_, window, _| {
                    window.activate_window();
                });
            }
        }
        cx.activate(true);
    });

    app.run(move |cx: &mut App| {
        menus::register_keybindings(cx);
        menus::install_menus(cx);

        // Always create the initial window hidden; macOS may deliver cold-launch `application:openURLs:`
        // shortly after `applicationDidFinishLaunching` returns, so wait briefly for it before deciding
        // whether this launch is a silent background action or a visible window.
        let immediate_event = cli_event.or_else(|| drain_first_pending_event(&pending_events));
        let options = default_window_options(cx, false);
        let entity_slot = active_entity.clone();
        let entity_for_drain = entity_slot.clone();
        let running_ready_for_launch = app_running_ready.clone();
        let pending_for_startup = pending_events.clone();
        let pending_drain = pending_events.clone();

        cx.spawn(async move |cx| {
            let mut initial_event = immediate_event;
            if initial_event.is_none() {
                let deadline = std::time::Instant::now()
                    + std::time::Duration::from_millis(STARTUP_OPEN_URL_WAIT_MS);
                loop {
                    if let Some(event) = drain_first_pending_event(&pending_for_startup) {
                        initial_event = Some(event);
                        break;
                    }
                    if std::time::Instant::now() >= deadline {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(15))
                        .await;
                }
            }

            let silent_launch = is_silent_launch_event(initial_event.as_ref());

            let handle = cx
                .open_window(options, move |window, cx| {
                    let entity = cx.new(|cx| MyZipApp::new(initial_event, window, cx));
                    if let Ok(mut slot) = entity_slot.lock() {
                        *slot = Some(entity.clone());
                    }
                    entity
                })
                .await;

            if !silent_launch
                && let Ok(window_handle) = handle
            {
                let _ = window_handle.update(cx, |_, window, cx| {
                    cx.activate(true);
                    window.activate_window();
                });
            }
            running_ready_for_launch.store(true, Ordering::SeqCst);

            // Periodically drain any macOS `on_open_urls` events arriving while app is running.
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(20))
                    .await;
                let batch: Vec<IncomingUrlEvent> = pending_drain
                    .lock()
                    .map(|mut q| q.drain(..).collect())
                    .unwrap_or_default();
                if batch.is_empty() {
                    continue;
                }
                let entity = entity_for_drain.lock().ok().and_then(|slot| slot.clone());
                let Some(entity) = entity else {
                    continue;
                };
                entity.update(cx, |app, cx| {
                    let batch_had_silent_external =
                        batch.iter().any(incoming_event_is_silent_external);
                    let surface_before = app.window_surface_count();
                    let mut file_paths = Vec::new();
                    for ev in batch {
                        match ev {
                            IncomingUrlEvent::FinderAction(req) => {
                                if finder_action_requires_ui(req.action) {
                                    cx.activate(true);
                                }
                                app.handle_finder_action(req, cx);
                            }
                            IncomingUrlEvent::FilePath(p) => file_paths.push(p),
                            IncomingUrlEvent::DoubleClickArchive(path) => {
                                app.handle_double_click_archive(path, cx);
                            }
                        }
                    }
                    if !file_paths.is_empty() {
                        app.handle_external_open_paths(&file_paths, cx);
                    }
                    // If this batch was purely a silent external action and nothing surfaced
                    // the window (no warning/error dialog), make sure focus returns to Finder.
                    if batch_had_silent_external && app.window_surface_count() == surface_before {
                        deactivate_myzip_app_if_active();
                    }
                });
            }
        })
        .detach();
    });
}
