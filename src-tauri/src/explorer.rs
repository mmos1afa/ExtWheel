use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardImageMeta {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub default_output_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveSelection {
    pub source_kind: String,
    pub files: Vec<String>,
    pub clipboard_image: Option<ClipboardImageMeta>,
    pub recommended_mode: String,
}

fn is_image_ext(ext: Option<&str>) -> bool {
    matches!(
        ext,
        Some("png" | "jpg" | "jpeg" | "webp" | "bmp" | "ico" | "tiff" | "tif")
    )
}

fn is_word_ext(ext: Option<&str>) -> bool {
    matches!(ext, Some("docx" | "doc" | "rtf"))
}

fn is_pdf_ext(ext: Option<&str>) -> bool {
    matches!(ext, Some("pdf"))
}

pub fn recommend_initial_mode_for_files(files: &[String]) -> &'static str {
    if files.is_empty() {
        return "convert";
    }

    let mut all_images = true;
    let mut all_word = true;
    let mut all_pdf = true;

    for path in files {
        let p = Path::new(path);
        if p.is_dir() {
            return "actions";
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase());
        let ext_ref = ext.as_deref();

        if !is_image_ext(ext_ref) {
            all_images = false;
        }
        if !is_word_ext(ext_ref) {
            all_word = false;
        }
        if !is_pdf_ext(ext_ref) {
            all_pdf = false;
        }
    }

    if all_images || all_word || all_pdf {
        "convert"
    } else {
        "actions"
    }
}

fn filter_existing_paths(paths: Vec<String>) -> Vec<String> {
    paths
        .into_iter()
        .filter(|p| !p.is_empty() && Path::new(p).exists())
        .collect()
}

fn default_clipboard_output_dir() -> String {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let desktop = Path::new(&profile).join("Desktop");
        if desktop.exists() {
            return desktop.to_string_lossy().to_string();
        }
        let pictures = Path::new(&profile).join("Pictures");
        if pictures.exists() {
            return pictures.to_string_lossy().to_string();
        }
        return profile;
    }
    std::env::temp_dir().to_string_lossy().to_string()
}

pub fn read_clipboard_image() -> Option<ClipboardImageMeta> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let img = clipboard.get_image().ok()?;

    let width = u32::try_from(img.width).ok()?;
    let height = u32::try_from(img.height).ok()?;
    if width == 0 || height == 0 {
        return None;
    }

    let rgba = image::RgbaImage::from_raw(width, height, img.bytes.into_owned())?;
    let temp_dir = std::env::temp_dir().join("ExtWheel");
    std::fs::create_dir_all(&temp_dir).ok()?;
    let out_path = temp_dir.join("clipboard_capture.png");
    rgba.save(&out_path).ok()?;

    Some(ClipboardImageMeta {
        path: out_path.to_string_lossy().to_string(),
        width,
        height,
        default_output_dir: default_clipboard_output_dir(),
    })
}

#[cfg(windows)]
mod win32_explorer {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::{w, Interface, VARIANT};
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDispatch,
        IServiceProvider, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Ole::CF_HDROP;
    use windows::Win32::UI::Shell::{
        DragQueryFileW, IFolderView, IShellBrowser, IShellItemArray, IShellWindows, HDROP,
        SID_STopLevelBrowser, SIGDN_FILESYSPATH, SVGIO_SELECTION, SWC_DESKTOP, SWFO_NEEDDISPATCH,
        ShellWindows,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow,
        WindowFromPoint, GA_ROOT,
    };

    struct ComApartmentGuard;

    impl Drop for ComApartmentGuard {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }

    struct ClipboardGuard;

    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    fn window_class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn extract_paths_from_browser(browser: &IShellBrowser) -> Result<Vec<String>, String> {
        let shell_view = unsafe { browser.QueryActiveShellView() }
            .map_err(|e| format!("QueryActiveShellView failed: {e}"))?;
        let folder_view: IFolderView = shell_view
            .cast()
            .map_err(|e| format!("Cast to IFolderView failed: {e}"))?;

        let items: IShellItemArray = match unsafe { folder_view.Items(SVGIO_SELECTION) } {
            Ok(arr) => arr,
            Err(_) => return Ok(Vec::new()),
        };

        let count = unsafe { items.GetCount() }.unwrap_or(0);
        let mut paths = Vec::with_capacity(count as usize);

        for idx in 0..count {
            let Ok(item) = (unsafe { items.GetItemAt(idx) }) else {
                continue;
            };
            let Ok(pwstr) = (unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }) else {
                continue;
            };
            let path_str = unsafe { pwstr.to_string() }.unwrap_or_default();
            unsafe {
                CoTaskMemFree(Some(pwstr.0 as *const _));
            }
            if !path_str.is_empty() {
                paths.push(path_str);
            }
        }

        Ok(paths)
    }

    fn query_selection_sta() -> Result<Vec<String>, String> {
        let init_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if init_hr.is_err() {
            return Err(format!("CoInitializeEx failed: {init_hr:?}"));
        }
        let _guard = ComApartmentGuard;

        let mut target_hwnd = unsafe { GetForegroundWindow() };
        let mut class_name = if !target_hwnd.0.is_null() {
            window_class_name(target_hwnd)
        } else {
            String::new()
        };

        let is_shell_class = |name: &str| {
            matches!(
                name,
                "CabinetWClass" | "ExploreWClass" | "Progman" | "WorkerW"
            )
        };

        // Fallback: if Explorer/Desktop isn't focused, check the window directly under the cursor.
        if !is_shell_class(&class_name) {
            let mut pt = POINT { x: 0, y: 0 };
            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                let under = unsafe { WindowFromPoint(pt) };
                if !under.0.is_null() {
                    let root = unsafe { GetAncestor(under, GA_ROOT) };
                    let candidate = if !root.0.is_null() { root } else { under };
                    let cand_class = window_class_name(candidate);
                    if is_shell_class(&cand_class) {
                        target_hwnd = candidate;
                        class_name = cand_class;
                    }
                }
            }
        }

        let is_explorer = class_name == "CabinetWClass" || class_name == "ExploreWClass";
        let is_desktop = class_name == "Progman" || class_name == "WorkerW";

        if !is_explorer && !is_desktop {
            return Ok(Vec::new());
        }

        let fg_hwnd = target_hwnd;

        let shell_windows: IShellWindows =
            unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) }
                .map_err(|e| format!("CoCreateInstance(ShellWindows) failed: {e}"))?;

        if is_desktop {
            let mut hwnd_out: i32 = 0;
            let disp: IDispatch = unsafe {
                shell_windows.FindWindowSW(
                    &VARIANT::from(0i32),
                    &VARIANT::default(),
                    SWC_DESKTOP,
                    &mut hwnd_out,
                    SWFO_NEEDDISPATCH,
                )
            }
            .map_err(|e| format!("FindWindowSW(SWC_DESKTOP) failed: {e}"))?;

            let service_provider: IServiceProvider = disp
                .cast()
                .map_err(|e| format!("Desktop IServiceProvider cast failed: {e}"))?;
            let browser: IShellBrowser =
                unsafe { service_provider.QueryService(&SID_STopLevelBrowser) }
                    .map_err(|e| format!("Desktop IShellBrowser query failed: {e}"))?;

            return extract_paths_from_browser(&browser);
        }

        // Windows 11 tabbed Explorer places the active tab inside ShellTabWindowClass.
        let active_tab_hwnd =
            unsafe { FindWindowExW(fg_hwnd, HWND::default(), w!("ShellTabWindowClass"), None) }
                .ok();

        let count = unsafe { shell_windows.Count() }.unwrap_or(0);
        let mut fallback_browser: Option<IShellBrowser> = None;

        for idx in 0..count {
            let Ok(disp) = (unsafe { shell_windows.Item(&VARIANT::from(idx)) }) else {
                continue;
            };
            let Ok(service_provider) = disp.cast::<IServiceProvider>() else {
                continue;
            };
            let Ok(browser) =
                (unsafe { service_provider.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) })
            else {
                continue;
            };
            let Ok(tab_hwnd) = (unsafe { browser.GetWindow() }) else {
                continue;
            };

            if tab_hwnd == fg_hwnd
                || active_tab_hwnd.is_some_and(|h| !h.0.is_null() && tab_hwnd == h)
            {
                return extract_paths_from_browser(&browser);
            }

            let root = unsafe { GetAncestor(tab_hwnd, GA_ROOT) };
            if root == fg_hwnd && fallback_browser.is_none() {
                fallback_browser = Some(browser);
            }
        }

        if let Some(browser) = fallback_browser {
            return extract_paths_from_browser(&browser);
        }

        Ok(Vec::new())
    }

    pub fn get_selected_explorer_files() -> Result<Vec<String>, String> {
        let handle = std::thread::Builder::new()
            .name("extwheel-com-selection".to_string())
            .spawn(query_selection_sta)
            .map_err(|e| format!("Failed to spawn COM selection thread: {e}"))?;

        handle
            .join()
            .map_err(|_| "COM selection thread panicked".to_string())?
    }

    pub fn read_clipboard_files() -> Vec<String> {
        if unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32) }.is_err() {
            return Vec::new();
        }

        let mut opened = false;
        for attempt in 0..3 {
            if unsafe { OpenClipboard(HWND::default()) }.is_ok() {
                opened = true;
                break;
            }
            if attempt < 2 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        if !opened {
            return Vec::new();
        }
        let _clip_guard = ClipboardGuard;

        let Ok(handle) = (unsafe { GetClipboardData(CF_HDROP.0 as u32) }) else {
            return Vec::new();
        };
        if handle.is_invalid() || handle.0.is_null() {
            return Vec::new();
        }

        // Do not call DragFinish on clipboard-owned HDROP handles.
        let hdrop = HDROP(handle.0);
        let count = unsafe { DragQueryFileW(hdrop, 0xFFFFFFFF, None) };
        let mut paths = Vec::with_capacity(count as usize);

        for i in 0..count {
            let char_count = unsafe { DragQueryFileW(hdrop, i, None) } as usize;
            if char_count == 0 {
                continue;
            }
            let mut buf = vec![0u16; char_count + 1];
            let written = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) } as usize;
            let path = OsString::from_wide(&buf[..written.min(char_count)])
                .to_string_lossy()
                .to_string();
            if !path.is_empty() {
                paths.push(path);
            }
        }

        super::filter_existing_paths(paths)
    }
}

#[cfg(not(windows))]
mod win32_explorer {
    pub fn get_selected_explorer_files() -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    pub fn read_clipboard_files() -> Vec<String> {
        Vec::new()
    }
}

pub use win32_explorer::{get_selected_explorer_files, read_clipboard_files};

pub fn resolve_active_selection(include_clipboard_fallback: bool) -> ActiveSelection {
    if let Ok(files) = get_selected_explorer_files() {
        if !files.is_empty() {
            let recommended_mode = recommend_initial_mode_for_files(&files);
            return ActiveSelection {
                source_kind: "files".to_string(),
                files,
                clipboard_image: None,
                recommended_mode: recommended_mode.to_string(),
            };
        }
    }

    if include_clipboard_fallback {
        let clip_files = read_clipboard_files();
        if !clip_files.is_empty() {
            let recommended_mode = recommend_initial_mode_for_files(&clip_files);
            return ActiveSelection {
                source_kind: "files".to_string(),
                files: clip_files,
                clipboard_image: None,
                recommended_mode: recommended_mode.to_string(),
            };
        }

        if let Some(clip) = read_clipboard_image() {
            return ActiveSelection {
                source_kind: "clipboard_image".to_string(),
                files: Vec::new(),
                clipboard_image: Some(clip),
                recommended_mode: "convert".to_string(),
            };
        }
    }

    ActiveSelection {
        source_kind: "none".to_string(),
        files: Vec::new(),
        clipboard_image: None,
        recommended_mode: "convert".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{filter_existing_paths, recommend_initial_mode_for_files};

    #[test]
    fn recommends_context_appropriate_initial_modes() {
        assert_eq!(
            recommend_initial_mode_for_files(&["C:\\a\\photo.png".into()]),
            "convert"
        );
        assert_eq!(
            recommend_initial_mode_for_files(&["C:\\a\\proposal.docx".into()]),
            "convert"
        );
        assert_eq!(
            recommend_initial_mode_for_files(&["C:\\a\\report.pdf".into()]),
            "convert"
        );
        assert_eq!(
            recommend_initial_mode_for_files(&["C:\\a\\archive.zip".into()]),
            "actions"
        );
        assert_eq!(
            recommend_initial_mode_for_files(&[
                "C:\\a\\photo.png".into(),
                "C:\\a\\notes.txt".into()
            ]),
            "actions"
        );
    }

    #[test]
    fn filters_clipboard_paths_to_existing_entries() {
        let base = std::env::temp_dir().join(format!(
            "extwheel_clip_filter_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let subdir = base.join("folder");
        std::fs::create_dir_all(&subdir).unwrap();
        let file_path = base.join("sample.txt");
        std::fs::write(&file_path, b"ok").unwrap();
        let missing_path = base.join("missing.txt");

        let filtered = filter_existing_paths(vec![
            String::new(),
            file_path.to_string_lossy().to_string(),
            missing_path.to_string_lossy().to_string(),
            subdir.to_string_lossy().to_string(),
        ]);

        assert_eq!(
            filtered,
            vec![
                file_path.to_string_lossy().to_string(),
                subdir.to_string_lossy().to_string(),
            ]
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
