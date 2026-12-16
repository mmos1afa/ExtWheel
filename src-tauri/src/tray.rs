use crate::{hooks, window, AppState};
use std::sync::atomic::Ordering;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

const TRAY_ID: &str = "main-tray";
const MENU_OPEN_SETTINGS: &str = "open_settings";
const MENU_TOGGLE_PAUSE: &str = "toggle_pause";
const MENU_QUIT: &str = "quit";

pub fn pause_menu_label(paused: bool) -> &'static str {
    if paused {
        "Resume Hooks"
    } else {
        "Pause Hooks"
    }
}

pub fn sync_tray_pause_ui(app: &AppHandle, paused: bool) {
    let state = app.state::<AppState>();
    if let Ok(guard) = state.pause_menu_item.lock() {
        if let Some(item) = guard.as_ref() {
            let _ = item.set_text(pause_menu_label(paused));
        }
    }

    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let tooltip = if paused {
            "ExtWheel (Paused)"
        } else {
            "ExtWheel"
        };
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

pub fn setup_tray(app: &AppHandle) -> Result<(), String> {
    let paused = app.state::<AppState>().hooks_paused.load(Ordering::Relaxed);

    let open_settings_item =
        MenuItem::with_id(app, MENU_OPEN_SETTINGS, "Open Settings", true, None::<&str>)
            .map_err(|e| format!("Failed to create Open Settings menu item: {e}"))?;
    let toggle_pause_item: MenuItem<Wry> = MenuItem::with_id(
        app,
        MENU_TOGGLE_PAUSE,
        pause_menu_label(paused),
        true,
        None::<&str>,
    )
    .map_err(|e| format!("Failed to create Pause/Resume menu item: {e}"))?;
    let separator = PredefinedMenuItem::separator(app)
        .map_err(|e| format!("Failed to create tray separator: {e}"))?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "Quit", true, None::<&str>)
        .map_err(|e| format!("Failed to create Quit menu item: {e}"))?;

    if let Ok(mut guard) = app.state::<AppState>().pause_menu_item.lock() {
        *guard = Some(toggle_pause_item.clone());
    }

    let menu = Menu::with_items(
        app,
        &[
            &open_settings_item,
            &toggle_pause_item,
            &separator,
            &quit_item,
        ],
    )
    .map_err(|e| format!("Failed to create tray menu: {e}"))?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("ExtWheel")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_OPEN_SETTINGS => {
                let _ = window::show_settings_window(app);
            }
            MENU_TOGGLE_PAUSE => {
                let state = app.state::<AppState>();
                let prev = state.hooks_paused.load(Ordering::Relaxed);
                let next = !prev;
                state.hooks_paused.store(next, Ordering::Relaxed);
                hooks::set_paused(next);
                sync_tray_pause_ui(app, next);
                let _ = app.emit("hooks-pause-changed", next);
            }
            MENU_QUIT => {
                hooks::stop_hooks();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = window::show_settings_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder
        .build(app)
        .map_err(|e| format!("Failed to build system tray icon: {e}"))?;

    Ok(())
}
