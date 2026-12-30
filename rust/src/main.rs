//! PortHolder One small process: an icon in the tray, and a window that exists only while it is open.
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
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TRAY: &str = "PortHolder.Tray";
const HUB: &str = "PortHolder.Hub";

/// Arguments: --tray starts without a window, --admin is a window on its own next to the tray copy, anything else is a question.
fn main() {
    // Also for what Windows' own libraries load by name later, such as when it reads an icon. The linker's flag in build.rs only covers our own list.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    let arguments: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect(); // a file's name can hold anything
    let has = |flag: &str| arguments.iter().any(|a| a == flag);
    let question = arguments.iter().find(|a| !a.starts_with("--")).cloned().unwrap_or_default();
    let (alone, silent) = (has("--admin"), has("--tray"));

    unsafe {
        let _single = CreateMutexW(null(), 0, wide(if alone { "PortHolder.Admin" } else { TRAY }).as_ptr());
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
        if !alone && checks::is_admin() {
            // Started as administrator by hand, it still answers the right-click menu. Otherwise nobody with fewer rights has anything to say here.
            ChangeWindowMessageFilterEx(hub, WM_COPYDATA, MSGFLT_ALLOW, null_mut());
        }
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
        let mut answer = 0;
        // Never waits for a window that hangs, or for a stranger's with the same name.
        SendMessageTimeoutW(window, WM_COPYDATA, 0, &data as *const _ as LPARAM, SMTO_ABORTIFHUNG, 2000, &mut answer) != 0 && answer == 1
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
/// Not in the message itself: any program can send one, and then we would run whatever it points at.
static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());

/// Runs something on the thread that owns the windows.
fn later(job: impl FnOnce() + Send + 'static) {
    let mut jobs = JOBS.lock().unwrap();
    jobs.push_back(Box::new(job));
    if unsafe { PostMessageW(hub(), RUN, 0, 0) } == 0 {
        jobs.pop_back();
    }
}

fn run_later() {
    let job = JOBS.lock().unwrap().pop_front(); // let go of the list first, because a job can add another
    if let Some(job) = job {
        job();
    }
}

/// Runs something slow on its own thread, then hands the result to the windows' thread.
fn work<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + Send + 'static) {
    std::thread::spawn(move || {
        let result = job();
        later(move || done(result));
    });
}
