use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

pub const OVERLAY_LOGICAL_SIZE: i32 = 440;
pub const TOAST_LOGICAL_WIDTH: i32 = 368;
pub const TOAST_LOGICAL_HEIGHT: i32 = 112;
pub const RENAME_LOGICAL_WIDTH: i32 = 400;
pub const RENAME_LOGICAL_HEIGHT: i32 = 244;

static RENAME_OPENED_AT_MS: AtomicU64 = AtomicU64::new(0);

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn should_dismiss_rename_on_blur() -> bool {
    let opened = RENAME_OPENED_AT_MS.load(Ordering::SeqCst);
    opened != 0 && now_epoch_ms().saturating_sub(opened) >= 300
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorMonitorInfo {
    pub cursor_x: i32,
    pub cursor_y: i32,
    pub window_x: i32,
    pub window_y: i32,
    pub dpi_x: u32,
    pub dpi_y: u32,
    pub scale_factor: f64,
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
}

#[cfg(windows)]
mod win32 {
    use super::{
        now_epoch_ms, CursorMonitorInfo, OVERLAY_LOGICAL_SIZE, RENAME_LOGICAL_HEIGHT,
        RENAME_LOGICAL_WIDTH, RENAME_OPENED_AT_MS, TOAST_LOGICAL_HEIGHT, TOAST_LOGICAL_WIDTH,
    };
    use std::sync::atomic::Ordering;
    use tauri::{AppHandle, WebviewWindow};
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW,
        GetWindowThreadProcessId, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
        ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    fn get_hwnd(window: &WebviewWindow) -> Result<windows::Win32::Foundation::HWND, String> {
        let raw = window
            .hwnd()
            .map_err(|e| format!("Failed to obtain HWND: {e}"))?;
        Ok(windows::Win32::Foundation::HWND(raw.0 as _))
    }

    pub fn get_cursor_monitor_info() -> Result<CursorMonitorInfo, String> {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt).map_err(|e| format!("GetCursorPos failed: {e}"))?;
        }

        let monitor = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        let mut monitor_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        let has_monitor_info = unsafe { GetMonitorInfoW(monitor, &mut monitor_info).as_bool() };

        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        unsafe {
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        }
        if dpi_x == 0 {
            dpi_x = 96;
        }
        if dpi_y == 0 {
            dpi_y = dpi_x;
        }

        let phys_size = ((OVERLAY_LOGICAL_SIZE as i64 * dpi_x as i64) / 96) as i32;
        let mut window_x = pt.x - phys_size / 2;
        let mut window_y = pt.y - phys_size / 2;

        let (work_left, work_top, work_right, work_bottom) = if has_monitor_info {
            let work = monitor_info.rcWork;
            let max_x = (work.right - phys_size).max(work.left);
            let max_y = (work.bottom - phys_size).max(work.top);
            window_x = window_x.clamp(work.left, max_x);
            window_y = window_y.clamp(work.top, max_y);
            (work.left, work.top, work.right, work.bottom)
        } else {
            (0, 0, pt.x + phys_size, pt.y + phys_size)
        };

        Ok(CursorMonitorInfo {
            cursor_x: pt.x,
            cursor_y: pt.y,
            window_x,
            window_y,
            dpi_x,
            dpi_y,
            scale_factor: dpi_x as f64 / 96.0,
            work_left,
            work_top,
            work_right,
            work_bottom,
        })
    }

    fn apply_non_activating_topmost_style(window: &WebviewWindow) -> Result<(), String> {
        let hwnd = get_hwnd(window)?;
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let clear_mask = (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize;
            let set_mask =
                (WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as isize;
            let target = (current & !clear_mask) | set_mask;

            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, target);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        Ok(())
    }

    pub fn configure_overlay_window(window: &WebviewWindow) -> Result<(), String> {
        apply_non_activating_topmost_style(window)
    }

    pub fn configure_toast_window(window: &WebviewWindow) -> Result<(), String> {
        apply_non_activating_topmost_style(window)
    }

    pub fn show_overlay_at_cursor(
        app: &AppHandle,
        window: &WebviewWindow,
    ) -> Result<CursorMonitorInfo, String> {
        let hwnd = get_hwnd(window)?;
        let info = get_cursor_monitor_info()?;
        let phys_size = ((OVERLAY_LOGICAL_SIZE as i64 * info.dpi_x as i64) / 96) as i32;

        apply_non_activating_topmost_style(window)?;

        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                info.window_x,
                info.window_y,
                phys_size,
                phys_size,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            )
            .map_err(|e| format!("SetWindowPos failed: {e}"))?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        crate::drop_target::ensure_registered(app, window);

        Ok(info)
    }

    pub fn hide_overlay(window: &WebviewWindow) -> Result<(), String> {
        let hwnd = get_hwnd(window)?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        Ok(())
    }

    pub fn show_toast_bottom_right(window: &WebviewWindow) -> Result<(), String> {
        let hwnd = get_hwnd(window)?;
        let info = get_cursor_monitor_info()?;
        let phys_w = ((TOAST_LOGICAL_WIDTH as i64 * info.dpi_x as i64) / 96) as i32;
        let phys_h = ((TOAST_LOGICAL_HEIGHT as i64 * info.dpi_x as i64) / 96) as i32;
        let margin = ((16_i64 * info.dpi_x as i64) / 96) as i32;

        let x = (info.work_right - phys_w - margin).max(info.work_left);
        let y = (info.work_bottom - phys_h - margin).max(info.work_top);

        apply_non_activating_topmost_style(window)?;

        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                phys_w,
                phys_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            )
            .map_err(|e| format!("SetWindowPos(toast) failed: {e}"))?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        Ok(())
    }

    pub fn hide_toast(window: &WebviewWindow) -> Result<(), String> {
        let hwnd = get_hwnd(window)?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        Ok(())
    }

    fn apply_focusable_topmost_style(window: &WebviewWindow) -> Result<(), String> {
        let hwnd = get_hwnd(window)?;
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let clear_mask =
                (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0) as isize;
            let set_mask = (WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0) as isize;
            let target = (current & !clear_mask) | set_mask;

            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, target);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        Ok(())
    }

    pub fn configure_rename_window(window: &WebviewWindow) -> Result<(), String> {
        apply_focusable_topmost_style(window)
    }

    pub fn show_rename_prompt_at_cursor(window: &WebviewWindow) -> Result<(), String> {
        let hwnd = get_hwnd(window)?;
        let info = get_cursor_monitor_info()?;
        let phys_w = ((RENAME_LOGICAL_WIDTH as i64 * info.dpi_x as i64) / 96) as i32;
        let phys_h = ((RENAME_LOGICAL_HEIGHT as i64 * info.dpi_x as i64) / 96) as i32;
        let margin = ((12_i64 * info.dpi_x as i64) / 96) as i32;

        let min_x = info.work_left + margin;
        let min_y = info.work_top + margin;
        let max_x = (info.work_right - phys_w - margin).max(min_x);
        let max_y = (info.work_bottom - phys_h - margin).max(min_y);

        let x = (info.cursor_x - phys_w / 2).clamp(min_x, max_x);
        let y = (info.cursor_y - phys_h / 2).clamp(min_y, max_y);

        RENAME_OPENED_AT_MS.store(now_epoch_ms(), Ordering::SeqCst);
        apply_focusable_topmost_style(window)?;

        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                phys_w,
                phys_h,
                SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            )
            .map_err(|e| format!("SetWindowPos(rename) failed: {e}"))?;
            let _ = ShowWindow(hwnd, SW_SHOW);

            let fg = GetForegroundWindow();
            let fg_tid = if !fg.0.is_null() {
                GetWindowThreadProcessId(fg, None)
            } else {
                0
            };
            let cur_tid = GetCurrentThreadId();
            let attached = fg_tid != 0
                && fg_tid != cur_tid
                && AttachThreadInput(cur_tid, fg_tid, true).as_bool();

            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);

            if attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
        }

        let _ = window.set_focus();
        Ok(())
    }

    pub fn hide_rename_prompt(window: &WebviewWindow) -> Result<(), String> {
        let hwnd = get_hwnd(window)?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod win32 {
    use super::CursorMonitorInfo;
    use tauri::{AppHandle, WebviewWindow};

    pub fn get_cursor_monitor_info() -> Result<CursorMonitorInfo, String> {
        Ok(CursorMonitorInfo {
            cursor_x: 0,
            cursor_y: 0,
            window_x: 0,
            window_y: 0,
            dpi_x: 96,
            dpi_y: 96,
            scale_factor: 1.0,
            work_left: 0,
            work_top: 0,
            work_right: 1920,
            work_bottom: 1080,
        })
    }

    pub fn configure_overlay_window(_window: &WebviewWindow) -> Result<(), String> {
        Ok(())
    }

    pub fn configure_toast_window(_window: &WebviewWindow) -> Result<(), String> {
        Ok(())
    }

    pub fn show_overlay_at_cursor(
        _app: &AppHandle,
        window: &WebviewWindow,
    ) -> Result<CursorMonitorInfo, String> {
        let _ = window.show();
        get_cursor_monitor_info()
    }

    pub fn hide_overlay(window: &WebviewWindow) -> Result<(), String> {
        let _ = window.hide();
        Ok(())
    }

    pub fn show_toast_bottom_right(window: &WebviewWindow) -> Result<(), String> {
        let _ = window.show();
        Ok(())
    }

    pub fn hide_toast(window: &WebviewWindow) -> Result<(), String> {
        let _ = window.hide();
        Ok(())
    }

    pub fn configure_rename_window(_window: &WebviewWindow) -> Result<(), String> {
        Ok(())
    }

    pub fn show_rename_prompt_at_cursor(window: &WebviewWindow) -> Result<(), String> {
        RENAME_OPENED_AT_MS.store(now_epoch_ms(), Ordering::SeqCst);
        let _ = window.show();
        let _ = window.set_focus();
        Ok(())
    }

    pub fn hide_rename_prompt(window: &WebviewWindow) -> Result<(), String> {
        let _ = window.hide();
        Ok(())
    }
}

pub use win32::{
    configure_overlay_window, configure_rename_window, configure_toast_window,
    get_cursor_monitor_info, hide_overlay, hide_rename_prompt, hide_toast, show_overlay_at_cursor,
    show_rename_prompt_at_cursor, show_toast_bottom_right,
};

pub fn show_settings_window(app: &AppHandle) -> Result<(), String> {
    let settings = app
        .get_webview_window("settings")
        .ok_or_else(|| "Settings window not found".to_string())?;

    let _ = settings.unminimize();
    settings
        .show()
        .map_err(|e| format!("Failed to show settings window: {e}"))?;
    settings
        .set_focus()
        .map_err(|e| format!("Failed to focus settings window: {e}"))?;
    Ok(())
}
