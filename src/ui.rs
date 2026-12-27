use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use tokio::sync::oneshot;
use windows::Win32::Foundation::{
    COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLACK_BRUSH, BeginPaint, BitBlt, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, COLORONCOLOR, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
    DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint, FF_DONTCARE, FONT_WEIGHT, FW_NORMAL,
    FW_SEMIBOLD, FillRect, GetDC, GetStockObject, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ,
    InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkMode,
    SetStretchBltMode, SetTextColor, StretchDIBits, TRANSPARENT, WHITE_BRUSH,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::SystemInformation::{
    ComputerNamePhysicalDnsHostname, GetComputerNameExW,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, AppendMenuW, CS_HREDRAW, CS_VREDRAW, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    GetMessageW, GetSystemMetrics, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IDI_APPLICATION,
    IsWindowVisible, LoadCursorW, LoadIconW, MB_ICONERROR, MB_OK, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, MSG, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SM_CXSCREEN, SM_CYSCREEN, SPI_GETWORKAREA, SW_HIDE, SW_SHOWNORMAL,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetForegroundWindow, SetWindowPos, ShowWindow, SystemParametersInfoW, TPM_RIGHTBUTTON,
    TrackPopupMenu, TranslateMessage, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY,
    WM_ENDSESSION, WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_PAINT,
    WM_QUERYENDSESSION, WM_RBUTTONUP, WM_SIZE, WNDCLASSEXW, WS_CAPTION, WS_OVERLAPPED,
    WS_OVERLAPPEDWINDOW, WS_SYSMENU,
};
use windows::core::{PCWSTR, PWSTR, w};

use crate::state::{
    MSG_MIRROR_CLOSE, MSG_MIRROR_FRAME, MSG_MIRROR_SHOW, MSG_PAIRING_SHOW, MSG_SERVER_FAILED,
    MSG_SERVER_STOPPED, MSG_TRAY, SharedState,
};

const TRAY_ICON_ID: u32 = 1;
const ID_COPY_CODE: u32 = 1;
const ID_QUIT: u32 = 2;

struct Ui {
    shared: Arc<SharedState>,
    tray_hwnd: AtomicIsize,
    tray_added: AtomicBool,
    mirror_hwnd: AtomicIsize,
    pairing_hwnd: AtomicIsize,
    quitting: AtomicBool,
    taskbar_created_msg: u32,
    shutdown: Mutex<Option<oneshot::Sender<()>>>,
    receiver: Mutex<Option<JoinHandle<()>>>,
}

static UI: OnceLock<Ui> = OnceLock::new();

thread_local! {
    static MIRROR_BACK_BUFFER: RefCell<Option<MirrorBackBuffer>> = const { RefCell::new(None) };
}

struct MirrorBackBuffer {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    width: i32,
    height: i32,
}

impl MirrorBackBuffer {
    fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        unsafe {
            let screen = GetDC(None);
            if screen.0.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(Some(screen));
            if dc.0.is_null() {
                let _ = ReleaseDC(None, screen);
                return None;
            }
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let _ = ReleaseDC(None, screen);
            if bitmap.0.is_null() {
                let _ = DeleteDC(dc);
                return None;
            }
            let previous = SelectObject(dc, HGDIOBJ(bitmap.0));
            if previous.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(dc);
                return None;
            }
            Some(Self {
                dc,
                bitmap,
                previous,
                width,
                height,
            })
        }
    }
}

impl Drop for MirrorBackBuffer {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.dc, self.previous);
            let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

fn ui() -> &'static Ui {
    UI.get().expect("UI initialized before message dispatch")
}

fn raw_hwnd(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

fn hwnd_raw(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn fill_fixed(buffer: &mut [u16], text: &str) {
    buffer.fill(0);
    let units = text.encode_utf16();
    for (slot, unit) in buffer.iter_mut().zip(units) {
        *slot = unit;
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Returns the desktop's network name for AirPlay advertisement.
pub fn computer_name() -> String {
    let mut buffer = [0u16; 256];
    let mut size = buffer.len() as u32;
    let result = unsafe {
        GetComputerNameExW(
            ComputerNamePhysicalDnsHostname,
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut size,
        )
    };
    if result.is_ok() && size > 0 {
        let name = String::from_utf16_lossy(&buffer[..size as usize]);
        if !name.trim().is_empty() {
            return name;
        }
    }
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "AirPlay Receiver".to_string())
}

pub fn error_box(text: &str) {
    let text = wide(text);
    let caption = wide("AirPlay Receiver");
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            PCWSTR(caption.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Registers window classes, creates the hidden tray window and shows the tray icon.
pub fn init(shared: Arc<SharedState>) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let module = unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
    let hinstance = HINSTANCE(module.0);
    let icon = unsafe { app_icon() };
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let black = unsafe { black_brush() };
    let white = unsafe { white_brush() };

    let tray_class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(tray_wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: HBRUSH::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: w!("AirPlayReceiverTray"),
        hIconSm: icon,
    };
    if unsafe { RegisterClassExW(&tray_class) } == 0 {
        return Err("cannot register tray window class".to_string());
    }
    let mirror_class = WNDCLASSEXW {
        lpfnWndProc: Some(mirror_wndproc),
        hbrBackground: black,
        lpszClassName: w!("AirPlayMirrorWindow"),
        ..tray_class
    };
    if unsafe { RegisterClassExW(&mirror_class) } == 0 {
        return Err("cannot register mirror window class".to_string());
    }
    let pairing_class = WNDCLASSEXW {
        lpfnWndProc: Some(pairing_wndproc),
        hbrBackground: white,
        lpszClassName: w!("AirPlayPairingWindow"),
        ..tray_class
    };
    if unsafe { RegisterClassExW(&pairing_class) } == 0 {
        return Err("cannot register pairing window class".to_string());
    }

    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    UI.set(Ui {
        shared: Arc::clone(&shared),
        tray_hwnd: AtomicIsize::new(0),
        tray_added: AtomicBool::new(false),
        mirror_hwnd: AtomicIsize::new(0),
        pairing_hwnd: AtomicIsize::new(0),
        quitting: AtomicBool::new(false),
        taskbar_created_msg,
        shutdown: Mutex::new(None),
        receiver: Mutex::new(None),
    })
    .map_err(|_| "UI already initialized".to_string())?;

    let tray_hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("AirPlayReceiverTray"),
            w!("AirPlay Receiver"),
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance),
            None,
        )
    }
    .map_err(|error| format!("cannot create tray window: {error}"))?;

    let ui = ui();
    ui.tray_hwnd.store(hwnd_raw(tray_hwnd), Ordering::Release);
    shared.set_tray_hwnd(tray_hwnd);
    unsafe {
        if !add_tray_icon(ui) {
            log::warn!("cannot add tray icon");
        }
        show_balloon(
            ui,
            "AirPlay Receiver",
            &format!(
                "{} is ready. Pairing code: {}",
                shared.receiver_name, shared.code
            ),
        );
    }
    Ok(())
}

/// Hands the receiver's shutdown signal and thread to the UI so Quit can stop it cleanly.
pub fn attach_receiver(shutdown: oneshot::Sender<()>, receiver: JoinHandle<()>) {
    let ui = ui();
    *lock(&ui.shutdown) = Some(shutdown);
    *lock(&ui.receiver) = Some(receiver);
}

/// Runs the Win32 message loop until the tray window closes.
pub fn run() -> i32 {
    let mut message = MSG::default();
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    message.wParam.0 as i32
}

fn tray_tip(shared: &SharedState) -> String {
    format!(
        "AirPlay Receiver ({})\nPairing code: {}",
        shared.receiver_name, shared.code
    )
}

unsafe fn app_icon() -> windows::Win32::UI::WindowsAndMessaging::HICON {
    let module = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    unsafe {
        LoadIconW(
            Some(HINSTANCE(module.0)),
            PCWSTR(std::ptr::without_provenance(1)),
        )
    }
    .or_else(|_| unsafe { LoadIconW(None, IDI_APPLICATION) })
    .unwrap_or_default()
}

fn notify_data(tray_hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: tray_hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    }
}

unsafe fn add_tray_icon(ui: &'static Ui) -> bool {
    let mut data = notify_data(raw_hwnd(ui.tray_hwnd.load(Ordering::Acquire)));
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = MSG_TRAY;
    data.hIcon = unsafe { app_icon() };
    fill_fixed(&mut data.szTip, &tray_tip(&ui.shared));
    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool();
    if added {
        ui.tray_added.store(true, Ordering::Release);
    }
    added
}

unsafe fn remove_tray_icon(ui: &'static Ui) {
    if ui.tray_added.swap(false, Ordering::AcqRel) {
        let data = notify_data(raw_hwnd(ui.tray_hwnd.load(Ordering::Acquire)));
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
    }
}

unsafe fn show_balloon(ui: &'static Ui, title: &str, text: &str) {
    if !ui.tray_added.load(Ordering::Acquire) {
        return;
    }
    let mut data = notify_data(raw_hwnd(ui.tray_hwnd.load(Ordering::Acquire)));
    data.uFlags = NIF_INFO;
    fill_fixed(&mut data.szInfoTitle, title);
    fill_fixed(&mut data.szInfo, text);
    data.dwInfoFlags = NIIF_INFO;
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

fn copy_code(ui: &'static Ui) {
    if unsafe { copy_text(&ui.shared.code) } {
        unsafe {
            show_balloon(
                ui,
                "AirPlay Receiver",
                &format!("Pairing code copied: {}", ui.shared.code),
            );
        }
    } else {
        log::warn!("cannot open clipboard");
    }
}

unsafe fn copy_text(text: &str) -> bool {
    let mut opened = false;
    for _ in 0..5 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if !opened {
        return false;
    }
    let units = wide(text);
    let copied = (|| -> Option<bool> {
        unsafe {
            EmptyClipboard().ok()?;
            let global =
                GlobalAlloc(GMEM_MOVEABLE, units.len() * std::mem::size_of::<u16>()).ok()?;
            let pointer = GlobalLock(global);
            if pointer.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(units.as_ptr(), pointer as *mut u16, units.len());
            let _ = GlobalUnlock(global);
            SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(global.0))).ok()?;
        }
        Some(true)
    })()
    .unwrap_or(false);
    let _ = unsafe { CloseClipboard() };
    copied
}

fn show_tray_menu(ui: &'static Ui) {
    let hwnd = raw_hwnd(ui.tray_hwnd.load(Ordering::Acquire));
    let code_label = wide(&format!("Pairing code: {}", ui.shared.code));
    let copy_label = wide("Copy pairing code");
    let quit_label = wide("Quit");
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(code_label.as_ptr()));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_COPY_CODE as usize,
            PCWSTR(copy_label.as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_QUIT as usize,
            PCWSTR(quit_label.as_ptr()),
        );
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
}

fn request_quit(ui: &'static Ui) {
    if ui.quitting.swap(true, Ordering::AcqRel) {
        return;
    }
    let sender = lock(&ui.shutdown).take();
    if let Some(sender) = sender {
        let _ = sender.send(());
    }
    let receiver = lock(&ui.receiver).take();
    match receiver {
        Some(receiver) => {
            let shared = Arc::clone(&ui.shared);
            std::thread::spawn(move || {
                let _ = receiver.join();
                shared.post(MSG_SERVER_STOPPED, 0);
            });
        }
        None => unsafe { finish_quit(ui) },
    }
}

unsafe fn finish_quit(ui: &'static Ui) {
    let mirror = ui.mirror_hwnd.swap(0, Ordering::AcqRel);
    if mirror != 0 {
        let _ = unsafe { DestroyWindow(raw_hwnd(mirror)) };
    }
    let pairing = ui.pairing_hwnd.swap(0, Ordering::AcqRel);
    if pairing != 0 {
        let _ = unsafe { DestroyWindow(raw_hwnd(pairing)) };
    }
    unsafe { remove_tray_icon(ui) };
    let tray = ui.tray_hwnd.load(Ordering::Acquire);
    if tray != 0 {
        let _ = unsafe { DestroyWindow(raw_hwnd(tray)) };
    }
    unsafe { PostQuitMessage(0) };
}

fn handle_server_failed(ui: &'static Ui) {
    let message = lock(&ui.shared.server_error)
        .take()
        .unwrap_or_else(|| "The AirPlay receiver stopped unexpectedly.".to_string());
    log::error!("receiver failed: {message}");
    error_box(&format!("AirPlay Receiver could not run.\n\n{message}"));
    unsafe { finish_quit(ui) };
}

fn is_mirror_visible(ui: &'static Ui) -> bool {
    let mirror = ui.mirror_hwnd.load(Ordering::Acquire);
    mirror != 0 && unsafe { IsWindowVisible(raw_hwnd(mirror)) }.as_bool()
}

fn show_pairing(ui: &'static Ui) {
    if is_mirror_visible(ui) {
        return;
    }
    let existing = ui.pairing_hwnd.load(Ordering::Acquire);
    let hwnd = if existing == 0 {
        let Some(hwnd) = create_pairing_window(ui) else {
            return;
        };
        ui.pairing_hwnd.store(hwnd_raw(hwnd), Ordering::Release);
        hwnd
    } else {
        raw_hwnd(existing)
    };
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            log::info!("showing pairing code");
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        }
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_NOTOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE,
        );
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn hide_pairing(ui: &'static Ui) {
    let pairing = ui.pairing_hwnd.load(Ordering::Acquire);
    if pairing != 0 {
        let _ = unsafe { ShowWindow(raw_hwnd(pairing), SW_HIDE) };
    }
}

fn work_area() -> RECT {
    let mut work = RECT::default();
    let have_work = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();
    if have_work {
        return work;
    }
    RECT {
        left: 0,
        top: 0,
        right: unsafe { GetSystemMetrics(SM_CXSCREEN) },
        bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) },
    }
}

fn create_pairing_window(ui: &'static Ui) -> Option<HWND> {
    let module = unsafe { GetModuleHandleW(None) }.ok()?;
    let work = work_area();
    let scale = f64::from(unsafe { GetDpiForSystem() }.max(96)) / 96.0;
    let client_width = (400.0 * scale).round() as i32;
    let client_height = (210.0 * scale).round() as i32;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: client_width,
        bottom: client_height,
    };
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
    unsafe {
        let _ = AdjustWindowRectEx(&mut rect, style, false, Default::default());
    }
    let window_width = rect.right - rect.left;
    let window_height = rect.bottom - rect.top;
    let work_width = (work.right - work.left).max(1);
    let work_height = (work.bottom - work.top).max(1);
    let x = work.left + (work_width - window_width) / 2;
    let y = work.top + (work_height - window_height) / 2;
    let title = wide(&format!("{} - Pairing Code", ui.shared.receiver_name));
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("AirPlayPairingWindow"),
            PCWSTR(title.as_ptr()),
            style,
            x,
            y,
            window_width,
            window_height,
            None,
            None,
            Some(HINSTANCE(module.0)),
            None,
        )
    }
    .ok()?;
    Some(hwnd)
}

fn show_mirror(ui: &'static Ui, stream_id: u64) {
    if stream_id == 0 || stream_id == ui.shared.dismissed_stream.load(Ordering::Acquire) {
        return;
    }
    let existing = ui.mirror_hwnd.load(Ordering::Acquire);
    let hwnd = if existing == 0 {
        let Some(hwnd) = create_mirror_window(ui) else {
            return;
        };
        ui.mirror_hwnd.store(hwnd_raw(hwnd), Ordering::Release);
        hwnd
    } else {
        raw_hwnd(existing)
    };
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        }
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_NOTOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE,
        );
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    hide_pairing(ui);
}

fn create_mirror_window(ui: &'static Ui) -> Option<HWND> {
    let (frame_width, frame_height) = {
        let store = lock(&ui.shared.frame);
        (store.width, store.height)
    };
    if frame_width == 0 || frame_height == 0 {
        return None;
    }
    let module = unsafe { GetModuleHandleW(None) }.ok()?;
    let work = work_area();
    let work_width = (work.right - work.left).max(1);
    let work_height = (work.bottom - work.top).max(1);
    let max_width = (f64::from(work_width) * 0.8).max(160.0);
    let max_height = (f64::from(work_height) * 0.8).max(120.0);
    let scale = (max_width / f64::from(frame_width))
        .min(max_height / f64::from(frame_height))
        .min(1.0);
    let client_width = (f64::from(frame_width) * scale).round().max(160.0) as i32;
    let client_height = (f64::from(frame_height) * scale).round().max(120.0) as i32;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: client_width,
        bottom: client_height,
    };
    let style = WS_OVERLAPPEDWINDOW;
    unsafe {
        let _ = AdjustWindowRectEx(&mut rect, style, false, Default::default());
    }
    let window_width = rect.right - rect.left;
    let window_height = rect.bottom - rect.top;
    let x = work.left + (work_width - window_width) / 2;
    let y = work.top + (work_height - window_height) / 2;
    let title = wide(&format!("{} - AirPlay", ui.shared.receiver_name));
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("AirPlayMirrorWindow"),
            PCWSTR(title.as_ptr()),
            style,
            x,
            y,
            window_width,
            window_height,
            None,
            None,
            Some(HINSTANCE(module.0)),
            None,
        )
    }
    .ok()?;
    log::info!("mirror window created");
    Some(hwnd)
}

fn fit_rect(
    client_width: i32,
    client_height: i32,
    frame_width: u32,
    frame_height: u32,
) -> Option<(i32, i32, i32, i32)> {
    if client_width <= 0 || client_height <= 0 || frame_width == 0 || frame_height == 0 {
        return None;
    }
    let scale = (f64::from(client_width) / f64::from(frame_width))
        .min(f64::from(client_height) / f64::from(frame_height));
    let width = ((f64::from(frame_width) * scale).round() as i32).clamp(1, client_width);
    let height = ((f64::from(frame_height) * scale).round() as i32).clamp(1, client_height);
    Some((
        width,
        height,
        (client_width - width) / 2,
        (client_height - height) / 2,
    ))
}

unsafe fn black_brush() -> HBRUSH {
    HBRUSH(unsafe { GetStockObject(BLACK_BRUSH) }.0)
}

unsafe fn white_brush() -> HBRUSH {
    HBRUSH(unsafe { GetStockObject(WHITE_BRUSH) }.0)
}

unsafe fn create_font(height: f32, weight: FONT_WEIGHT) -> HFONT {
    unsafe {
        CreateFontW(
            -(height.round() as i32),
            0,
            0,
            0,
            weight.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            u32::from(DEFAULT_PITCH.0 | FF_DONTCARE.0),
            w!("Segoe UI"),
        )
    }
}

unsafe fn paint_pairing(hwnd: HWND) {
    let ui = ui();
    let mut paint = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut paint) };
    let mut client = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut client) };
    let width = client.right - client.left;
    let height = client.bottom - client.top;
    if width > 0 && height > 0 {
        let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
        let label_font = unsafe { create_font(18.0 * scale, FW_NORMAL) };
        let code_font = unsafe { create_font(72.0 * scale, FW_SEMIBOLD) };
        unsafe {
            FillRect(hdc, &client, white_brush());
            SetBkMode(hdc, TRANSPARENT);
            let old_font = SelectObject(hdc, HGDIOBJ(label_font.0));
            SetTextColor(hdc, COLORREF(0x00707070));
            let mut label = wide("Pairing code");
            let label_len = label.len() - 1;
            let label_top = (height as f32 * 0.24).round() as i32;
            let mut label_rect = RECT {
                left: 0,
                top: label_top,
                right: width,
                bottom: label_top + (24.0 * scale).round() as i32,
            };
            DrawTextW(
                hdc,
                &mut label[..label_len],
                &mut label_rect as *mut RECT,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(hdc, HGDIOBJ(code_font.0));
            SetTextColor(hdc, COLORREF(0x00202020));
            let mut code = wide(&ui.shared.code);
            let code_len = code.len() - 1;
            let code_top = (height as f32 * 0.42).round() as i32;
            let mut code_rect = RECT {
                left: 0,
                top: code_top,
                right: width,
                bottom: code_top + (84.0 * scale).round() as i32,
            };
            DrawTextW(
                hdc,
                &mut code[..code_len],
                &mut code_rect as *mut RECT,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(hdc, old_font);
            let _ = DeleteObject(HGDIOBJ(label_font.0));
            let _ = DeleteObject(HGDIOBJ(code_font.0));
        }
    }
    let _ = unsafe { EndPaint(hwnd, &paint) };
}

unsafe fn paint_mirror(hwnd: HWND) {
    let ui = ui();
    let mut paint = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut paint) };
    let mut client = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut client) };
    let width = client.right - client.left;
    let height = client.bottom - client.top;
    let black = unsafe { black_brush() };
    if width > 0 && height > 0 {
        MIRROR_BACK_BUFFER.with(|cell| {
            let mut slot = cell.borrow_mut();
            if !matches!(
                slot.as_ref(),
                Some(buffer) if buffer.width == width && buffer.height == height
            ) {
                *slot = MirrorBackBuffer::new(width, height);
            }
            let Some(buffer) = slot.as_ref() else {
                unsafe {
                    FillRect(hdc, &client, black);
                }
                return;
            };
            let target = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            unsafe {
                FillRect(buffer.dc, &target, black);
            }
            {
                let store = lock(&ui.shared.frame);
                let expected = (store.width as usize)
                    .saturating_mul(store.height as usize)
                    .saturating_mul(4);
                if let Some((frame_width, frame_height, x, y)) =
                    fit_rect(width, height, store.width, store.height)
                    && store.pixels.len() == expected
                {
                    let info = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: store.width as i32,
                            biHeight: -(store.height as i32),
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    unsafe {
                        // COLORONCOLOR keeps scaling fast enough for 1080p frames; HALFTONE is too slow.
                        SetStretchBltMode(buffer.dc, COLORONCOLOR);
                        StretchDIBits(
                            buffer.dc,
                            x,
                            y,
                            frame_width,
                            frame_height,
                            0,
                            0,
                            store.width as i32,
                            store.height as i32,
                            Some(store.pixels.as_ptr() as *const c_void),
                            &info,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    }
                }
            }
            let _ = unsafe { BitBlt(hdc, 0, 0, width, height, Some(buffer.dc), 0, 0, SRCCOPY) };
        });
    }
    let _ = unsafe { EndPaint(hwnd, &paint) };
}

fn invalidate_mirror_if_visible(ui: &'static Ui) {
    let mirror = ui.mirror_hwnd.load(Ordering::Acquire);
    if mirror != 0 && unsafe { IsWindowVisible(raw_hwnd(mirror)) }.as_bool() {
        let _ = unsafe { InvalidateRect(Some(raw_hwnd(mirror)), None, false) };
    }
}

unsafe extern "system" fn tray_wndproc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ui = ui();
    match message {
        MSG_TRAY => {
            let event = (lparam.0 & 0xffff) as u32;
            match event {
                WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_menu(ui),
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => copy_code(ui),
                _ => {}
            }
            LRESULT(0)
        }
        MSG_MIRROR_SHOW => {
            let stream_id = wparam.0 as u64;
            ui.shared.frame_pending.store(false, Ordering::Release);
            if stream_id == ui.shared.active_stream.load(Ordering::Acquire) {
                show_mirror(ui, stream_id);
            }
            LRESULT(0)
        }
        MSG_MIRROR_FRAME => {
            let stream_id = wparam.0 as u64;
            ui.shared.frame_pending.store(false, Ordering::Release);
            if stream_id == ui.shared.active_stream.load(Ordering::Acquire) {
                invalidate_mirror_if_visible(ui);
            }
            LRESULT(0)
        }
        MSG_MIRROR_CLOSE => {
            let stream_id = wparam.0 as u64;
            if stream_id == ui.shared.active_stream.load(Ordering::Acquire) {
                let mirror = ui.mirror_hwnd.load(Ordering::Acquire);
                if mirror != 0 {
                    let _ = unsafe { ShowWindow(raw_hwnd(mirror), SW_HIDE) };
                }
            }
            LRESULT(0)
        }
        MSG_PAIRING_SHOW => {
            show_pairing(ui);
            LRESULT(0)
        }
        MSG_SERVER_FAILED => {
            handle_server_failed(ui);
            LRESULT(0)
        }
        MSG_SERVER_STOPPED => {
            unsafe { finish_quit(ui) };
            LRESULT(0)
        }
        WM_COMMAND => {
            match (wparam.0 & 0xffff) as u32 {
                ID_COPY_CODE => copy_code(ui),
                ID_QUIT => request_quit(ui),
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            request_quit(ui);
            LRESULT(0)
        }
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                unsafe { finish_quit(ui) };
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { remove_tray_icon(ui) };
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            if ui.taskbar_created_msg != 0 && message == ui.taskbar_created_msg {
                ui.tray_added.store(false, Ordering::Release);
                if unsafe { add_tray_icon(ui) } {
                    unsafe {
                        show_balloon(ui, "AirPlay Receiver", &tray_tip(&ui.shared));
                    }
                }
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
    }
}

unsafe extern "system" fn pairing_wndproc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_PAINT => {
            unsafe { paint_pairing(hwnd) };
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_CLOSE => {
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
            LRESULT(0)
        }
        WM_DESTROY => {
            let ui = ui();
            if ui.pairing_hwnd.load(Ordering::Acquire) == hwnd_raw(hwnd) {
                ui.pairing_hwnd.store(0, Ordering::Release);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

unsafe extern "system" fn mirror_wndproc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_PAINT => {
            unsafe { paint_mirror(hwnd) };
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_CLOSE => {
            let ui = ui();
            let active = ui.shared.active_stream.load(Ordering::Acquire);
            ui.shared.dismissed_stream.store(active, Ordering::Release);
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
            LRESULT(0)
        }
        WM_DESTROY => {
            let ui = ui();
            if ui.mirror_hwnd.load(Ordering::Acquire) == hwnd_raw(hwnd) {
                ui.mirror_hwnd.store(0, Ordering::Release);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_airplay::{Renderer, VideoCodec, VideoConfig, VideoFrame};
    use windows::Win32::Graphics::Gdi::GetPixel;

    use crate::decoder::sample_access_units;
    use crate::renderer::DesktopRenderer;

    #[test]
    fn fit_rect_letterboxes_without_stretching() {
        assert_eq!(fit_rect(1000, 1000, 1920, 1080), Some((1000, 563, 0, 218)));
        assert_eq!(fit_rect(800, 600, 400, 400), Some((600, 600, 100, 0)));
        assert_eq!(fit_rect(0, 600, 400, 400), None);
        assert_eq!(fit_rect(800, 600, 0, 400), None);
    }

    fn wait_until<T>(timeout: Duration, mut check: impl FnMut() -> Option<T>) -> T {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            if let Some(value) = check() {
                return value;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for UI state"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn mirror_visible() -> Option<isize> {
        let raw = UI.get()?.mirror_hwnd.load(Ordering::Acquire);
        (raw != 0 && unsafe { IsWindowVisible(raw_hwnd(raw)) }.as_bool()).then_some(raw)
    }

    fn mirror_painted(raw: isize) -> Option<()> {
        let hwnd = raw_hwnd(raw);
        unsafe {
            let hdc = GetDC(Some(hwnd));
            if hdc.0.is_null() {
                return None;
            }
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            let mut painted = false;
            for fy in [1, 2, 3] {
                for fx in [1, 2, 3] {
                    let pixel = GetPixel(
                        hdc,
                        (rect.right - rect.left) * fx / 4,
                        (rect.bottom - rect.top) * fy / 4,
                    );
                    if pixel.0 != 0 && pixel.0 != u32::MAX {
                        painted = true;
                    }
                }
            }
            let _ = ReleaseDC(Some(hwnd), hdc);
            painted.then_some(())
        }
    }

    fn pairing_visible() -> Option<isize> {
        let raw = UI.get()?.pairing_hwnd.load(Ordering::Acquire);
        (raw != 0 && unsafe { IsWindowVisible(raw_hwnd(raw)) }.as_bool()).then_some(raw)
    }

    fn pairing_hidden() -> Option<()> {
        match UI.get().map(|ui| ui.pairing_hwnd.load(Ordering::Acquire)) {
            Some(0) => Some(()),
            Some(raw) if !unsafe { IsWindowVisible(raw_hwnd(raw)) }.as_bool() => Some(()),
            _ => None,
        }
    }

    fn mirror_hidden() -> Option<()> {
        match UI.get().map(|ui| ui.mirror_hwnd.load(Ordering::Acquire)) {
            Some(0) => Some(()),
            Some(raw) if !unsafe { IsWindowVisible(raw_hwnd(raw)) }.as_bool() => Some(()),
            _ => None,
        }
    }

    fn push_sample(stream: &dyn rust_airplay::VideoStream) {
        for (index, unit) in sample_access_units().iter().enumerate() {
            stream
                .push(VideoFrame {
                    data: unit.to_vec(),
                    timestamp: index as u64 * 3000,
                    keyframe: index == 0,
                })
                .unwrap();
        }
    }

    fn open_sample_stream(renderer: &DesktopRenderer) -> Box<dyn rust_airplay::VideoStream> {
        renderer
            .open_video(VideoConfig {
                width: Some(320),
                height: Some(240),
                codec: VideoCodec::H264,
            })
            .unwrap()
    }

    #[test]
    fn video_frames_open_hide_and_reopen_the_mirror_window() {
        let shared = Arc::new(SharedState::new(
            "Test Receiver".to_string(),
            "123456".to_string(),
        ));
        let ui_shared = Arc::clone(&shared);
        let ui_thread = std::thread::spawn(move || {
            init(ui_shared).expect("initialize UI");
            let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
            let receiver = std::thread::spawn(move || {
                let _ = shutdown_rx.blocking_recv();
            });
            attach_receiver(shutdown_tx, receiver);
            run()
        });

        wait_until(Duration::from_secs(10), || {
            UI.get()
                .filter(|ui| {
                    ui.tray_hwnd.load(Ordering::Acquire) != 0
                        && ui.receiver.lock().unwrap().is_some()
                })
                .map(|_| ())
        });

        let tray = raw_hwnd(UI.get().unwrap().tray_hwnd.load(Ordering::Acquire));
        let request_pairing = || unsafe {
            let _ = PostMessageW(Some(tray), MSG_PAIRING_SHOW, WPARAM(0), LPARAM(0));
        };
        request_pairing();
        let pairing = wait_until(Duration::from_secs(5), pairing_visible);
        unsafe {
            let _ = PostMessageW(Some(raw_hwnd(pairing)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        wait_until(Duration::from_secs(5), pairing_hidden);

        request_pairing();
        wait_until(Duration::from_secs(5), pairing_visible);
        let renderer = DesktopRenderer::new(Arc::clone(&shared));
        let first = open_sample_stream(&renderer);
        push_sample(first.as_ref());
        let mirror = wait_until(Duration::from_secs(10), mirror_visible);
        wait_until(Duration::from_secs(5), pairing_hidden);
        wait_until(Duration::from_secs(5), || mirror_painted(mirror));
        {
            let store = lock(&shared.frame);
            assert_eq!((store.width, store.height), (320, 240));
            assert_eq!(store.pixels.len(), 320 * 240 * 4);
            let first_pixel = store.pixels[..4].to_vec();
            assert!(
                store
                    .pixels
                    .chunks_exact(4)
                    .any(|pixel| pixel != first_pixel),
                "mirror should hold the decoded picture"
            );
        }

        unsafe {
            let _ = PostMessageW(Some(raw_hwnd(mirror)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        wait_until(Duration::from_secs(5), mirror_hidden);

        request_pairing();
        wait_until(Duration::from_secs(5), pairing_visible);
        let second = open_sample_stream(&renderer);
        push_sample(second.as_ref());
        let mirror = wait_until(Duration::from_secs(10), mirror_visible);
        wait_until(Duration::from_secs(5), pairing_hidden);
        request_pairing();
        std::thread::sleep(Duration::from_millis(50));
        assert!(
            pairing_hidden().is_some(),
            "mirroring must not raise the pairing prompt"
        );

        first.close().unwrap();
        drop(first);
        std::thread::sleep(Duration::from_millis(50));
        assert!(
            unsafe { IsWindowVisible(raw_hwnd(mirror)) }.as_bool(),
            "closing an old stream must not hide a newer mirror"
        );

        second.close().unwrap();
        wait_until(Duration::from_secs(5), mirror_hidden);
        drop(second);

        unsafe {
            let _ = PostMessageW(Some(tray), WM_COMMAND, WPARAM(ID_QUIT as usize), LPARAM(0));
        }
        assert_eq!(ui_thread.join().unwrap(), 0);
    }
}
