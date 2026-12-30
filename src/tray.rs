use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT,
    SetLastError, WPARAM,
};
use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, OpenMutexW};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, ChangeWindowMessageFilterEx, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GWLP_USERDATA,
    GetCursorPos, GetMessageW, GetWindowLongPtrW, HICON, IMAGE_ICON, KillTimer, LR_DEFAULTCOLOR,
    LR_SHARED, LoadImageW, MF_STRING, MSG, MSGFLT_ALLOW, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP,
    WM_CLOSE, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NCCREATE, WM_NULL, WM_RBUTTONUP,
    WM_TIMER, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::i18n;

const TRAY_CLASS: &str = "FOD_TrayHost_1109";
const TRAY_UID: u32 = 1;
const WM_TRAY: u32 = WM_APP + 17;
const MENU_OPEN: usize = 1001;
const MENU_EXIT: usize = 1002;
const ICON_TIMER_ID: usize = 1;
const INSTANCE_MUTEX: &str = "Local\\FOD_Tray_SingleInstance_1109";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    Exit,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

struct TrayWindowData {
    tx: Sender<TrayAction>,
    wake: Option<Wake>,
    icon: HICON,
    tooltip: String,
    icon_added: bool,
}

pub struct TrayHost {
    hwnd: Arc<AtomicIsize>,
    thread: Option<JoinHandle<()>>,
}

impl TrayHost {
    /// Removes the tray icon, destroys the hidden tray window and joins its thread.
    pub fn shutdown(&mut self) {
        if let Some(thread) = self.thread.take() {
            let hwnd = self.hwnd.swap(0, Ordering::SeqCst);
            if hwnd != 0 {
                unsafe {
                    PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
                }
            }
            let _ = thread.join();
        }
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn start_tray(
    tooltip: &str,
    wake: Option<Wake>,
) -> Result<(TrayHost, Receiver<TrayAction>), String> {
    let (tx, rx) = mpsc::channel::<TrayAction>();
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    let hwnd_shared = Arc::new(AtomicIsize::new(0));
    let thread_hwnd = Arc::clone(&hwnd_shared);
    let thread_tooltip = tooltip.to_owned();

    let handle = thread::Builder::new()
        .name("fod-tray".to_owned())
        .spawn(move || run_tray_thread(tx, wake, thread_tooltip, thread_hwnd, ready_tx))
        .map_err(|err| err.to_string())?;

    match ready_rx.recv() {
        Ok(Ok(())) => Ok((
            TrayHost {
                hwnd: hwnd_shared,
                thread: Some(handle),
            },
            rx,
        )),
        Ok(Err(err)) => {
            let _ = handle.join();
            Err(err)
        }
        Err(_) => {
            let _ = handle.join();
            Err("tray thread stopped before creating the icon".to_owned())
        }
    }
}

fn run_tray_thread(
    tx: Sender<TrayAction>,
    wake: Option<Wake>,
    tooltip: String,
    hwnd_shared: Arc<AtomicIsize>,
    ready_tx: mpsc::SyncSender<Result<(), String>>,
) {
    unsafe {
        let hinstance = GetModuleHandleW(ptr::null());
        if hinstance.is_null() {
            let _ = ready_tx.send(Err("GetModuleHandleW failed".to_owned()));
            return;
        }
        let icon = LoadImageW(
            hinstance,
            1usize as *const u16,
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTCOLOR | LR_SHARED,
        ) as HICON;
        if icon.is_null() {
            let _ = ready_tx.send(Err("could not load the application icon".to_owned()));
            return;
        }

        let class_w = wide(TRAY_CLASS);
        let window_title = wide("FPS Overlay Deteil - tray");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(tray_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: icon,
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_w.as_ptr(),
            hIconSm: icon,
        };
        if RegisterClassExW(&wc) == 0 {
            let _ = ready_tx.send(Err(format!("RegisterClassExW failed ({})", GetLastError())));
            return;
        }

        let data = Box::new(TrayWindowData {
            tx,
            wake,
            icon,
            tooltip,
            icon_added: false,
        });
        let data_ptr = Box::into_raw(data);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_w.as_ptr(),
            window_title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            data_ptr as *const c_void,
        );
        if hwnd.is_null() {
            drop(Box::from_raw(data_ptr));
            let _ = ready_tx.send(Err(format!("CreateWindowExW failed ({})", GetLastError())));
            return;
        }

        // Allow non-elevated shortcuts/second launches to ask this window to open the UI,
        // and let Explorer's TaskbarCreated broadcast reach the elevated tray host.
        ChangeWindowMessageFilterEx(hwnd, open_message(), MSGFLT_ALLOW, ptr::null_mut());
        ChangeWindowMessageFilterEx(
            hwnd,
            taskbar_created_message(),
            MSGFLT_ALLOW,
            ptr::null_mut(),
        );

        hwnd_shared.store(hwnd as isize, Ordering::SeqCst);
        {
            let data = &mut *data_ptr;
            ensure_icon(hwnd, data);
        }
        let _ = ready_tx.send(Ok(()));

        let mut msg: MSG = zeroed();
        loop {
            let result = GetMessageW(&mut msg, ptr::null_mut(), 0, 0);
            if result <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        hwnd_shared.store(0, Ordering::SeqCst);
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| {
        let name = wide("FOD_OpenMainWindow_1109");
        unsafe { RegisterWindowMessageW(name.as_ptr()) }
    })
}

fn taskbar_created_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| {
        let name = wide("TaskbarCreated");
        unsafe { RegisterWindowMessageW(name.as_ptr()) }
    })
}

fn dispatch(data: &TrayWindowData, action: TrayAction) {
    let _ = data.tx.send(action);
    if let Some(wake) = &data.wake {
        wake();
    }
}

unsafe fn add_icon(hwnd: HWND, data: &TrayWindowData) -> bool {
    let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = data.icon;
    for (slot, unit) in nid
        .szTip
        .iter_mut()
        .take(127)
        .zip(data.tooltip.encode_utf16())
    {
        *slot = unit;
    }
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) != 0 }
}

unsafe fn remove_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

unsafe fn ensure_icon(hwnd: HWND, data: &mut TrayWindowData) -> bool {
    if unsafe { add_icon(hwnd, data) } {
        data.icon_added = true;
        unsafe {
            KillTimer(hwnd, ICON_TIMER_ID);
        }
        true
    } else {
        data.icon_added = false;
        unsafe {
            SetTimer(hwnd, ICON_TIMER_ID, 1000, None);
        }
        false
    }
}

unsafe fn show_menu(hwnd: HWND, tx: Sender<TrayAction>, wake: Option<Wake>) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let (open_text, exit_text) = if i18n::is_russian() {
            (wide("Открыть"), wide("Выход"))
        } else {
            (wide("Open"), wide("Exit"))
        };
        AppendMenuW(menu, MF_STRING, MENU_OPEN, open_text.as_ptr());
        AppendMenuW(menu, MF_STRING, MENU_EXIT, exit_text.as_ptr());
        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        let action = match command as usize {
            MENU_OPEN => Some(TrayAction::Open),
            MENU_EXIT => Some(TrayAction::Exit),
            _ => None,
        };
        if let Some(action) = action {
            let _ = tx.send(action);
            if let Some(wake) = wake {
                wake();
            }
        }
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = lparam as *const CREATESTRUCTW;
        if !create.is_null() {
            let data = unsafe { (*create).lpCreateParams };
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, data as isize);
            }
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    let data_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut TrayWindowData;
    if data_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    if msg == open_message() {
        let data = unsafe { &*data_ptr };
        dispatch(data, TrayAction::Open);
        return 0;
    }
    if msg == taskbar_created_message() {
        let data = unsafe { &mut *data_ptr };
        data.icon_added = false;
        unsafe {
            ensure_icon(hwnd, data);
        }
        return 0;
    }

    match msg {
        WM_TRAY => {
            match lparam as u32 & 0xffff {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    let data = unsafe { &*data_ptr };
                    dispatch(data, TrayAction::Open);
                }
                WM_RBUTTONUP => {
                    let (tx, wake) = unsafe {
                        let data = &*data_ptr;
                        (data.tx.clone(), data.wake.clone())
                    };
                    unsafe { show_menu(hwnd, tx, wake) };
                }
                _ => {}
            }
            0
        }
        WM_TIMER => {
            let data = unsafe { &mut *data_ptr };
            if wparam == ICON_TIMER_ID && !data.icon_added {
                unsafe {
                    ensure_icon(hwnd, data);
                }
            }
            0
        }
        WM_CLOSE => {
            unsafe {
                remove_icon(hwnd);
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            unsafe {
                remove_icon(hwnd);
                KillTimer(hwnd, ICON_TIMER_ID);
                let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut TrayWindowData;
                if !ptr.is_null() {
                    drop(Box::from_raw(ptr));
                }
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// True when a hidden tray-host window (active or dormant FOD) exists in this session.
pub fn tray_host_present() -> bool {
    unsafe {
        let class_w = wide(TRAY_CLASS);
        !FindWindowW(class_w.as_ptr(), ptr::null()).is_null()
    }
}

/// Asks the running FOD tray host to show the main window.
pub fn post_open_to_existing() -> bool {
    unsafe {
        let class_w = wide(TRAY_CLASS);
        let hwnd = FindWindowW(class_w.as_ptr(), ptr::null());
        if hwnd.is_null() {
            return false;
        }
        PostMessageW(hwnd, open_message(), 0, 0) != 0
    }
}

/// Keeps the named single-instance mutex alive for the lifetime of the process.
pub struct SingleInstance {
    handle: HANDLE,
}

impl SingleInstance {
    pub fn acquire() -> Option<Self> {
        unsafe {
            SetLastError(0);
            let name = wide(INSTANCE_MUTEX);
            let handle = CreateMutexW(ptr::null(), 0, name.as_ptr());
            if handle.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                None
            } else {
                Some(Self { handle })
            }
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

pub fn instance_exists() -> bool {
    unsafe {
        let name = wide(INSTANCE_MUTEX);
        let handle = OpenMutexW(SYNCHRONIZE, 0, name.as_ptr());
        if handle.is_null() {
            false
        } else {
            CloseHandle(handle);
            true
        }
    }
}
