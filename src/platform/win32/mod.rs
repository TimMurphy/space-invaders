//! Windows: Win32 window, WASAPI sound.

mod wasapi;

pub use wasapi::run_audio;

use super::{Key, Keys, Result, Window};
use crate::video;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLACK_BRUSH, DIB_RGB_COLORS, GetDC, GetMonitorInfoW,
    GetStockObject, HBRUSH, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, ReleaseDC,
    SetDIBitsToDevice, ValidateRect,
};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, HTCLIENT, MB_ICONERROR, MB_OK, MSG, MessageBoxW, PM_REMOVE, PeekMessageW,
    RegisterClassExW, SW_SHOW, SetCursor, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
    WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_PAINT, WM_QUIT, WM_SETCURSOR,
    WM_SIZE, WM_SYSKEYDOWN, WM_SYSKEYUP, WNDCLASSEXW, WS_EX_APPWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{HSTRING, w};

/// Called first thing in main. Release builds have no console of their own, so attach to
/// the terminal that started the game (if any) so warnings still reach stderr.
pub fn init() {
    // SAFETY: plain Win32 calls with no pointers.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Shows a fatal error. A game started from Explorer has no console, so use a message box.
pub fn report_fatal(msg: &str) {
    eprintln!("space-invaders: {msg}");
    // SAFETY: valid, null-terminated wide strings.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(msg),
            w!("Space Invaders"),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn open_window(title: &str, requested: Option<&str>) -> Result<Box<dyn Window>> {
    if requested.is_some() {
        eprintln!("space-invaders: --backend only applies on Linux; ignoring it");
    }
    Ok(Box::new(Win32Window::open(title)?))
}

/// Maps a PC keyboard scan code (set 1, physical key position) to a game control.
fn scancode_key(scan: u32) -> Option<Key> {
    match scan {
        0x33 => Some(Key::Left),   // , <
        0x34 => Some(Key::Right),  // . >
        0x39 => Some(Key::Fire),   // Space
        0x17 => Some(Key::Coin),   // I
        0x1F => Some(Key::Start1), // S
        0x20 => Some(Key::Start2), // D
        0x01 => Some(Key::Quit),   // Esc
        _ => None,
    }
}

/// State the window procedure writes to. Boxed so its address is stable.
#[derive(Default)]
struct Shared {
    keys: Keys,
    closed: bool,
    width: i32,
    height: i32,
}

pub struct Win32Window {
    hwnd: HWND,
    shared: Box<Shared>,
    buf: Vec<u32>,
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: GWLP_USERDATA is either 0 (during creation/destruction) or points at the
    // window's live `Shared`, which outlives the window.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Shared;
        let Some(s) = ptr.as_mut() else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        match msg {
            WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
                let lp = lparam.0 as u32;
                let scan = (lp >> 16) & 0xFF;
                let extended = lp & (1 << 24) != 0;
                let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                if !extended && let Some(k) = scancode_key(scan) {
                    s.keys.set(k, down);
                }
                if msg == WM_SYSKEYDOWN || msg == WM_SYSKEYUP {
                    // Keep Alt+F4 and friends working.
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                LRESULT(0)
            }
            // Releases while unfocused never arrive, so forget everything.
            WM_KILLFOCUS => {
                s.keys = Keys::default();
                LRESULT(0)
            }
            WM_SIZE => {
                s.width = (lparam.0 & 0xFFFF) as i32;
                s.height = ((lparam.0 >> 16) & 0xFFFF) as i32;
                LRESULT(0)
            }
            // Hide the pointer over the game.
            WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => {
                SetCursor(None);
                LRESULT(1)
            }
            WM_CLOSE => {
                s.closed = true;
                LRESULT(0)
            }
            // Every frame is drawn anyway.
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

impl Win32Window {
    fn open(title: &str) -> Result<Self> {
        // SAFETY: standard Win32 window setup; every pointer passed is valid for the call.
        unsafe {
            // Real pixels on HiDPI screens, so the integer scaling stays sharp.
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

            let instance = GetModuleHandleW(None)?;
            let class_name = w!("SpaceInvadersWindow");
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: class_name,
                ..Default::default()
            };
            if RegisterClassExW(&class) == 0 {
                return Err(windows::core::Error::from_thread().into());
            }

            // Borderless window covering the primary monitor: fullscreen with no title bar.
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return Err("couldn't read the monitor size".into());
            }
            let r = info.rcMonitor;
            let mut shared = Box::new(Shared {
                width: r.right - r.left,
                height: r.bottom - r.top,
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                class_name,
                &HSTRING::from(title),
                WS_POPUP | WS_VISIBLE,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut *shared as *mut Shared as isize);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);

            let mut client = RECT::default();
            if GetClientRect(hwnd, &mut client).is_ok() {
                shared.width = client.right - client.left;
                shared.height = client.bottom - client.top;
            }
            Ok(Win32Window {
                hwnd,
                shared,
                buf: Vec::new(),
            })
        }
    }
}

impl Window for Win32Window {
    fn pump(&mut self) -> Result<Option<Keys>> {
        let mut msg = MSG::default();
        // SAFETY: msg is a valid MSG for each call.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    self.shared.closed = true;
                }
                DispatchMessageW(&msg);
            }
        }
        Ok((!self.shared.closed).then_some(self.shared.keys))
    }

    fn present(&mut self, px: &[u8]) -> Result<()> {
        let (w, h) = (self.shared.width, self.shared.height);
        if w <= 0 || h <= 0 {
            return Ok(());
        }
        self.buf.resize(w as usize * h as usize, 0);
        video::compose(px, &mut self.buf, w as usize, h as usize, w as usize);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // negative: rows run top to bottom
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: buf holds w*h 32-bit pixels, matching bmi.
        unsafe {
            let hdc = GetDC(Some(self.hwnd));
            SetDIBitsToDevice(
                hdc,
                0,
                0,
                w as u32,
                h as u32,
                0,
                0,
                0,
                h as u32,
                self.buf.as_ptr().cast(),
                &bmi,
                DIB_RGB_COLORS,
            );
            ReleaseDC(Some(self.hwnd), hdc);
        }
        Ok(())
    }
}

impl Drop for Win32Window {
    fn drop(&mut self) {
        // SAFETY: detach the state pointer before the window goes away.
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scancodes_match_spec_keys() {
        assert_eq!(scancode_key(0x33), Some(Key::Left));
        assert_eq!(scancode_key(0x34), Some(Key::Right));
        assert_eq!(scancode_key(0x39), Some(Key::Fire));
        assert_eq!(scancode_key(0x17), Some(Key::Coin));
        assert_eq!(scancode_key(0x1F), Some(Key::Start1));
        assert_eq!(scancode_key(0x20), Some(Key::Start2));
        assert_eq!(scancode_key(0x01), Some(Key::Quit));
        assert_eq!(scancode_key(0x1E), None); // A
    }
}
