use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const MSG_TRAY: u32 = WM_APP + 1;
pub const MSG_MIRROR_SHOW: u32 = WM_APP + 2;
pub const MSG_MIRROR_FRAME: u32 = WM_APP + 3;
pub const MSG_MIRROR_CLOSE: u32 = WM_APP + 4;
pub const MSG_SERVER_FAILED: u32 = WM_APP + 5;
pub const MSG_SERVER_STOPPED: u32 = WM_APP + 6;
pub const MSG_PAIRING_SHOW: u32 = WM_APP + 7;

#[derive(Default)]
pub struct FrameStore {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub version: u64,
}

/// State shared between the receiver thread, the decoder and the UI thread.
pub struct SharedState {
    pub receiver_name: String,
    code: Mutex<String>,
    pub frame: Mutex<FrameStore>,
    pub frame_pending: AtomicBool,
    pub active_stream: AtomicU64,
    pub dismissed_stream: AtomicU64,
    pub server_error: Mutex<Option<String>>,
    next_stream: AtomicU64,
    tray_hwnd: AtomicIsize,
}

impl SharedState {
    pub fn new(receiver_name: String, code: String) -> Self {
        Self {
            receiver_name,
            code: Mutex::new(code),
            frame: Mutex::new(FrameStore::default()),
            frame_pending: AtomicBool::new(false),
            active_stream: AtomicU64::new(0),
            dismissed_stream: AtomicU64::new(0),
            server_error: Mutex::new(None),
            next_stream: AtomicU64::new(0),
            tray_hwnd: AtomicIsize::new(0),
        }
    }

    pub fn code(&self) -> String {
        self.code
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn set_code(&self, code: String) {
        *self
            .code
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = code;
    }

    pub fn set_tray_hwnd(&self, hwnd: HWND) {
        self.tray_hwnd.store(hwnd.0 as isize, Ordering::Release);
    }

    pub fn post(&self, message: u32, wparam: usize) {
        let raw = self.tray_hwnd.load(Ordering::Acquire);
        if raw == 0 {
            return;
        }
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(Some(hwnd), message, WPARAM(wparam), LPARAM(0));
        }
    }

    pub fn next_stream(&self) -> u64 {
        self.next_stream.fetch_add(1, Ordering::Relaxed) + 1
    }
}
