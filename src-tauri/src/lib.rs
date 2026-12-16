mod actions;
mod config;
mod drop_target;
mod explorer;
mod hooks;
mod processor;
mod tray;
mod window;

use config::AppConfig;
use explorer::{ActiveSelection, ClipboardImageMeta};
use processor::UndoOperation;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent, Wry};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use window::CursorMonitorInfo;

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub hooks_paused: AtomicBool,
    pub pause_menu_item: Mutex<Option<MenuItem<Wry>>>,
    pub hook_controller: Mutex<Option<hooks::HookController>>,
    pub undo_counter: AtomicU64,
    pub undo_registry: Mutex<HashMap<u64, UndoOperation>>,
    pub pending_rename_paths: Mutex<Vec<String>>,
}

impl AppState {
    fn new() -> Self {
        Self {
            config: Mutex::new(AppConfig::default()),
            hooks_paused: AtomicBool::new(false),
            pause_menu_item: Mutex::new(None),
            hook_controller: Mutex::new(None),
            undo_counter: AtomicU64::new(0),
            undo_registry: Mutex::new(HashMap::new()),
            pending_rename_paths: Mutex::new(Vec::new()),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayOpenedPayload {
    pub session_id: u64,
    pub mode: String,
    pub trigger: String,
    pub preview: bool,
    pub source_kind: String,
    pub files: Vec<String>,
    pub clipboard_image: Option<ClipboardImageMeta>,
    pub cursor_x: i32,
    pub cursor_y: i32,
    pub x: i32,
    pub y: i32,
    pub scale_factor: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayCursorMovePayload {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayCycleModePayload {
    pub seq: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayDragReleasePayload {
    pub session_id: u64,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayOleEnterPayload {
    pub paths: Vec<String>,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayOleDropPayload {
    pub session_id: u64,
    pub x: f64,
    pub y: f64,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionProbeResult {
    pub selection: ActiveSelection,
    pub monitor: CursorMonitorInfo,
    pub hooks_paused: bool,
    pub active_shortcut: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameOpenedPayload {
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToastPayload {
    pub success: bool,
    pub pending: bool,
    pub kind: Option<String>,
    pub title: String,
    pub subtitle: String,
    pub duration_ms: u64,
    pub created_paths: Vec<String>,
    pub primary_path: Option<String>,
    pub can_undo: bool,
    pub can_reveal: bool,
    pub undo_id: Option<u64>,
}

fn sync_autostart(app: &AppHandle, enable: bool) {
    let autolaunch = app.autolaunch();
    let result = if enable {
        autolaunch.enable()
    } else {
        autolaunch.disable()
    };

    if let Err(err) = result {
        eprintln!("ExtWheel autostart sync notice: {err}");
    }
}

fn register_undo(state: &AppState, op: UndoOperation) -> u64 {
    let id = state.undo_counter.fetch_add(1, Ordering::SeqCst) + 1;
    if let Ok(mut map) = state.undo_registry.lock() {
        if map.len() >= 32 {
            if let Some(&oldest) = map.keys().min() {
                map.remove(&oldest);
            }
        }
        map.insert(id, op);
    }
    id
}

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> Result<AppConfig, String> {
    let guard = state
        .config
        .lock()
        .map_err(|_| "Config state lock poisoned".to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
fn save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    new_config: AppConfig,
) -> Result<AppConfig, String> {
    config::save_config(&app, &new_config)?;
    sync_autostart(&app, new_config.launch_on_startup);

    if let Ok(guard) = state.hook_controller.lock() {
        if let Some(ctrl) = guard.as_ref() {
            ctrl.update_shortcut(&new_config.global_shortcut);
        }
    }

    {
        let mut guard = state
            .config
            .lock()
            .map_err(|_| "Config state lock poisoned".to_string())?;
        *guard = new_config.clone();
    }

    let _ = app.emit("config-updated", &new_config);
    Ok(new_config)
}

#[tauri::command]
fn get_hooks_paused(state: State<'_, AppState>) -> bool {
    state.hooks_paused.load(Ordering::Relaxed)
}

#[tauri::command]
fn set_hooks_paused(app: AppHandle, state: State<'_, AppState>, paused: bool) -> bool {
    state.hooks_paused.store(paused, Ordering::Relaxed);
    if let Ok(guard) = state.hook_controller.lock() {
        if let Some(ctrl) = guard.as_ref() {
            ctrl.set_paused(paused);
        }
    }
    tray::sync_tray_pause_ui(&app, paused);
    let _ = app.emit("hooks-pause-changed", paused);
    paused
}

#[tauri::command]
fn set_overlay_submenu_expanded(expanded: bool) {
    hooks::set_submenu_expanded(expanded);
}

#[tauri::command]
fn show_overlay_preview(app: AppHandle) -> Result<(), String> {
    let overlay = app
        .get_webview_window("overlay")
        .ok_or_else(|| "Overlay window not found".to_string())?;
    let info = window::show_overlay_at_cursor(&app, &overlay)?;
    let session_id = hooks::mark_overlay_opened(false, info.window_x, info.window_y, info.dpi_x);
    let _ = app.emit(
        "overlay-opened",
        OverlayOpenedPayload {
            session_id,
            mode: "convert".to_string(),
            trigger: "preview".to_string(),
            preview: true,
            source_kind: "none".to_string(),
            files: Vec::new(),
            clipboard_image: None,
            cursor_x: info.cursor_x,
            cursor_y: info.cursor_y,
            x: info.window_x,
            y: info.window_y,
            scale_factor: info.scale_factor,
        },
    );
    Ok(())
}

#[tauri::command]
fn hide_overlay(app: AppHandle) -> Result<(), String> {
    hooks::mark_overlay_closed();
    let overlay = app
        .get_webview_window("overlay")
        .ok_or_else(|| "Overlay window not found".to_string())?;
    window::hide_overlay(&overlay)?;
    let _ = app.emit("overlay-closed", ());
    Ok(())
}

#[tauri::command]
async fn dispatch_wheel_action(
    app: AppHandle,
    state: State<'_, AppState>,
    slice_id: String,
    slice_label: String,
    sub_option_id: Option<String>,
    _sub_option_label: Option<String>,
    files: Vec<String>,
) -> Result<(), String> {
    hooks::mark_overlay_closed();
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = window::hide_overlay(&overlay);
    }
    let _ = app.emit("overlay-closed", ());

    let duration_ms = state
        .config
        .lock()
        .map(|cfg| cfg.toast_duration_ms)
        .unwrap_or(6000);

    if files.is_empty() {
        if let Some(toast) = app.get_webview_window("toast") {
            let _ = window::show_toast_bottom_right(&toast);
        }
        let _ = app.emit(
            "toast-show",
            ToastPayload {
                success: true,
                pending: false,
                kind: Some("info".to_string()),
                title: format!("{slice_label} (Preview)"),
                subtitle: "Select or copy a file/image first".to_string(),
                duration_ms: 3000,
                created_paths: Vec::new(),
                primary_path: None,
                can_undo: false,
                can_reveal: false,
                undo_id: None,
            },
        );
        return Ok(());
    }

    if slice_id == "actions.batch_rename" && sub_option_id.is_none() {
        if let Ok(mut pending) = state.pending_rename_paths.lock() {
            *pending = files.clone();
        }
        let rename_win = app
            .get_webview_window("rename")
            .ok_or_else(|| "Rename prompt window not found".to_string())?;
        window::show_rename_prompt_at_cursor(&rename_win)?;
        let _ = app.emit("rename-opened", RenameOpenedPayload { files });

        let rename_clone = rename_win.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            if rename_clone.is_visible().unwrap_or(false) {
                let _ = rename_clone.set_focus();
            }
        });
        return Ok(());
    }

    let pending_title = if slice_id.starts_with("convert.") {
        Some("Converting…")
    } else if slice_id == "actions.zip" {
        Some("Archiving…")
    } else if slice_id == "actions.copy_text" {
        Some("Extracting text…")
    } else if slice_id == "actions.batch_rename" {
        Some("Renaming…")
    } else if slice_id == "actions.group_folder" {
        Some("Grouping items…")
    } else if slice_id.starts_with("tools.") {
        Some("Processing…")
    } else {
        None
    };

    if let Some(p_title) = pending_title {
        let first_name = std::path::Path::new(&files[0])
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&files[0]);
        let pending_sub = if files.len() > 1 {
            format!("{first_name} + {} more", files.len() - 1)
        } else {
            first_name.to_string()
        };

        if let Some(toast) = app.get_webview_window("toast") {
            let _ = window::show_toast_bottom_right(&toast);
        }
        let _ = app.emit(
            "toast-show",
            ToastPayload {
                success: true,
                pending: true,
                kind: Some("info".to_string()),
                title: p_title.to_string(),
                subtitle: pending_sub,
                duration_ms: 0,
                created_paths: Vec::new(),
                primary_path: None,
                can_undo: false,
                can_reveal: false,
                undo_id: None,
            },
        );
    }

    let slice_id_bg = slice_id.clone();
    let sub_bg = sub_option_id.clone();
    let files_bg = files.clone();

    let result = tokio::task::spawn_blocking(move || {
        if slice_id_bg.starts_with("actions.") {
            actions::execute_action(&slice_id_bg, sub_bg.as_deref(), &files_bg)
        } else {
            processor::execute_processor(&slice_id_bg, sub_bg.as_deref(), &files_bg)
        }
    })
    .await
    .map_err(|e| format!("Background task panicked: {e}"))?;

    let payload = match result {
        Ok(outcome) => {
            let undo_id = outcome.undo_op.map(|op| register_undo(&state, op));
            ToastPayload {
                success: true,
                pending: false,
                kind: Some(outcome.kind.to_string()),
                title: outcome.title,
                subtitle: outcome.subtitle,
                duration_ms,
                created_paths: outcome.created_paths,
                primary_path: outcome.primary_path,
                can_undo: outcome.can_undo,
                can_reveal: outcome.can_reveal,
                undo_id,
            }
        }
        Err(err_msg) => ToastPayload {
            success: false,
            pending: false,
            kind: Some("error".to_string()),
            title: format!("{slice_label} failed"),
            subtitle: err_msg,
            duration_ms,
            created_paths: Vec::new(),
            primary_path: None,
            can_undo: false,
            can_reveal: false,
            undo_id: None,
        },
    };

    if let Some(toast) = app.get_webview_window("toast") {
        let _ = window::show_toast_bottom_right(&toast);
    }
    let _ = app.emit("toast-show", payload);

    Ok(())
}

#[tauri::command]
async fn undo_action(
    state: State<'_, AppState>,
    undo_id: Option<u64>,
    paths: Vec<String>,
) -> Result<String, String> {
    let op = if let Some(id) = undo_id {
        let removed = state
            .undo_registry
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&id));
        match removed {
            Some(op) => op,
            None if !paths.is_empty() => UndoOperation::TrashCreated(paths),
            None => return Err("Undo entry already used or expired.".to_string()),
        }
    } else if !paths.is_empty() {
        UndoOperation::TrashCreated(paths)
    } else {
        return Ok("Nothing to undo".to_string());
    };

    tokio::task::spawn_blocking(move || processor::execute_undo(op))
        .await
        .map_err(|e| format!("Undo task panicked: {e}"))?
}

#[tauri::command]
async fn undo_created_paths(paths: Vec<String>) -> Result<String, String> {
    if paths.is_empty() {
        return Ok("Nothing to undo".to_string());
    }
    tokio::task::spawn_blocking(move || processor::execute_undo(UndoOperation::TrashCreated(paths)))
        .await
        .map_err(|e| format!("Undo task panicked: {e}"))?
}

#[tauri::command]
fn show_in_folder(path: String) -> Result<(), String> {
    actions::reveal_in_explorer(&path)
}

#[tauri::command]
fn hide_toast(app: AppHandle) -> Result<(), String> {
    let toast = app
        .get_webview_window("toast")
        .ok_or_else(|| "Toast window not found".to_string())?;
    window::hide_toast(&toast)
}

#[tauri::command]
fn get_pending_rename_paths(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let guard = state
        .pending_rename_paths
        .lock()
        .map_err(|_| "Pending rename paths lock poisoned".to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
fn hide_rename_prompt(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(mut pending) = state.pending_rename_paths.lock() {
        pending.clear();
    }
    let rename = app
        .get_webview_window("rename")
        .ok_or_else(|| "Rename prompt window not found".to_string())?;
    window::hide_rename_prompt(&rename)?;
    let _ = app.emit("rename-closed", ());
    Ok(())
}

#[tauri::command]
async fn submit_rename(
    app: AppHandle,
    state: State<'_, AppState>,
    files: Vec<String>,
    mode: String,
    custom_name: Option<String>,
) -> Result<(), String> {
    let stored_paths = state
        .pending_rename_paths
        .lock()
        .map(|mut pending| std::mem::take(&mut *pending))
        .unwrap_or_default();
    let effective_files = if files.is_empty() {
        stored_paths
    } else {
        files
    };

    if let Some(rename) = app.get_webview_window("rename") {
        let _ = window::hide_rename_prompt(&rename);
    }
    let _ = app.emit("rename-closed", ());

    let duration_ms = state
        .config
        .lock()
        .map(|cfg| cfg.toast_duration_ms)
        .unwrap_or(6000);

    let result = tokio::task::spawn_blocking(move || {
        let rename_mode = match mode.as_str() {
            "date_prefix" => actions::RenameMode::DatePrefix,
            "slug" => actions::RenameMode::Slug,
            "sequential" => actions::RenameMode::Sequential,
            _ => actions::RenameMode::CustomBase(custom_name.as_deref().unwrap_or("")),
        };
        actions::rename_items(&effective_files, rename_mode)
    })
    .await
    .map_err(|e| format!("Rename task panicked: {e}"))?;

    let payload = match result {
        Ok(outcome) => {
            let undo_id = outcome.undo_op.map(|op| register_undo(&state, op));
            ToastPayload {
                success: true,
                pending: false,
                kind: Some(outcome.kind.to_string()),
                title: outcome.title,
                subtitle: outcome.subtitle,
                duration_ms,
                created_paths: outcome.created_paths,
                primary_path: outcome.primary_path,
                can_undo: outcome.can_undo,
                can_reveal: outcome.can_reveal,
                undo_id,
            }
        }
        Err(err_msg) => ToastPayload {
            success: false,
            pending: false,
            kind: Some("error".to_string()),
            title: "Rename failed".to_string(),
            subtitle: err_msg,
            duration_ms,
            created_paths: Vec::new(),
            primary_path: None,
            can_undo: false,
            can_reveal: false,
            undo_id: None,
        },
    };

    if let Some(toast) = app.get_webview_window("toast") {
        let _ = window::show_toast_bottom_right(&toast);
    }
    let _ = app.emit("toast-show", payload);

    Ok(())
}

#[tauri::command]
fn probe_active_selection(state: State<'_, AppState>) -> Result<SelectionProbeResult, String> {
    let selection = explorer::resolve_active_selection(true);
    let monitor = window::get_cursor_monitor_info()?;
    let hooks_paused = state.hooks_paused.load(Ordering::Relaxed);
    let active_shortcut = state
        .config
        .lock()
        .map_err(|_| "Config state lock poisoned".to_string())?
        .global_shortcut
        .clone();

    Ok(SelectionProbeResult {
        selection,
        monitor,
        hooks_paused,
        active_shortcut,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .manage(AppState::new())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![]),
        ))
        .setup(|app| {
            let loaded_cfg = config::load_config(app.handle());
            sync_autostart(app.handle(), loaded_cfg.launch_on_startup);

            let shortcut_for_hooks = loaded_cfg.global_shortcut.clone();

            {
                let state = app.state::<AppState>();
                let mut config = state
                    .config
                    .lock()
                    .map_err(|error| std::io::Error::other(error.to_string()))?;
                *config = loaded_cfg;
            }

            if let Some(overlay) = app.get_webview_window("overlay") {
                window::configure_overlay_window(&overlay)?;
                drop_target::ensure_registered(app.handle(), &overlay);
            }

            if let Some(toast) = app.get_webview_window("toast") {
                window::configure_toast_window(&toast)?;
            }

            if let Some(rename) = app.get_webview_window("rename") {
                window::configure_rename_window(&rename)?;
                let rename_clone = rename.clone();
                let app_handle = app.handle().clone();
                rename.on_window_event(move |event| match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        if let Ok(mut pending) = app_handle.state::<AppState>().pending_rename_paths.lock() {
                            pending.clear();
                        }
                        let _ = window::hide_rename_prompt(&rename_clone);
                        let _ = app_handle.emit("rename-closed", ());
                    }
                    WindowEvent::Focused(false) => {
                        if window::should_dismiss_rename_on_blur() {
                            if let Ok(mut pending) = app_handle.state::<AppState>().pending_rename_paths.lock() {
                                pending.clear();
                            }
                            let _ = window::hide_rename_prompt(&rename_clone);
                            let _ = app_handle.emit("rename-closed", ());
                        }
                    }
                    _ => {}
                });
            }

            if let Some(settings) = app.get_webview_window("settings") {
                let settings_clone = settings.clone();
                settings.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = settings_clone.hide();
                    }
                });
            }

            tray::setup_tray(app.handle())?;

            let controller = hooks::start_hooks(app.handle().clone(), &shortcut_for_hooks, false);
            if let Ok(mut guard) = app.state::<AppState>().hook_controller.lock() {
                *guard = Some(controller);
            }

            if !config::config_file_path(app.handle()).exists() {
                if let Ok(cfg) = app.state::<AppState>().config.lock() {
                    let _ = config::save_config(app.handle(), &cfg);
                }
                let _ = window::show_settings_window(app.handle());
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            get_hooks_paused,
            set_hooks_paused,
            set_overlay_submenu_expanded,
            show_overlay_preview,
            hide_overlay,
            dispatch_wheel_action,
            undo_action,
            undo_created_paths,
            show_in_folder,
            hide_toast,
            hide_rename_prompt,
            get_pending_rename_paths,
            submit_rename,
            probe_active_selection,
        ])
        .build(tauri::generate_context!())
        .expect("error while building ExtWheel");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Ok(guard) = app_handle.state::<AppState>().hook_controller.lock() {
                if let Some(ctrl) = guard.as_ref() {
                    ctrl.stop();
                }
            }
        }
    });
}
