use crate::{
    explorer, window, OverlayCursorMovePayload, OverlayCycleModePayload,
    OverlayDragReleasePayload, OverlayOpenedPayload, ToastPayload,
};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub const WHEEL_CENTER: f64 = 220.0;
pub const INNER_R: f64 = 52.0;
pub const OUTER_R: f64 = 148.0;
pub const SUB_INNER_R: f64 = 150.0;
pub const SUB_OUTER_R: f64 = 200.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedShortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u32,
}

impl ParsedShortcut {
    pub fn default_shortcut() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            win: false,
            vk: 0x20, // VK_SPACE
        }
    }

    pub fn parse(spec: &str) -> Option<Self> {
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut win = false;
        let mut vk: Option<u32> = None;

        for raw in spec.split('+') {
            let token = raw.trim().to_ascii_uppercase();
            if token.is_empty() {
                continue;
            }
            match token.as_str() {
                "CTRL" | "CONTROL" => ctrl = true,
                "ALT" | "MENU" => alt = true,
                "SHIFT" => shift = true,
                "WIN" | "SUPER" | "META" => win = true,
                _ => {
                    vk = token_to_vk(&token);
                }
            }
        }

        let key_vk = vk?;
        if !ctrl && !alt && !shift && !win {
            return None;
        }

        Some(Self {
            ctrl,
            alt,
            shift,
            win,
            vk: key_vk,
        })
    }

    fn pack(self) -> u64 {
        (self.vk as u64)
            | ((self.ctrl as u64) << 32)
            | ((self.alt as u64) << 33)
            | ((self.shift as u64) << 34)
            | ((self.win as u64) << 35)
    }

    #[cfg(any(windows, test))]
    fn unpack(packed: u64) -> Self {
        Self {
            vk: (packed & 0xFFFF_FFFF) as u32,
            ctrl: ((packed >> 32) & 1) != 0,
            alt: ((packed >> 33) & 1) != 0,
            shift: ((packed >> 34) & 1) != 0,
            win: ((packed >> 35) & 1) != 0,
        }
    }
}

fn token_to_vk(token: &str) -> Option<u32> {
    if token.len() == 1 {
        let ch = token.as_bytes()[0];
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Some(ch as u32);
        }
    }

    match token {
        "SPACE" => Some(0x20),
        "TAB" => Some(0x09),
        "ENTER" | "RETURN" => Some(0x0D),
        "BACKSPACE" => Some(0x08),
        "INSERT" => Some(0x2D),
        "DELETE" => Some(0x2E),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PAGEUP" | "PGUP" => Some(0x21),
        "PAGEDOWN" | "PGDN" => Some(0x22),
        "LEFT" | "ARROWLEFT" => Some(0x25),
        "UP" | "ARROWUP" => Some(0x26),
        "RIGHT" | "ARROWRIGHT" => Some(0x27),
        "DOWN" | "ARROWDOWN" => Some(0x28),
        "F1" => Some(0x70),
        "F2" => Some(0x71),
        "F3" => Some(0x72),
        "F4" => Some(0x73),
        "F5" => Some(0x74),
        "F6" => Some(0x75),
        "F7" => Some(0x76),
        "F8" => Some(0x77),
        "F9" => Some(0x78),
        "F10" => Some(0x79),
        "F11" => Some(0x7A),
        "F12" => Some(0x7B),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
enum HookEvent {
    DragShiftTriggered,
    GlobalShortcutTriggered,
    CycleMode,
    DismissOverlay,
    CursorMoved { x: i32, y: i32 },
    DragReleased { session_id: u64, x: i32, y: i32 },
}

static HOOK_SENDER: OnceLock<SyncSender<HookEvent>> = OnceLock::new();
static PAUSED: AtomicBool = AtomicBool::new(false);
static OVERLAY_VISIBLE: AtomicBool = AtomicBool::new(false);
static OVERLAY_TRIGGER_IS_DRAG: AtomicBool = AtomicBool::new(false);
static OVERLAY_SESSION_ID: AtomicU64 = AtomicU64::new(0);
static LAST_CLAIMED_SESSION_ID: AtomicU64 = AtomicU64::new(0);
static SUBMENU_EXPANDED: AtomicBool = AtomicBool::new(false);
static OVERLAY_WINDOW_X: AtomicI32 = AtomicI32::new(0);
static OVERLAY_WINDOW_Y: AtomicI32 = AtomicI32::new(0);
static OVERLAY_DPI_X: AtomicU32 = AtomicU32::new(96);
static LAST_MOVE_TICK: AtomicU32 = AtomicU32::new(0);
static SHORTCUT_PACKED: AtomicU64 = AtomicU64::new(0);

static LBUTTON_DOWN: AtomicBool = AtomicBool::new(false);
static LBUTTON_DOWN_X: AtomicI32 = AtomicI32::new(0);
static LBUTTON_DOWN_Y: AtomicI32 = AtomicI32::new(0);
static IS_DRAGGING: AtomicBool = AtomicBool::new(false);

static LSHIFT_HELD: AtomicBool = AtomicBool::new(false);
static RSHIFT_HELD: AtomicBool = AtomicBool::new(false);
static GENERIC_SHIFT_HELD: AtomicBool = AtomicBool::new(false);
static HOTKEY_HELD: AtomicBool = AtomicBool::new(false);
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static CYCLE_SEQ: AtomicU64 = AtomicU64::new(0);

const DRAG_THRESHOLD_PX: i32 = 8;

#[cfg(any(windows, test))]
fn decide_shift_action(
    overlay_visible: bool,
    is_dragging: bool,
    was_held: bool,
) -> Option<HookEvent> {
    if was_held {
        return None;
    }
    if overlay_visible {
        Some(HookEvent::CycleMode)
    } else if is_dragging {
        Some(HookEvent::DragShiftTriggered)
    } else {
        None
    }
}

pub struct HookController;

impl HookController {
    pub fn set_paused(&self, paused: bool) {
        set_paused(paused);
    }

    pub fn update_shortcut(&self, shortcut: &str) {
        update_shortcut(shortcut);
    }

    pub fn stop(&self) {
        stop_hooks();
    }
}

pub fn set_paused(paused: bool) {
    PAUSED.store(paused, Ordering::Relaxed);
    if paused {
        LBUTTON_DOWN.store(false, Ordering::Relaxed);
        IS_DRAGGING.store(false, Ordering::Relaxed);
        LSHIFT_HELD.store(false, Ordering::Relaxed);
        RSHIFT_HELD.store(false, Ordering::Relaxed);
        GENERIC_SHIFT_HELD.store(false, Ordering::Relaxed);
        HOTKEY_HELD.store(false, Ordering::Relaxed);
    }
}

pub fn set_submenu_expanded(expanded: bool) {
    SUBMENU_EXPANDED.store(expanded, Ordering::SeqCst);
}

pub fn mark_overlay_opened(is_drag: bool, window_x: i32, window_y: i32, dpi_x: u32) -> u64 {
    win32_hooks::sync_shift_held_from_os();
    let id = OVERLAY_SESSION_ID.fetch_add(1, Ordering::SeqCst) + 1;
    OVERLAY_WINDOW_X.store(window_x, Ordering::SeqCst);
    OVERLAY_WINDOW_Y.store(window_y, Ordering::SeqCst);
    OVERLAY_DPI_X.store(dpi_x.max(96), Ordering::SeqCst);
    LAST_MOVE_TICK.store(0, Ordering::Relaxed);
    SUBMENU_EXPANDED.store(false, Ordering::SeqCst);
    OVERLAY_TRIGGER_IS_DRAG.store(is_drag, Ordering::SeqCst);
    OVERLAY_VISIBLE.store(true, Ordering::SeqCst);
    id
}

pub fn mark_overlay_closed() {
    OVERLAY_VISIBLE.store(false, Ordering::SeqCst);
    OVERLAY_TRIGGER_IS_DRAG.store(false, Ordering::SeqCst);
    SUBMENU_EXPANDED.store(false, Ordering::SeqCst);
}

#[cfg(any(windows, test))]
pub fn current_session_id() -> u64 {
    OVERLAY_SESSION_ID.load(Ordering::SeqCst)
}

pub fn try_claim_session(session_id: u64) -> bool {
    if session_id == 0 {
        return false;
    }
    loop {
        let prev = LAST_CLAIMED_SESSION_ID.load(Ordering::SeqCst);
        if prev >= session_id {
            return false;
        }
        if LAST_CLAIMED_SESSION_ID
            .compare_exchange(prev, session_id, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            return true;
        }
    }
}

pub fn screen_to_overlay_logical(screen_x: i32, screen_y: i32) -> (f64, f64) {
    let wx = OVERLAY_WINDOW_X.load(Ordering::SeqCst);
    let wy = OVERLAY_WINDOW_Y.load(Ordering::SeqCst);
    let dpi = OVERLAY_DPI_X.load(Ordering::SeqCst).max(96) as f64;
    let scale = dpi / 96.0;
    (
        (screen_x - wx) as f64 / scale,
        (screen_y - wy) as f64 / scale,
    )
}

pub fn is_point_in_active_drop_zone(lx: f64, ly: f64) -> bool {
    let dx = lx - WHEEL_CENTER;
    let dy = ly - WHEEL_CENTER;
    let r = dx.hypot(dy);
    if (INNER_R..=OUTER_R).contains(&r) {
        return true;
    }
    if SUBMENU_EXPANDED.load(Ordering::SeqCst) && (SUB_INNER_R..=SUB_OUTER_R).contains(&r) {
        return true;
    }
    false
}

pub fn is_point_outside_wheel(lx: f64, ly: f64) -> bool {
    let dx = lx - WHEEL_CENTER;
    let dy = ly - WHEEL_CENTER;
    let r = dx.hypot(dy);
    let outer_limit = if SUBMENU_EXPANDED.load(Ordering::SeqCst) {
        SUB_OUTER_R + 4.0
    } else {
        OUTER_R + 4.0
    };
    r > outer_limit
}

pub fn update_shortcut(spec: &str) {
    let parsed = ParsedShortcut::parse(spec).unwrap_or_else(ParsedShortcut::default_shortcut);
    SHORTCUT_PACKED.store(parsed.pack(), Ordering::Relaxed);
}

#[cfg(windows)]
mod win32_hooks {
    use super::{
        decide_shift_action, is_point_outside_wheel, screen_to_overlay_logical, HookEvent,
        ParsedShortcut, DRAG_THRESHOLD_PX, GENERIC_SHIFT_HELD, HOOK_SENDER, HOOK_THREAD_ID,
        HOTKEY_HELD, IS_DRAGGING, LAST_MOVE_TICK, LBUTTON_DOWN, LBUTTON_DOWN_X, LBUTTON_DOWN_Y,
        LSHIFT_HELD, OVERLAY_SESSION_ID, OVERLAY_TRIGGER_IS_DRAG, OVERLAY_VISIBLE, PAUSED,
        RSHIFT_HELD, SHORTCUT_PACKED,
    };
    use std::sync::atomic::Ordering;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RSHIFT, VK_RWIN,
        VK_SHIFT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
        TranslateMessage, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL,
        WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT,
        WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    #[inline]
    fn key_down(vk: i32) -> bool {
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }

    unsafe extern "system" fn mouse_proc(ncode: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if ncode >= 0 && !PAUSED.load(Ordering::Relaxed) {
            let msg = wparam.0 as u32;
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);

            match msg {
                WM_LBUTTONDOWN => {
                    if OVERLAY_VISIBLE.load(Ordering::SeqCst)
                        && !OVERLAY_TRIGGER_IS_DRAG.load(Ordering::SeqCst)
                    {
                        let (lx, ly) = screen_to_overlay_logical(info.pt.x, info.pt.y);
                        if is_point_outside_wheel(lx, ly) {
                            if let Some(sender) = HOOK_SENDER.get() {
                                let _ = sender.try_send(HookEvent::DismissOverlay);
                            }
                        }
                    }

                    LBUTTON_DOWN.store(true, Ordering::Relaxed);
                    LBUTTON_DOWN_X.store(info.pt.x, Ordering::Relaxed);
                    LBUTTON_DOWN_Y.store(info.pt.y, Ordering::Relaxed);
                    IS_DRAGGING.store(false, Ordering::Relaxed);
                    if !key_down(VK_LSHIFT.0 as i32) && !key_down(VK_RSHIFT.0 as i32) {
                        LSHIFT_HELD.store(false, Ordering::Relaxed);
                        RSHIFT_HELD.store(false, Ordering::Relaxed);
                        GENERIC_SHIFT_HELD.store(false, Ordering::Relaxed);
                    }
                }
                WM_RBUTTONDOWN => {
                    if OVERLAY_VISIBLE.load(Ordering::SeqCst) {
                        if let Some(sender) = HOOK_SENDER.get() {
                            let _ = sender.try_send(HookEvent::DismissOverlay);
                        }
                        return LRESULT(1);
                    }
                }
                WM_MOUSEMOVE => {
                    if LBUTTON_DOWN.load(Ordering::Relaxed) && !IS_DRAGGING.load(Ordering::Relaxed)
                    {
                        let dx = (info.pt.x - LBUTTON_DOWN_X.load(Ordering::Relaxed)).abs();
                        let dy = (info.pt.y - LBUTTON_DOWN_Y.load(Ordering::Relaxed)).abs();
                        if dx >= DRAG_THRESHOLD_PX || dy >= DRAG_THRESHOLD_PX {
                            IS_DRAGGING.store(true, Ordering::Relaxed);
                        }
                    }

                    if OVERLAY_VISIBLE.load(Ordering::SeqCst)
                        && OVERLAY_TRIGGER_IS_DRAG.load(Ordering::SeqCst)
                    {
                        let last = LAST_MOVE_TICK.load(Ordering::Relaxed);
                        if info.time.wrapping_sub(last) >= 16 {
                            LAST_MOVE_TICK.store(info.time, Ordering::Relaxed);
                            if let Some(sender) = HOOK_SENDER.get() {
                                let _ = sender.try_send(HookEvent::CursorMoved {
                                    x: info.pt.x,
                                    y: info.pt.y,
                                });
                            }
                        }
                    }
                }
                WM_LBUTTONUP => {
                    LBUTTON_DOWN.store(false, Ordering::Relaxed);
                    IS_DRAGGING.store(false, Ordering::Relaxed);

                    if OVERLAY_VISIBLE.load(Ordering::SeqCst)
                        && OVERLAY_TRIGGER_IS_DRAG.load(Ordering::SeqCst)
                    {
                        let session_id = OVERLAY_SESSION_ID.load(Ordering::SeqCst);
                        if let Some(sender) = HOOK_SENDER.get() {
                            let _ = sender.try_send(HookEvent::DragReleased {
                                session_id,
                                x: info.pt.x,
                                y: info.pt.y,
                            });
                        }
                    }
                }
                _ => {}
            }
        }

        CallNextHookEx(None, ncode, wparam, lparam)
    }

    unsafe extern "system" fn keyboard_proc(ncode: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if ncode >= 0 && !PAUSED.load(Ordering::Relaxed) {
            let msg = wparam.0 as u32;
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let vk = kb.vkCode;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

            let shift_slot = if vk == VK_LSHIFT.0 as u32 {
                Some(&LSHIFT_HELD)
            } else if vk == VK_RSHIFT.0 as u32 {
                Some(&RSHIFT_HELD)
            } else if vk == VK_SHIFT.0 as u32 {
                Some(&GENERIC_SHIFT_HELD)
            } else {
                None
            };

            if is_up {
                if let Some(slot) = shift_slot {
                    slot.store(false, Ordering::Relaxed);
                }
                let shortcut = ParsedShortcut::unpack(SHORTCUT_PACKED.load(Ordering::Relaxed));
                if vk == shortcut.vk {
                    HOTKEY_HELD.store(false, Ordering::Relaxed);
                }
            } else if is_down {
                if vk == VK_ESCAPE.0 as u32 && OVERLAY_VISIBLE.load(Ordering::SeqCst) {
                    if let Some(sender) = HOOK_SENDER.get() {
                        let _ = sender.try_send(HookEvent::DismissOverlay);
                    }
                    return LRESULT(1);
                }

                if let Some(slot) = shift_slot {
                    let was_held = slot.swap(true, Ordering::Relaxed);
                    let action = decide_shift_action(
                        OVERLAY_VISIBLE.load(Ordering::SeqCst),
                        LBUTTON_DOWN.load(Ordering::Relaxed) && IS_DRAGGING.load(Ordering::Relaxed),
                        was_held,
                    );
                    if let Some(ev) = action {
                        if let Some(sender) = HOOK_SENDER.get() {
                            let _ = sender.try_send(ev);
                        }
                    }
                }

                let shortcut = ParsedShortcut::unpack(SHORTCUT_PACKED.load(Ordering::Relaxed));
                if vk == shortcut.vk {
                    let ctrl_now = key_down(VK_CONTROL.0 as i32);
                    let alt_now = key_down(VK_MENU.0 as i32);
                    let shift_now = key_down(VK_LSHIFT.0 as i32) || key_down(VK_RSHIFT.0 as i32);
                    let win_now = key_down(VK_LWIN.0 as i32) || key_down(VK_RWIN.0 as i32);

                    if ctrl_now == shortcut.ctrl
                        && alt_now == shortcut.alt
                        && shift_now == shortcut.shift
                        && win_now == shortcut.win
                    {
                        if !HOTKEY_HELD.swap(true, Ordering::Relaxed) {
                            if let Some(sender) = HOOK_SENDER.get() {
                                let _ = sender.try_send(HookEvent::GlobalShortcutTriggered);
                            }
                        }
                        return LRESULT(1);
                    }
                }
            }
        }

        CallNextHookEx(None, ncode, wparam, lparam)
    }

    pub fn spawn_hook_pump() {
        let _ = std::thread::Builder::new()
            .name("extwheel-win32-hooks".to_string())
            .spawn(|| unsafe {
                let tid = GetCurrentThreadId();
                HOOK_THREAD_ID.store(tid, Ordering::Relaxed);

                let hinstance = GetModuleHandleW(None)
                    .map(|m| HINSTANCE(m.0))
                    .unwrap_or_default();

                let mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinstance, 0);
                let kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), hinstance, 0);

                if mouse_hook.is_err() || kb_hook.is_err() {
                    eprintln!("ExtWheel failed to install one or more Win32 hooks");
                }

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                if let Ok(hh) = mouse_hook {
                    let _ = UnhookWindowsHookEx(hh);
                }
                if let Ok(hh) = kb_hook {
                    let _ = UnhookWindowsHookEx(hh);
                }
                HOOK_THREAD_ID.store(0, Ordering::Relaxed);
            });
    }

    pub fn sync_shift_held_from_os() {
        let l_down = key_down(VK_LSHIFT.0 as i32);
        let r_down = key_down(VK_RSHIFT.0 as i32);
        if !l_down {
            LSHIFT_HELD.store(false, Ordering::Relaxed);
        }
        if !r_down {
            RSHIFT_HELD.store(false, Ordering::Relaxed);
        }
        if !l_down && !r_down {
            GENERIC_SHIFT_HELD.store(false, Ordering::Relaxed);
        }
    }

    pub fn post_quit_hook_thread() {
        let tid = HOOK_THREAD_ID.load(Ordering::Relaxed);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(not(windows))]
mod win32_hooks {
    pub fn spawn_hook_pump() {}
    pub fn sync_shift_held_from_os() {}
    pub fn post_quit_hook_thread() {}
}

pub fn stop_hooks() {
    win32_hooks::post_quit_hook_thread();
}

pub fn start_hooks(app: AppHandle, initial_shortcut: &str, paused: bool) -> HookController {
    update_shortcut(initial_shortcut);
    set_paused(paused);
    mark_overlay_closed();

    let (tx, rx) = mpsc::sync_channel::<HookEvent>(64);
    let _ = HOOK_SENDER.set(tx);

    let _ = std::thread::Builder::new()
        .name("extwheel-hook-dispatch".to_string())
        .spawn(move || {
            while let Ok(event) = rx.recv() {
                match event {
                    HookEvent::DragShiftTriggered => {
                        let selection = explorer::resolve_active_selection(false);
                        if let Some(overlay) = app.get_webview_window("overlay") {
                            if let Ok(info) = window::show_overlay_at_cursor(&app, &overlay) {
                                let session_id = mark_overlay_opened(
                                    true,
                                    info.window_x,
                                    info.window_y,
                                    info.dpi_x,
                                );
                                let _ = app.emit(
                                    "overlay-opened",
                                    OverlayOpenedPayload {
                                        session_id,
                                        mode: selection.recommended_mode,
                                        trigger: "drag".to_string(),
                                        preview: false,
                                        source_kind: selection.source_kind,
                                        files: selection.files,
                                        clipboard_image: selection.clipboard_image,
                                        cursor_x: info.cursor_x,
                                        cursor_y: info.cursor_y,
                                        x: info.window_x,
                                        y: info.window_y,
                                        scale_factor: info.scale_factor,
                                    },
                                );
                                let (lx, ly) =
                                    screen_to_overlay_logical(info.cursor_x, info.cursor_y);
                                let _ = app.emit(
                                    "overlay-cursor-move",
                                    OverlayCursorMovePayload { x: lx, y: ly },
                                );
                            }
                        }
                    }
                    HookEvent::GlobalShortcutTriggered => {
                        let selection = explorer::resolve_active_selection(true);
                        if selection.source_kind == "none" {
                            if let Some(toast) = app.get_webview_window("toast") {
                                let _ = window::show_toast_bottom_right(&toast);
                            }
                            let _ = app.emit(
                                "toast-show",
                                ToastPayload {
                                    success: true,
                                    pending: false,
                                    kind: Some("info".to_string()),
                                    title: "No Selection".to_string(),
                                    subtitle: "Select or copy a file/image first".to_string(),
                                    duration_ms: 3000,
                                    created_paths: Vec::new(),
                                    primary_path: None,
                                    can_undo: false,
                                    can_reveal: false,
                                    undo_id: None,
                                },
                            );
                            continue;
                        }

                        if let Some(overlay) = app.get_webview_window("overlay") {
                            if let Ok(info) = window::show_overlay_at_cursor(&app, &overlay) {
                                let session_id = mark_overlay_opened(
                                    false,
                                    info.window_x,
                                    info.window_y,
                                    info.dpi_x,
                                );
                                let _ = app.emit(
                                    "overlay-opened",
                                    OverlayOpenedPayload {
                                        session_id,
                                        mode: selection.recommended_mode,
                                        trigger: "shortcut".to_string(),
                                        preview: false,
                                        source_kind: selection.source_kind,
                                        files: selection.files,
                                        clipboard_image: selection.clipboard_image,
                                        cursor_x: info.cursor_x,
                                        cursor_y: info.cursor_y,
                                        x: info.window_x,
                                        y: info.window_y,
                                        scale_factor: info.scale_factor,
                                    },
                                );
                            }
                        }
                    }
                    HookEvent::CycleMode => {
                        let seq = CYCLE_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
                        let _ = app.emit("overlay-cycle-mode", OverlayCycleModePayload { seq });
                    }
                    HookEvent::DismissOverlay => {
                        mark_overlay_closed();
                        if let Some(overlay) = app.get_webview_window("overlay") {
                            let _ = window::hide_overlay(&overlay);
                        }
                        let _ = app.emit("overlay-closed", ());
                    }
                    HookEvent::CursorMoved { x, y } => {
                        if OVERLAY_VISIBLE.load(Ordering::SeqCst) {
                            let (lx, ly) = screen_to_overlay_logical(x, y);
                            let _ = app.emit(
                                "overlay-cursor-move",
                                OverlayCursorMovePayload { x: lx, y: ly },
                            );
                        }
                    }
                    HookEvent::DragReleased { session_id, x, y } => {
                        let app_clone = app.clone();
                        std::thread::spawn(move || {
                            // Give our native IDropTarget::Drop 60ms first; if OLE didn't deliver
                            // (or cursor released outside), claim the session here and fall back
                            // to global release coordinates + COM-captured files.
                            std::thread::sleep(Duration::from_millis(60));
                            if OVERLAY_VISIBLE.load(Ordering::SeqCst)
                                && OVERLAY_SESSION_ID.load(Ordering::SeqCst) == session_id
                            {
                                if try_claim_session(session_id) {
                                    let (lx, ly) = screen_to_overlay_logical(x, y);
                                    let _ = app_clone.emit(
                                        "overlay-drag-release",
                                        OverlayDragReleasePayload {
                                            session_id,
                                            x: lx,
                                            y: ly,
                                        },
                                    );
                                }

                                // Secondary safety auto-dismiss so the wheel never gets stuck open.
                                std::thread::sleep(Duration::from_millis(120));
                                if OVERLAY_VISIBLE.load(Ordering::SeqCst)
                                    && OVERLAY_SESSION_ID.load(Ordering::SeqCst) == session_id
                                {
                                    mark_overlay_closed();
                                    if let Some(overlay) = app_clone.get_webview_window("overlay") {
                                        let _ = window::hide_overlay(&overlay);
                                    }
                                    let _ = app_clone.emit("overlay-closed", ());
                                }
                            }
                        });
                    }
                }
            }
        });

    win32_hooks::spawn_hook_pump();
    HookController
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts_and_packs_losslessly() {
        let sc = ParsedShortcut::parse("Ctrl+Alt+Space").expect("valid default shortcut");
        assert!(sc.ctrl && sc.alt && !sc.shift && !sc.win);
        assert_eq!(sc.vk, 0x20);
        assert_eq!(ParsedShortcut::unpack(sc.pack()), sc);

        let custom = ParsedShortcut::parse("Win+Shift+F9").expect("valid F9 shortcut");
        assert!(custom.win && custom.shift && !custom.ctrl && !custom.alt);
        assert_eq!(custom.vk, 0x78);
        assert_eq!(ParsedShortcut::unpack(custom.pack()), custom);

        assert!(ParsedShortcut::parse("Space").is_none());
    }

    #[test]
    fn polar_drop_zone_and_outside_checks() {
        set_submenu_expanded(false);
        assert!(!is_point_in_active_drop_zone(220.0, 220.0));
        assert!(is_point_in_active_drop_zone(220.0, 120.0));
        assert!(!is_point_in_active_drop_zone(220.0, 40.0));
        assert!(is_point_outside_wheel(220.0, 40.0));
        assert!(!is_point_outside_wheel(220.0, 120.0));

        set_submenu_expanded(true);
        assert!(is_point_in_active_drop_zone(220.0, 40.0));
        assert!(!is_point_outside_wheel(220.0, 40.0));
        assert!(is_point_outside_wheel(220.0, 2.0));
        set_submenu_expanded(false);
    }

    #[test]
    fn atomic_session_claim_prevents_double_execution() {
        let base = LAST_CLAIMED_SESSION_ID.load(Ordering::SeqCst) + 100;
        assert!(!try_claim_session(0));
        assert!(try_claim_session(base));
        assert!(!try_claim_session(base));
        assert!(!try_claim_session(base - 1));
    }

    #[test]
    fn shift_edge_trigger_opens_and_cycles_without_repeat() {
        assert!(matches!(
            decide_shift_action(false, true, false),
            Some(HookEvent::DragShiftTriggered)
        ));
        assert!(decide_shift_action(false, true, true).is_none());
        assert!(matches!(
            decide_shift_action(true, true, false),
            Some(HookEvent::CycleMode)
        ));
        assert!(decide_shift_action(true, true, true).is_none());
        assert!(matches!(
            decide_shift_action(true, false, false),
            Some(HookEvent::CycleMode)
        ));
        assert!(decide_shift_action(false, false, false).is_none());
    }
}
