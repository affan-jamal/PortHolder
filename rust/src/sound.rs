//! Which programs are making sound, through Windows' own volume mixer.
use std::collections::HashSet;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Once;
use windows_sys::core::{BOOL, GUID, HRESULT};
use windows_sys::Win32::System::Com::*;

pub struct Player {
    pub pid: u32,
    pub playing: bool,
    pub muted: bool,
}

/// The method at a place in an object's table, with the types of its arguments.
macro_rules! com {
    ($object:expr, $index:expr, $($kind:ty),*) => {
        std::mem::transmute::<*const c_void, unsafe extern "system" fn(*mut c_void, $($kind),*) -> windows_sys::core::HRESULT>(*(*($object.0 as *const *const *const c_void)).add($index))
    };
}
pub(crate) use com;

/// A COM object that lets go of itself.
pub struct Com(pub *mut c_void);
impl Com {
    /// Asks a function that returns an object through its last argument.
    pub fn from(ask: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Option<Com> {
        let mut object = null_mut();
        (ask(&mut object) >= 0 && !object.is_null()).then_some(Com(object))
    }
    pub fn create(class: &GUID, kind: &GUID) -> Option<Com> {
        Com::from(|out| unsafe { CoCreateInstance(class, null_mut(), CLSCTX_ALL, kind, out) })
    }
    pub fn cast(&self, kind: &GUID) -> Option<Com> {
        Com::from(|out| unsafe { com!(self, 0, *const GUID, *mut *mut c_void)(self.0, kind, out) })
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { com!(self, 2,)(self.0) };
    }
}

/// COM on the window's thread, for as long as this lives.
pub struct ComThread(bool);
impl ComThread {
    pub fn start() -> ComThread {
        ComThread(unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) } >= 0)
    }
}
impl Drop for ComThread {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Loaded once and kept: Windows loses a little memory each time it loads its sound parts.
pub fn keep_com() {
    static COM: Once = Once::new();
    COM.call_once(|| _ = unsafe { CoIncrementMTAUsage(&mut null_mut()) });
}

const ENUMERATOR: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
const DEVICES: GUID = GUID::from_u128(0xA95664D2_9614_4F35_A746_DE8DB63617E6);
const SESSIONS: GUID = GUID::from_u128(0x77AA99A0_1BD6_484F_8BC7_2C654C9A9B6F);
const SESSION: GUID = GUID::from_u128(0xBFB7FF88_7239_4FC9_8FA2_07C950BE9C6D);
const VOLUME: GUID = GUID::from_u128(0x87CE5498_68D6_44E5_9215_6DA47EF883D8);
const METER: GUID = GUID::from_u128(0xC02216F6_8C67_4B5B_9D00_D008E73E0064);

pub fn players() -> Vec<Player> {
    let mut found = vec![];
    each(|pid, volume, meter| unsafe {
        let (mut peak, mut muted) = (0f32, 0);
        com!(meter, 3, *mut f32)(meter.0, &mut peak);
        com!(volume, 6, *mut BOOL)(volume.0, &mut muted);
        found.push(Player { pid, playing: peak > 0.0001, muted: muted != 0 });
    });
    found
}

pub fn mute(pids: &HashSet<u32>, mute: bool) {
    each(|pid, volume, _| {
        if pids.contains(&pid) {
            unsafe { com!(volume, 5, BOOL, *const GUID)(volume.0, mute as BOOL, null()) };
        }
    });
}

/// Visits every program that has sound open: its volume, and its level meter.
fn each(mut visit: impl FnMut(u32, &Com, &Com)) {
    keep_com();
    unsafe {
        let Some(devices) = Com::create(&ENUMERATOR, &DEVICES) else { return };
        let Some(speakers) = Com::from(|out| com!(devices, 3, i32, u32, *mut *mut c_void)(devices.0, 0, 1, out)) else { return };
        let mut count = 0;
        com!(speakers, 3, *mut u32)(speakers.0, &mut count);
        for i in 0..count {
            let Some(speaker) = Com::from(|out| com!(speakers, 4, u32, *mut *mut c_void)(speakers.0, i, out)) else { continue };
            let Some(manager) = Com::from(|out| com!(speaker, 3, *const GUID, u32, *const c_void, *mut *mut c_void)(speaker.0, &SESSIONS, CLSCTX_ALL, null(), out)) else { continue };
            let Some(sessions) = Com::from(|out| com!(manager, 5, *mut *mut c_void)(manager.0, out)) else { continue };
            let mut total = 0;
            com!(sessions, 3, *mut i32)(sessions.0, &mut total);
            for j in 0..total {
                let Some(session) = Com::from(|out| com!(sessions, 4, i32, *mut *mut c_void)(sessions.0, j, out)).and_then(|s| s.cast(&SESSION)) else { continue };
                let (mut state, mut pid) = (0, 0);
                let active = com!(session, 3, *mut i32)(session.0, &mut state) == 0 && state == 1;
                if active && com!(session, 14, *mut u32)(session.0, &mut pid) >= 0 && pid != 0 {
                    if let (Some(volume), Some(meter)) = (session.cast(&VOLUME), session.cast(&METER)) {
                        visit(pid, &volume, &meter);
                    }
                }
            }
        }
    }
}
