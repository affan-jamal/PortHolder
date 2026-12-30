//! When Windows refuses to eject a drive, it notes which program was in the way. This waits for that note and shows it.
use crate::lang::f;
use crate::main_window::MainWindow;
use crate::programs::{file_name, friendly_name, wide, Running};
use crate::{later, tray};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::EventLog::*;

/// Windows calls us when it happens, so waiting costs nothing. Returns whether Windows agreed.
pub fn watch() -> bool {
    let query = wide("*[System[Provider[@Name='Microsoft-Windows-Kernel-PnP'] and EventID=225]]");
    // Never closed: it lasts as long as the app.
    unsafe { EvtSubscribe(0, null_mut(), wide("System").as_ptr(), query.as_ptr(), 0, null(), Some(refused), EvtSubscribeToFutureEvents) != 0 }
}

unsafe extern "system" fn refused(action: i32, _: *const c_void, event: EVT_HANDLE) -> u32 {
    if action == EvtSubscribeActionDeliver {
        let mut text = vec![0u16; 32768];
        let (mut used, mut values) = (0, 0);
        if EvtRender(0, event, EvtRenderEventXml, 65536, text.as_mut_ptr().cast(), &mut used, &mut values) != 0 {
            if let Some((pid, path)) = read_event(&crate::programs::narrow(&text)) {
                tell(pid, &path);
            }
        }
    }
    0
}

fn tell(pid: u32, path: &str) {
    static LAST: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    let running = Running::now();
    let name = if running.all.contains_key(&pid) { friendly_name(running.owner(pid)) } else { file_name(path).to_string() };
    let mut last = LAST.lock().unwrap();
    // Windows notes the same refusal once for each part of the drive.
    if last.as_ref().is_some_and(|(who, when)| *who == name && when.elapsed() < Duration::from_secs(10)) {
        return;
    }
    let message = f("{0} is still using a drive, so Windows didn't eject it.", &[&name]);
    *last = Some((name, Instant::now()));
    later(move || match MainWindow::current().filter(|w| w.is_visible()) {
        Some(window) => window.tell(message),
        None => tray::notify(&message),
    });
}

/// The number and the path of the program in the way.
pub fn read_event(xml: &str) -> Option<(u32, String)> {
    let value = |name: &str| {
        let start = xml.find(&format!("<Data Name='{name}'>"))? + name.len() + 14;
        let text = &xml[start..];
        Some(text[..text.find("</Data>")?].replace("&apos;", "'").replace("&amp;", "&"))
    };
    Some((value("ProcessId")?.parse().ok()?, value("ProcessName")?))
}
