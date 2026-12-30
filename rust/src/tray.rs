//! The icon in the tray, its menu, and the shortcut. It checks nothing by itself.
use crate::checks::Wire;
use crate::lang::t;
use crate::main_window::MainWindow;
use crate::paint::{menu_icon, read_theme, theme, wire, with_dot};
use crate::programs::{narrow, wide};
use crate::{ejects, hub, main_window, settings, widget};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::DeleteObject;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const ICON: u32 = WM_APP + 1;
thread_local!(static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) });
// What the icon tells: whether it has a red dot, and its words.
thread_local!(static STATUS: RefCell<(HICON, String)> = const { RefCell::new((null_mut(), String::new())) });

pub fn start() {
    unsafe {
        // Sent when Explorer restarts and forgets every icon.
        TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        show_icon(NIM_ADD);
        if RegisterHotKey(hub(), 1, MOD_ALT | MOD_WIN | MOD_NOREPEAT, 'U' as u32) == 0 {
            notify(t("Win + Alt + U is taken by another program. Click the plug in the tray instead."));
        }
    }
    ejects::watch();
    widget::show(widget::wanted());
    if widget::wanted() == widget::TRAY {
        settings::bring_icon_in_sight(false);
    }
}

pub fn stop() {
    widget::show(widget::OFF);
    show_icon(NIM_DELETE);
}

fn icon(flags: u32) -> NOTIFYICONDATAW {
    let mut icon = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hub(), uID: 1, uFlags: flags, uCallbackMessage: ICON, ..Default::default() };
    STATUS.with_borrow(|(dotted, words)| {
        icon.hIcon = if dotted.is_null() { load_icon(SM_CXSMICON) } else { *dotted };
        copy(&mut icon.szTip, format!("What's using it?\n{words}").trim_end());
    });
    icon
}

/// Our own icon, at one of the sizes Windows uses.
pub fn load_icon(metric: SYSTEM_METRICS_INDEX) -> HICON {
    unsafe {
        let size = GetSystemMetrics(metric);
        LoadImageW(GetModuleHandleW(null()), 1 as _, IMAGE_ICON, size, size, LR_SHARED)
    }
}

fn copy(room: &mut [u16], text: &str) {
    let last = room.len() - 1;
    for (to, from) in room[..last].iter_mut().zip(text.encode_utf16()) {
        *to = from;
    }
}

fn show_icon(action: NOTIFY_ICON_MESSAGE) {
    unsafe { Shell_NotifyIconW(action, &icon(NIF_MESSAGE | NIF_ICON | NIF_TIP)) };
}

/// Says on the icon what is in use: with a red dot when that is private, and in words under the mouse.
pub fn tell(private: bool, words: String) {
    let dotted = if private { with_dot(load_icon(SM_CXSMICON), unsafe { GetSystemMetrics(SM_CXSMICON) }, wire(Wire::Privacy)) } else { null_mut() };
    let (old, _) = STATUS.replace((dotted, words));
    show_icon(NIM_MODIFY);
    if !old.is_null() {
        unsafe { DestroyIcon(old) };
    }
}

/// Where the icon is on the screen.
pub fn place() -> Option<RECT> {
    let icon = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: hub(), uID: 1, ..Default::default() };
    let mut place = RECT::default();
    (unsafe { Shell_NotifyIconGetRect(&icon, &mut place) } == 0).then_some(place)
}

/// After a change of light or dark, in Windows or in our settings.
pub fn follow_theme() {
    widget::redraw();
    if let Some(window) = MainWindow::current() {
        window.recolour();
    }
}

pub fn notify(text: &str) {
    let mut icon = icon(NIF_INFO);
    copy(&mut icon.szInfoTitle, "What's using it?");
    copy(&mut icon.szInfo, text);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &icon) };
}

/// Shows the window, here or in the copy that runs as administrator while that one is open.
pub fn open(question: &str) {
    if MainWindow::current().is_none() && crate::send(main_window::CLASS, question) {
        return;
    }
    main_window::show(question);
}

/// Menus as dark or light as the rest of the app. Windows has no official way, so this is the one that Explorer and many
/// programs use; where it is missing, the menu stays as it was.
fn colour_menus() {
    unsafe {
        let themes = LoadLibraryExW(wide("uxtheme.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if let (Some(prefer), Some(flush)) = (GetProcAddress(themes, 135 as _), GetProcAddress(themes, 136 as _)) {
            let prefer: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(prefer);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            prefer(if theme().dark == 1 { 2 } else { 3 });
            flush();
        }
    }
}

pub fn menu() {
    let shown = widget::wanted() == widget::DESKTOP;
    unsafe {
        let menu = CreatePopupMenu();
        colour_menus();
        SetMenuInfo(menu, &MENUINFO { cbSize: size_of::<MENUINFO>() as u32, fMask: MIM_STYLE, dwStyle: MNS_CHECKORBMP, ..Default::default() });
        let mut icons = vec![];
        let mut add = |id: usize, icon: char, text: &str, on: bool| {
            AppendMenuW(menu, if on { MF_CHECKED } else { MF_STRING }, id, wide(text).as_ptr());
            let picture = menu_icon(icon, GetSystemMetrics(SM_CXSMICON));
            SetMenuItemInfoW(menu, id as u32, 0, &MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_BITMAP, hbmpItem: picture, ..Default::default() });
            icons.push(picture);
        };
        let line = || AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(1, '\u{E7C3}', &format!("{}\tWin + Alt + U", t("Open")), false);
        line();
        add(2, '\u{E890}', t("Widget on the desktop"), shown);
        add(3, '\u{E713}', t("Settings"), false);
        line();
        add(5, '\u{E7E8}', t("Quit"), false);
        let mut at = POINT::default();
        GetCursorPos(&mut at);
        SetForegroundWindow(hub()); // or the menu would stay open when clicking elsewhere
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_BOTTOMALIGN, at.x, at.y, 0, hub(), null());
        DestroyMenu(menu);
        icons.into_iter().for_each(|i| _ = DeleteObject(i));
        match chosen {
            1 => open(""),
            2 => show_widget(if shown { widget::OFF } else { widget::DESKTOP }),
            3 => {
                open("");
                if let Some(window) = MainWindow::current() {
                    window.open_settings();
                }
            }
            5 => match MainWindow::current().and_then(|w| w.waiting()) {
                None => PostQuitMessage(0),
                Some(name) => {
                    open("");
                    if let Some(window) = MainWindow::current() {
                        window.ask_to_quit(&name);
                    }
                }
            },
            _ => {}
        }
    }
}

pub fn show_widget(how: i32) {
    settings::remember("Widget", how);
    widget::show(how);
    if how == widget::TRAY {
        settings::bring_icon_in_sight(true);
    }
    if let Some(window) = MainWindow::current() {
        window.layout();
    }
}

/// Text sent by another copy of the app.
pub unsafe fn received(l: LPARAM) -> String {
    let data = &*(l as *const COPYDATASTRUCT);
    if data.lpData.is_null() {
        String::new()
    } else {
        narrow(std::slice::from_raw_parts(data.lpData as *const u16, data.cbData as usize / 2))
    }
}

pub unsafe extern "system" fn proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        crate::RUN => crate::run_later(l),
        WM_HOTKEY => open(""),
        WM_COPYDATA => {
            let question = received(l);
            crate::later(move || open(&question)); // the sender waits for our answer, so answer first
            return 1;
        }
        ICON => match l as u32 & 0xFFFF {
            WM_LBUTTONUP if widget::wanted() == widget::TRAY => widget::open_panel(),
            WM_LBUTTONUP | NIN_BALLOONUSERCLICK => open(""),
            WM_RBUTTONUP => menu(),
            _ => {}
        },
        // Windows sends this for many settings, light or dark among them.
        WM_SETTINGCHANGE if read_theme() => follow_theme(),
        _ if message == TASKBAR_CREATED.get() && message != 0 => show_icon(NIM_ADD),
        _ => {}
    }
    DefWindowProcW(window, message, w, l)
}
