//! What's using it? One small process: an icon in the tray, and a window that exists only while it is open.
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn, clippy::missing_safety_doc, clippy::upper_case_acronyms)]
mod checks;
mod drives;
mod ejects;
mod finish;
mod lang;
mod main_window;
mod overlay;
mod paint;
mod programs;
mod settings;
mod sound;
mod store;
#[cfg(test)]
mod tests;
mod tray;
mod widget;

use programs::wide;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TRAY: &str = "WhatsUsingIt-rust.Tray";
const HUB: &str = "WhatsUsingIt-rust.Hub";

/// Arguments: --tray starts without a window, --admin is a window on its own next to the tray copy, anything else is a question.
fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| arguments.iter().any(|a| a == flag);
    let question = arguments.iter().find(|a| !a.starts_with("--")).cloned().unwrap_or_default();
    let (alone, silent) = (has("--admin"), has("--tray"));

    unsafe {
        let _single = CreateMutexW(null(), 0, wide(if alone { "WhatsUsingIt-rust.Admin" } else { TRAY }).as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // It may still be starting, so try for two seconds.
            for _ in 0..if silent { 0 } else { 40 } {
                if send(if alone { main_window::CLASS } else { TRAY }, &question) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            return;
        }
        paint::read_theme();
        paint::load_icons();
        main_window::register(HUB, tray::proc);
        main_window::register(TRAY, tray::proc);
        let hub = main_window::create(if alone { HUB } else { TRAY }, TRAY, 0, 0, null_mut());
        HUB_WINDOW.store(hub as isize, SeqCst);
        ChangeWindowMessageFilterEx(hub, WM_COPYDATA, MSGFLT_ALLOW, null_mut());
        if !alone {
            tray::start();
        }
        if !silent {
            main_window::show(&question);
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            if !main_window::takes_key(&message) {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if !alone {
            tray::stop();
        }
    }
}

/// Sends a question to the copy of the app that owns a kind of window.
fn send(class: &str, question: &str) -> bool {
    unsafe {
        let window = FindWindowW(wide(class).as_ptr(), null());
        if window.is_null() {
            return false;
        }
        AllowSetForegroundWindow(ASFW_ANY);
        let text = wide(question);
        let data = COPYDATASTRUCT { dwData: 0, cbData: text.len() as u32 * 2, lpData: text.as_ptr() as _ };
        SendMessageW(window, WM_COPYDATA, 0, &data as *const _ as LPARAM) == 1
    }
}

// ---- Work in the background ----

const RUN: u32 = WM_APP;
static HUB_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// The hidden window that lives as long as the app does.
fn hub() -> HWND {
    HUB_WINDOW.load(SeqCst) as HWND
}

type Job = Box<dyn FnOnce() + Send>;

/// Runs something on the thread that owns the windows.
fn later(job: impl FnOnce() + Send + 'static) {
    let job: *mut Job = Box::into_raw(Box::new(Box::new(job)));
    unsafe {
        if PostMessageW(hub(), RUN, 0, job as LPARAM) == 0 {
            drop(Box::from_raw(job));
        }
    }
}

unsafe fn run_later(job: LPARAM) {
    Box::from_raw(job as *mut Job)()
}

/// Runs something slow on its own thread, then hands the result to the windows' thread.
fn work<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + Send + 'static) {
    std::thread::spawn(move || {
        let result = job();
        later(move || done(result));
    });
}
