#[cfg(windows)]
mod win32_drop {
    use crate::{hooks, OverlayCursorMovePayload, OverlayOleDropPayload, OverlayOleEnterPayload};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};
    use tauri::{AppHandle, Emitter, WebviewWindow};
    use windows::core::implement;
    use windows::Win32::Foundation::{BOOL, DRAGDROP_E_INVALIDHWND, HWND, LPARAM, POINTL};
    use windows::Win32::System::Com::{
        CoTaskMemFree, DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL,
    };
    use windows::Win32::System::Ole::{
        CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
        RegisterDragDrop, RevokeDragDrop,
    };
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Shell::{
        DragFinish, DragQueryFileW, HDROP, IShellItemArray, SHCreateShellItemArrayFromDataObject,
        SIGDN_FILESYSPATH,
    };
    use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, IsWindow};

    thread_local! {
        static REGISTERED_TARGETS: RefCell<HashMap<isize, IDropTarget>> = RefCell::new(HashMap::new());
    }

    #[implement(IDropTarget)]
    struct ExtWheelDropTarget {
        app: AppHandle,
        has_valid_files: AtomicBool,
        cached_paths: Mutex<Vec<String>>,
        last_move_ms: AtomicU64,
    }

    impl ExtWheelDropTarget {
        fn new(app: AppHandle) -> Self {
            Self {
                app,
                has_valid_files: AtomicBool::new(false),
                cached_paths: Mutex::new(Vec::new()),
                last_move_ms: AtomicU64::new(0),
            }
        }

        fn now_ms() -> u64 {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0)
        }

        unsafe fn extract_paths(data_obj: Option<&IDataObject>) -> Option<Vec<String>> {
            let data_obj = data_obj?;
            let drop_format = FORMATETC {
                cfFormat: CF_HDROP.0,
                ptd: ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            };

            if let Ok(medium) = data_obj.GetData(&drop_format) {
                let hdrop = HDROP(medium.u.hGlobal.0 as _);
                let item_count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
                let mut paths = Vec::with_capacity(item_count as usize);

                for i in 0..item_count {
                    let char_count = DragQueryFileW(hdrop, i, None) as usize;
                    let mut buf = vec![0u16; char_count + 1];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    let path = OsString::from_wide(&buf[..char_count])
                        .to_string_lossy()
                        .to_string();
                    if !path.is_empty() {
                        paths.push(path);
                    }
                }

                DragFinish(hdrop);
                if !paths.is_empty() {
                    return Some(paths);
                }
            }

            // Long-path fallback via IShellItemArray
            let Ok(items) = SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data_obj)
            else {
                return None;
            };
            let count = items.GetCount().unwrap_or(0);
            let mut paths = Vec::with_capacity(count as usize);
            for i in 0..count {
                let Ok(item) = items.GetItemAt(i) else {
                    continue;
                };
                let Ok(pwstr) = item.GetDisplayName(SIGDN_FILESYSPATH) else {
                    continue;
                };
                let s = pwstr.to_string().unwrap_or_default();
                CoTaskMemFree(Some(pwstr.0 as *const _));
                if !s.is_empty() {
                    paths.push(s);
                }
            }

            if paths.is_empty() {
                None
            } else {
                Some(paths)
            }
        }
    }

    #[allow(non_snake_case)]
    impl IDropTarget_Impl for ExtWheelDropTarget_Impl {
        fn DragEnter(
            &self,
            pdataobj: Option<&IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> windows::core::Result<()> {
            let paths = unsafe { ExtWheelDropTarget::extract_paths(pdataobj) }.unwrap_or_default();
            let valid = !paths.is_empty();
            self.has_valid_files.store(valid, Ordering::SeqCst);

            if let Ok(mut guard) = self.cached_paths.lock() {
                *guard = paths.clone();
            }

            let (lx, ly) = hooks::screen_to_overlay_logical(pt.x, pt.y);
            let over_slice = valid && hooks::is_point_in_active_drop_zone(lx, ly);

            if !pdweffect.is_null() {
                unsafe {
                    *pdweffect = if over_slice {
                        DROPEFFECT_COPY
                    } else {
                        DROPEFFECT_NONE
                    };
                }
            }

            if valid {
                let _ = self.app.emit(
                    "overlay-ole-enter",
                    OverlayOleEnterPayload {
                        paths,
                        x: lx,
                        y: ly,
                    },
                );
            }

            Ok(())
        }

        fn DragOver(
            &self,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> windows::core::Result<()> {
            let valid = self.has_valid_files.load(Ordering::SeqCst);
            let (lx, ly) = hooks::screen_to_overlay_logical(pt.x, pt.y);
            let over_slice = valid && hooks::is_point_in_active_drop_zone(lx, ly);

            if !pdweffect.is_null() {
                unsafe {
                    *pdweffect = if over_slice {
                        DROPEFFECT_COPY
                    } else {
                        DROPEFFECT_NONE
                    };
                }
            }

            if valid {
                let now = ExtWheelDropTarget::now_ms();
                let prev = self.last_move_ms.load(Ordering::Relaxed);
                if now.saturating_sub(prev) >= 16 {
                    self.last_move_ms.store(now, Ordering::Relaxed);
                    let _ = self.app.emit(
                        "overlay-cursor-move",
                        OverlayCursorMovePayload { x: lx, y: ly },
                    );
                }
            }

            Ok(())
        }

        fn DragLeave(&self) -> windows::core::Result<()> {
            self.has_valid_files.store(false, Ordering::SeqCst);
            Ok(())
        }

        fn Drop(
            &self,
            pdataobj: Option<&IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> windows::core::Result<()> {
            let mut paths =
                unsafe { ExtWheelDropTarget::extract_paths(pdataobj) }.unwrap_or_default();
            if paths.is_empty() {
                if let Ok(guard) = self.cached_paths.lock() {
                    paths = guard.clone();
                }
            }

            self.has_valid_files.store(false, Ordering::SeqCst);
            let (lx, ly) = hooks::screen_to_overlay_logical(pt.x, pt.y);
            let over_slice = !paths.is_empty() && hooks::is_point_in_active_drop_zone(lx, ly);

            if !pdweffect.is_null() {
                unsafe {
                    *pdweffect = if over_slice {
                        DROPEFFECT_COPY
                    } else {
                        DROPEFFECT_NONE
                    };
                }
            }

            let session_id = hooks::current_session_id();
            if hooks::try_claim_session(session_id) {
                let _ = self.app.emit(
                    "overlay-ole-drop",
                    OverlayOleDropPayload {
                        session_id,
                        x: lx,
                        y: ly,
                        paths,
                    },
                );
            }

            Ok(())
        }
    }

    fn register_single_hwnd(app: &AppHandle, hwnd: HWND) {
        if hwnd.0.is_null() {
            return;
        }
        let key = hwnd.0 as isize;
        REGISTERED_TARGETS.with(|cell| {
            let mut map = cell.borrow_mut();
            map.retain(|&raw_h, _| unsafe { IsWindow(HWND(raw_h as _)).as_bool() });
            if map.contains_key(&key) {
                return;
            }

            let target: IDropTarget = ExtWheelDropTarget::new(app.clone()).into();
            unsafe {
                let revoke_res = RevokeDragDrop(hwnd);
                if revoke_res != Err(DRAGDROP_E_INVALIDHWND.into())
                    && RegisterDragDrop(hwnd, &target).is_ok()
                {
                    map.insert(key, target);
                }
            }
        });
    }

    pub fn ensure_registered(app: &AppHandle, overlay: &WebviewWindow) {
        let Ok(raw_hwnd) = overlay.hwnd() else {
            return;
        };
        let root_raw = raw_hwnd.0 as isize;
        let app_clone = app.clone();

        let _ = app.run_on_main_thread(move || {
            let root = HWND(root_raw as _);
            register_single_hwnd(&app_clone, root);

            let mut collect = |child: HWND| -> bool {
                register_single_hwnd(&app_clone, child);
                true
            };
            let mut trait_obj: &mut dyn FnMut(HWND) -> bool = &mut collect;
            let ptr_val = (&mut trait_obj as *mut &mut dyn FnMut(HWND) -> bool) as *mut c_void;

            unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
                let cb = &mut *(lparam.0 as *mut &mut dyn FnMut(HWND) -> bool);
                cb(hwnd).into()
            }

            unsafe {
                let _ = EnumChildWindows(root, Some(enum_proc), LPARAM(ptr_val as isize));
            }
        });
    }
}

#[cfg(not(windows))]
mod win32_drop {
    use tauri::{AppHandle, WebviewWindow};

    pub fn ensure_registered(_app: &AppHandle, _overlay: &WebviewWindow) {}
}

pub use win32_drop::ensure_registered;
