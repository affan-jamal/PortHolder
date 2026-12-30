//! What differs when the app comes from the Microsoft Store. Windows then keeps its registry entries private,
//! so starting with Windows and the right-click menu are declared in the package, and only switched on and off here.
use crate::programs::wide;
use crate::sound::{com, keep_com, Com};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::time::Duration;
use windows_sys::core::{GUID, HRESULT, HSTRING};
use windows_sys::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE;
use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

// windows-sys leaves these out.
#[link(name = "runtimeobject")]
extern "system" {
    fn RoGetActivationFactory(class: HSTRING, interface: *const GUID, factory: *mut *mut c_void) -> HRESULT;
    fn WindowsCreateString(text: *const u16, length: u32, made: *mut HSTRING) -> HRESULT;
    fn WindowsDeleteString(text: HSTRING) -> HRESULT;
}

/// Whether this copy was installed as a package.
pub fn packaged() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| unsafe { GetCurrentPackageFullName(&mut 0, null_mut()) } != APPMODEL_ERROR_NO_PACKAGE)
}

struct Text(HSTRING);
impl Text {
    fn new(text: &str) -> Text {
        let (letters, mut made) = (wide(text), null_mut());
        unsafe { WindowsCreateString(letters.as_ptr(), letters.len() as u32 - 1, &mut made) };
        Text(made)
    }
}
impl Drop for Text {
    fn drop(&mut self) {
        unsafe { WindowsDeleteString(self.0) };
    }
}

/// Waits for one of Windows' background answers, at most two seconds.
unsafe fn finished(answer: &Com) -> bool {
    const INFO: GUID = GUID::from_u128(0x00000036_0000_0000_C000_000000000046);
    let Some(info) = answer.cast(&INFO) else { return false };
    for _ in 0..200 {
        let mut status = 0;
        com!(info, 7, *mut i32)(info.0, &mut status);
        if status != 0 {
            return status == 1;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// The start-up entry declared in the package.
fn startup_task() -> Option<Com> {
    const STATICS: GUID = GUID::from_u128(0xee5b60bd_a148_41a7_b26e_e8b88a1e62f8);
    keep_com();
    unsafe {
        let class = Text::new("Windows.ApplicationModel.StartupTask");
        let tasks = Com::from(|out| RoGetActivationFactory(class.0, &STATICS, out))?;
        let id = Text::new("WhatsUsingIt");
        let answer = Com::from(|out| com!(tasks, 7, HSTRING, *mut *mut c_void)(tasks.0, id.0, out))?;
        finished(&answer).then(|| Com::from(|out| com!(answer, 8, *mut *mut c_void)(answer.0, out)))?
    }
}

pub fn starts_with_windows() -> bool {
    let Some(task) = startup_task() else { return false };
    let mut state = 0;
    unsafe { com!(task, 8, *mut i32)(task.0, &mut state) };
    matches!(state, 2 | 4) // on, or on by the company's rules
}

/// False when the user switched it off in Windows' settings: then only they can switch it on again, there.
pub fn start_with_windows(on: bool) -> bool {
    let Some(task) = startup_task() else { return false };
    unsafe {
        if on {
            if let Some(answer) = Com::from(|out| com!(task, 6, *mut *mut c_void)(task.0, out)) {
                finished(&answer);
            }
        } else {
            com!(task, 7,)(task.0);
        }
    }
    starts_with_windows() == on
}
