//! Small Win32 helpers that Frust does not expose:
//! * the logical client size of our own window (used by the pane dividers to
//!   turn pointer deltas into a split ratio);
//! * the `HTML Format` (CF_HTML) payload of the clipboard, for the
//!   "keep formatting" paste mode.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    type Hwnd = isize;
    type Handle = isize;
    type Bool = i32;

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    unsafe extern "system" {
        fn GetCurrentProcessId() -> u32;
        fn EnumWindows(cb: unsafe extern "system" fn(Hwnd, isize) -> Bool, lparam: isize) -> Bool;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: Hwnd) -> Bool;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> Bool;
        fn GetDpiForWindow(hwnd: Hwnd) -> u32;
        fn OpenClipboard(hwnd: Hwnd) -> Bool;
        fn CloseClipboard() -> Bool;
        fn GetClipboardData(format: u32) -> Handle;
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
        fn GlobalLock(handle: Handle) -> *mut c_void;
        fn GlobalUnlock(handle: Handle) -> Bool;
        fn GlobalSize(handle: Handle) -> usize;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> Bool;
        fn GetModuleHandleW(name: *const u16) -> isize;
        fn LoadImageW(
            instance: isize,
            name: *const u16,
            kind: u32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> Handle;
        fn SendMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn SetClassLongPtrW(hwnd: Hwnd, index: i32, value: isize) -> isize;
    }

    /// Find the app's real top-level window. `EnumWindows` also visits
    /// winit's tiny "Winit Thread Event Target" helper, so pick the largest
    /// visible window that belongs to this process.
    unsafe extern "system" fn enum_main_proc(hwnd: Hwnd, lparam: isize) -> Bool {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid != unsafe { GetCurrentProcessId() } || unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return 1;
        }
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        if w < 200 || h < 100 {
            return 1;
        }
        let slot = unsafe { &mut *(lparam as *mut (Hwnd, i32)) };
        let area = w * h;
        if area > slot.1 {
            slot.0 = hwnd;
            slot.1 = area;
        }
        1
    }

    fn main_window() -> Option<Hwnd> {
        let mut best: (Hwnd, i32) = (0, 0);
        unsafe { EnumWindows(enum_main_proc, &mut best as *mut (Hwnd, i32) as isize) };
        (best.0 != 0).then_some(best.0)
    }

    /// Replace the RGBA HICON winit creates at window creation with the
    /// multi-resolution icons embedded from `assets/doclite.ico`, and also put
    /// them on the window class. Windows 11's taskbar resolves the window icon
    /// at its own DPI; a standard 32/48px resource icon (plus the class-icon
    /// fallback) is what the shell reliably draws, instead of its generic
    /// executable fallback.
    pub fn install_taskbar_icon() -> bool {
        const WM_SETICON: u32 = 0x0080;
        const IMAGE_ICON: u32 = 1;
        const GCLP_HICON: i32 = -14;
        const GCLP_HICONSM: i32 = -34;
        let Some(hwnd) = main_window() else {
            return false;
        };
        let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
        if instance == 0 {
            return false;
        }
        // build.rs embeds assets/doclite.ico as resource id 1.
        let small = unsafe { LoadImageW(instance, 1 as *const u16, IMAGE_ICON, 32, 32, 0) };
        let big = unsafe { LoadImageW(instance, 1 as *const u16, IMAGE_ICON, 48, 48, 0) };
        if big == 0 && small == 0 {
            return false;
        }
        let small = if small != 0 { small } else { big };
        let big = if big != 0 { big } else { small };
        unsafe {
            SendMessageW(hwnd, WM_SETICON, 0, small);
            SendMessageW(hwnd, WM_SETICON, 1, big);
            SetClassLongPtrW(hwnd, GCLP_HICON, big);
            SetClassLongPtrW(hwnd, GCLP_HICONSM, small);
        }
        true
    }

    unsafe extern "system" fn enum_proc(hwnd: Hwnd, lparam: isize) -> Bool {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == unsafe { GetCurrentProcessId() } && unsafe { IsWindowVisible(hwnd) } != 0 {
            unsafe { *(lparam as *mut Hwnd) = hwnd };
            return 0;
        }
        1
    }

    fn own_window() -> Option<Hwnd> {
        let mut found: Hwnd = 0;
        unsafe { EnumWindows(enum_proc, &mut found as *mut Hwnd as isize) };
        (found != 0).then_some(found)
    }

    /// Logical (96-dpi) client size of this process' visible top-level window.
    pub fn client_logical_size() -> Option<(f32, f32)> {
        let hwnd = own_window()?;
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        let mut dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            dpi = 96;
        }
        let scale = 96.0 / dpi as f32;
        let w = (rect.right - rect.left) as f32 * scale;
        let h = (rect.bottom - rect.top) as f32 * scale;
        Some((w, h))
    }

    /// The `HTML Format` payload on the clipboard, sliced to the fragment
    /// between `<!--StartFragment-->` and `<!--EndFragment-->`.
    pub fn clipboard_html() -> Option<String> {
        let name: Vec<u16> = "HTML Format"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let fmt = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
        if fmt == 0 {
            return None;
        }
        if unsafe { OpenClipboard(0) } == 0 {
            return None;
        }
        let mut out = None;
        let handle = unsafe { GetClipboardData(fmt) };
        if handle != 0 {
            let ptr = unsafe { GlobalLock(handle) } as *const u8;
            if !ptr.is_null() {
                let len = unsafe { GlobalSize(handle) };
                if len > 0 {
                    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
                    let text = String::from_utf8_lossy(bytes);
                    out = extract_fragment(&text);
                }
                unsafe { GlobalUnlock(handle) };
            }
        }
        unsafe { CloseClipboard() };
        out
    }

    fn extract_fragment(raw: &str) -> Option<String> {
        const START: &str = "<!--StartFragment-->";
        const END: &str = "<!--EndFragment-->";
        if let (Some(a), Some(b)) = (raw.find(START), raw.find(END))
            && b > a + START.len()
        {
            return Some(raw[a + START.len()..b].to_string());
        }
        // Header offsets: StartFragment / EndFragment are UTF-8 byte offsets
        // into the whole payload.
        let field = |key: &str| -> Option<usize> {
            raw.lines()
                .take_while(|l| !l.trim_start().starts_with('<'))
                .find_map(|l| l.strip_prefix(key))
                .and_then(|v| v.trim().parse::<usize>().ok())
        };
        let start = field("StartFragment:")?;
        let end = field("EndFragment:")?.min(raw.len());
        if end > start && start < raw.len() && raw.is_char_boundary(start) && raw.is_char_boundary(end)
        {
            Some(raw[start..end].to_string())
        } else {
            None
        }
    }
}

#[cfg(windows)]
pub use imp::{client_logical_size, clipboard_html, install_taskbar_icon};

#[cfg(not(windows))]
pub fn install_taskbar_icon() -> bool {
    false
}

#[cfg(not(windows))]
pub fn client_logical_size() -> Option<(f32, f32)> {
    None
}

#[cfg(not(windows))]
pub fn clipboard_html() -> Option<String> {
    None
}