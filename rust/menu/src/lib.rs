//! The "What's using this?" entry in Windows 11's main right-click menu. Windows only accepts entries there from a
//! package, as a COM object that it loads into a helper process. This one only names itself and starts the app.
#![allow(non_snake_case, linker_messages)] // the names are Windows', and the linker remarks on exporting them
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use windows_sys::core::{w, GUID, HRESULT, PCWSTR, PWSTR};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Shell::{SHStrDupW, SIGDN_FILESYSPATH};

#[path = "../../src/lang.rs"]
#[allow(dead_code)]
mod lang;

/// Also written in store/AppxManifest.xml.
const CLASS: GUID = GUID::from_u128(0x7d0c6b1e_52a4_4f0b_9a3d_c1f2b7e84a65);
const UNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const FACTORY: GUID = GUID::from_u128(0x00000001_0000_0000_c000_000000000046);
const COMMAND: GUID = GUID::from_u128(0xa08ce4d0_fa25_44ab_b57c_c7b1c323e0b9);

type This = *mut c_void;
type Items = *mut c_void;

#[repr(C)]
struct FactoryTable {
    query: unsafe extern "system" fn(This, *const GUID, *mut This) -> HRESULT,
    add: unsafe extern "system" fn(This) -> u32,
    release: unsafe extern "system" fn(This) -> u32,
    create: unsafe extern "system" fn(This, This, *const GUID, *mut This) -> HRESULT,
    lock: unsafe extern "system" fn(This, i32) -> HRESULT,
}

/// IExplorerCommand. The order is Windows'.
#[repr(C)]
struct CommandTable {
    query: unsafe extern "system" fn(This, *const GUID, *mut This) -> HRESULT,
    add: unsafe extern "system" fn(This) -> u32,
    release: unsafe extern "system" fn(This) -> u32,
    title: unsafe extern "system" fn(This, Items, *mut PWSTR) -> HRESULT,
    icon: unsafe extern "system" fn(This, Items, *mut PWSTR) -> HRESULT,
    tip: unsafe extern "system" fn(This, Items, *mut PWSTR) -> HRESULT,
    name: unsafe extern "system" fn(This, *mut GUID) -> HRESULT,
    state: unsafe extern "system" fn(This, Items, i32, *mut u32) -> HRESULT,
    invoke: unsafe extern "system" fn(This, Items, This) -> HRESULT,
    flags: unsafe extern "system" fn(This, *mut u32) -> HRESULT,
    children: unsafe extern "system" fn(This, *mut This) -> HRESULT,
}

/// An object is a pointer to its table. Neither has anything to remember, so one of each is enough.
#[repr(transparent)]
struct Object<T: 'static>(&'static T);
static MAKER: Object<FactoryTable> = Object(&FactoryTable { query: query_factory, add, release, create, lock });
static ENTRY: Object<CommandTable> = Object(&CommandTable { query: query_command, add, release, title, icon, tip, name, state, invoke, flags, children });
/// How often Windows holds one of them. At zero the library may be unloaded.
static HELD: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn add(_: This) -> u32 {
    HELD.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn release(_: This) -> u32 {
    HELD.fetch_sub(1, SeqCst) - 1
}
unsafe fn query(this: This, own: GUID, wanted: *const GUID, out: *mut This) -> HRESULT {
    let same = |a: &GUID, b: &GUID| (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4);
    let known = same(&*wanted, &own) || same(&*wanted, &UNKNOWN);
    *out = if known { this } else { null_mut() };
    if !known {
        return E_NOINTERFACE;
    }
    add(this);
    S_OK
}
unsafe extern "system" fn query_factory(this: This, wanted: *const GUID, out: *mut This) -> HRESULT {
    query(this, FACTORY, wanted, out)
}
unsafe extern "system" fn query_command(this: This, wanted: *const GUID, out: *mut This) -> HRESULT {
    query(this, COMMAND, wanted, out)
}
unsafe extern "system" fn create(_: This, outer: This, wanted: *const GUID, out: *mut This) -> HRESULT {
    if !outer.is_null() {
        *out = null_mut();
        return CLASS_E_NOAGGREGATION;
    }
    query_command(&ENTRY as *const _ as This, wanted, out)
}
unsafe extern "system" fn lock(this: This, on: i32) -> HRESULT {
    if on != 0 {
        add(this);
    } else {
        release(this);
    }
    S_OK
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The app sits next to this library.
fn app() -> PathBuf {
    let mut path = vec![0u16; 32768];
    let length = unsafe {
        let mut library = null_mut();
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, &HELD as *const _ as PCWSTR, &mut library);
        GetModuleFileNameW(library, path.as_mut_ptr(), path.len() as u32)
    };
    PathBuf::from(String::from_utf16_lossy(&path[..length as usize])).with_file_name("WhatsUsingIt-rust.exe")
}

unsafe extern "system" fn title(_: This, _: Items, out: *mut PWSTR) -> HRESULT {
    SHStrDupW(wide(lang::t("What's using this?")).as_ptr(), out)
}
unsafe extern "system" fn icon(_: This, _: Items, out: *mut PWSTR) -> HRESULT {
    SHStrDupW(wide(&format!("{},-1", app().display())).as_ptr(), out)
}
unsafe extern "system" fn tip(_: This, _: Items, out: *mut PWSTR) -> HRESULT {
    *out = null_mut();
    E_NOTIMPL
}
unsafe extern "system" fn name(_: This, out: *mut GUID) -> HRESULT {
    *out = CLASS;
    S_OK
}
/// Hidden until it is switched on in the app.
unsafe extern "system" fn state(_: This, _: Items, _: i32, out: *mut u32) -> HRESULT {
    let (mut on, mut size) = (0u32, 4);
    RegGetValueW(HKEY_CURRENT_USER, w!("Software\\WhatsUsingIt"), w!("InMenu"), RRF_RT_DWORD, null_mut(), &mut on as *mut _ as _, &mut size);
    *out = if on == 1 { 0 } else { 2 };
    S_OK
}
unsafe extern "system" fn invoke(_: This, items: Items, _: This) -> HRESULT {
    let Some(path) = first(items) else { return E_FAIL };
    const NO_CONSOLE: u32 = 0x0800_0000;
    std::process::Command::new(app()).arg(path).creation_flags(NO_CONSOLE).spawn().map_or(E_FAIL, |_| S_OK)
}
unsafe extern "system" fn flags(_: This, out: *mut u32) -> HRESULT {
    *out = 0;
    S_OK
}
unsafe extern "system" fn children(_: This, out: *mut This) -> HRESULT {
    *out = null_mut();
    E_NOTIMPL
}

/// The path of the first thing that was right-clicked.
unsafe fn first(items: Items) -> Option<String> {
    if items.is_null() {
        return None;
    }
    let method = |object: This, index: usize| *(*(object as *const *const *const c_void)).add(index);
    let mut item = null_mut();
    let get: unsafe extern "system" fn(This, u32, *mut This) -> HRESULT = std::mem::transmute(method(items, 8)); // GetItemAt
    if get(items, 0, &mut item) < 0 || item.is_null() {
        return None;
    }
    let mut text: PWSTR = null_mut();
    let display_name: unsafe extern "system" fn(This, i32, *mut PWSTR) -> HRESULT = std::mem::transmute(method(item, 5));
    let ok = display_name(item, SIGDN_FILESYSPATH, &mut text) >= 0 && !text.is_null();
    let path = ok.then(|| {
        let length = (0..).take_while(|&i| *text.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
    });
    CoTaskMemFree(text.cast());
    let release: unsafe extern "system" fn(This) -> u32 = std::mem::transmute(method(item, 2));
    release(item);
    path
}

/// # Safety
/// Only Windows calls this, with valid pointers.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(class: *const GUID, wanted: *const GUID, out: *mut This) -> HRESULT {
    *out = null_mut();
    let (class, own) = (&*class, &CLASS);
    if (class.data1, class.data2, class.data3, class.data4) != (own.data1, own.data2, own.data3, own.data4) {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    query_factory(&MAKER as *const _ as This, wanted, out)
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if HELD.load(SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Com::CoInitializeEx;
    use windows_sys::Win32::UI::Shell::{SHCreateItemFromParsingName, SHCreateShellItemArrayFromShellItem};

    const ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
    const ARRAY: GUID = GUID::from_u128(0xb63ea76d_1f85_456f_a19c_48159efa858b);

    /// Goes the way Windows goes: library, factory, command, title, path of a real item.
    #[test]
    fn works_as_a_menu_entry() {
        unsafe {
            CoInitializeEx(null_mut(), 2);
            let mut factory = null_mut();
            assert_eq!(DllGetClassObject(&UNKNOWN, &FACTORY, &mut factory), CLASS_E_CLASSNOTAVAILABLE);
            assert_eq!(DllGetClassObject(&CLASS, &FACTORY, &mut factory), S_OK);
            let mut entry = null_mut();
            let table = &**(factory as *const *const FactoryTable);
            assert_eq!((table.create)(factory, null_mut(), &ITEM, &mut entry), E_NOINTERFACE);
            assert_eq!((table.create)(factory, null_mut(), &COMMAND, &mut entry), S_OK);
            assert_eq!(DllCanUnloadNow(), S_FALSE);
            let command = &**(entry as *const *const CommandTable);
            let mut text = null_mut();
            assert_eq!((command.title)(entry, null_mut(), &mut text), S_OK);
            assert_eq!(std::slice::from_raw_parts(text, 19), wide("What's using this?"));
            CoTaskMemFree(text.cast());

            let folder = std::env::temp_dir().canonicalize().unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_string();
            let (mut item, mut items) = (null_mut(), null_mut());
            assert_eq!(SHCreateItemFromParsingName(wide(&folder).as_ptr(), null_mut(), &ITEM, &mut item), S_OK);
            assert_eq!(SHCreateShellItemArrayFromShellItem(item, &ARRAY, &mut items), S_OK);
            assert_eq!(first(items), Some(folder));
            assert_eq!(first(null_mut()), None);

            (command.release)(entry);
            (table.release)(factory);
            assert_eq!(DllCanUnloadNow(), S_OK);
        }
    }
}
