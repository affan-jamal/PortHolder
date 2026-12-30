//! The few things we remember, all for the current user only.
use crate::lang::t;
use crate::programs::{narrow, wide};
use crate::store;
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Registry::*;

pub const USER: HKEY = HKEY_CURRENT_USER;
pub const MACHINE: HKEY = HKEY_LOCAL_MACHINE;
const OWN: &str = "Software\\WhatsUsingIt";
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const NAME: &str = "WhatsUsingIt";
/// Only for the package. The other copies look at the menu entry itself.
const IN_MENU: &str = "InMenu";
const MENU_PLACES: [&str; 4] = ["*\\shell", "Directory\\shell", "Directory\\Background\\shell", "Drive\\shell"];

/// The names of the keys inside a key.
pub fn children(hive: HKEY, path: &str) -> Vec<String> {
    let mut found = vec![];
    unsafe {
        let mut key = null_mut();
        if RegOpenKeyExW(hive, wide(path).as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return found;
        }
        loop {
            let mut name = [0u16; 256];
            let mut size = 256;
            if RegEnumKeyExW(key, found.len() as u32, name.as_mut_ptr(), &mut size, null(), null_mut(), null_mut(), null_mut()) != 0 {
                break;
            }
            found.push(narrow(&name));
        }
        RegCloseKey(key);
    }
    found
}

pub fn number(hive: HKEY, path: &str, name: &str) -> Option<i64> {
    let (mut value, mut size) = (0i64, 8);
    let result = unsafe { RegGetValueW(hive, wide(path).as_ptr(), wide(name).as_ptr(), RRF_RT_DWORD | RRF_RT_QWORD, null_mut(), &mut value as *mut _ as _, &mut size) };
    (result == 0).then_some(if size == 4 { value as i32 as i64 } else { value })
}

fn text(path: &str, name: &str) -> Option<String> {
    let mut value = vec![0u16; 2048];
    let mut size = 4096;
    let result = unsafe { RegGetValueW(USER, wide(path).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), value.as_mut_ptr().cast(), &mut size) };
    (result == 0).then(|| narrow(&value))
}

fn set_text(path: &str, name: &str, value: &str) {
    let value = wide(value);
    unsafe { RegSetKeyValueW(USER, wide(path).as_ptr(), wide(name).as_ptr(), REG_SZ, value.as_ptr().cast(), value.len() as u32 * 2) };
}

pub fn get(name: &str) -> Option<i32> {
    number(USER, OWN, name).map(|n| n as i32)
}

pub fn remember(name: &str, value: i32) {
    unsafe { RegSetKeyValueW(USER, wide(OWN).as_ptr(), wide(name).as_ptr(), REG_DWORD, &value as *const _ as _, 4) };
}

pub fn exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn run_command() -> String {
    format!("\"{}\" --tray", exe())
}

/// Reads as off when another copy or edition is the one that starts.
pub fn starts_with_windows() -> bool {
    if store::packaged() {
        return store::starts_with_windows();
    }
    text(RUN, NAME) == Some(run_command())
}

/// Returns whether it worked.
pub fn start_with_windows(on: bool) -> bool {
    if store::packaged() {
        return store::start_with_windows(on);
    }
    if on {
        set_text(RUN, NAME, &run_command());
    } else {
        unsafe { RegDeleteKeyValueW(USER, wide(RUN).as_ptr(), wide(NAME).as_ptr()) };
    }
    true
}

fn menu_key(place: &str) -> String {
    format!("Software\\Classes\\{place}\\{NAME}")
}

fn menu_command(place: &str) -> String {
    format!("\"{}\" \"{}\"", exe(), if place.contains("Background") { "%V" } else { "%1" })
}

/// "What's using this?" when right-clicking a file, folder or drive. Reads as off once the program is moved.
pub fn in_right_click_menu() -> bool {
    if store::packaged() {
        return get(IN_MENU) == Some(1);
    }
    text(&format!("{}\\command", menu_key(MENU_PLACES[0])), "") == Some(menu_command(MENU_PLACES[0]))
}

pub fn put_in_right_click_menu(on: bool) {
    if store::packaged() {
        return remember(IN_MENU, on as i32); // the package's own menu entry reads this
    }
    for place in MENU_PLACES {
        let key = menu_key(place);
        if on {
            set_text(&key, "", t("What's using this?"));
            set_text(&key, "Icon", &format!("\"{}\"", exe()));
            set_text(&format!("{key}\\command"), "", &menu_command(place));
        } else {
            unsafe { RegDeleteTreeW(USER, wide(&key).as_ptr()) };
        }
    }
}

/// Where Windows 11 keeps, for each program, whether its icon is next to the clock or behind the arrow.
const ICONS: &str = "Control Panel\\NotifyIconSettings";
const IN_SIGHT: &str = "IsPromoted";

fn icon_key() -> Option<String> {
    let me = exe();
    children(USER, ICONS).into_iter().map(|key| format!("{ICONS}\\{key}")).find(|key| text(key, "ExecutablePath").is_some_and(|path| path.eq_ignore_ascii_case(&me)))
}

/// None when Windows doesn't say, as in Windows 10.
pub fn icon_in_sight() -> Option<bool> {
    Some(number(USER, &icon_key()?, IN_SIGHT) == Some(1))
}

/// New icons start behind the arrow. `anyway` also brings back one that the user put there.
/// The package can't do this: what it writes here stays its own.
pub fn bring_icon_in_sight(anyway: bool) {
    if let Some(key) = icon_key().filter(|key| anyway || number(USER, key, IN_SIGHT).is_none()) {
        unsafe { RegSetKeyValueW(USER, wide(&key).as_ptr(), wide(IN_SIGHT).as_ptr(), REG_DWORD, &1i32 as *const _ as _, 4) };
    }
}
