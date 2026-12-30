//! USB drives and memory cards, and ejecting them.
use crate::lang::t;
use crate::programs::{narrow, wide, Handle};
use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::DeviceIoControl;

const USB: u32 = 7;

pub fn letters() -> Vec<char> {
    let present = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| present >> i & 1 == 1).map(|i| (b'A' + i) as char).collect()
}

pub fn external() -> Vec<char> {
    letters().into_iter().filter(|&l| matches!(unsafe { GetDriveTypeW(wide(&format!("{l}:\\")).as_ptr()) }, 2 | 3) && is_external(bus(l)) && volume_name(l).is_some()).collect()
}

/// None when no card is in the reader.
fn volume_name(letter: char) -> Option<String> {
    let mut name = [0u16; 261];
    let ok = unsafe { GetVolumeInformationW(wide(&format!("{letter}:\\")).as_ptr(), name.as_mut_ptr(), 261, null_mut(), null_mut(), null_mut(), null_mut(), 0) };
    (ok != 0).then(|| narrow(&name))
}

pub fn label(letter: char) -> String {
    volume_name(letter).filter(|n| !n.is_empty()).unwrap_or(t("USB drive").into())
}

/// USB, SD card or MMC.
fn is_external(bus: u32) -> bool {
    matches!(bus, USB | 12 | 13)
}

fn open(device: &[u16], access: u32) -> Handle {
    Handle(unsafe { CreateFileW(device.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) })
}

fn volume(letter: char) -> Vec<u16> {
    wide(&format!("\\\\.\\{letter}:"))
}

fn control(device: &Handle, code: u32, input: &[u32], output: &mut [u32]) -> bool {
    let mut size = 0;
    let (sent, room) = (size_of_val(input) as u32, size_of_val(output) as u32);
    device.ok() && unsafe { DeviceIoControl(device.0, code, input.as_ptr().cast(), sent, output.as_mut_ptr().cast(), room, &mut size, null_mut()) != 0 }
}

fn bus(letter: char) -> u32 {
    let mut answer = [0u32; 256];
    if control(&open(&volume(letter), 0), 0x2D1400, &[0; 3], &mut answer) {
        answer[7]
    } else {
        0
    }
}

/// The kind and number of the disk behind a device.
fn disk(device: &[u16]) -> Option<[u32; 2]> {
    let mut answer = [0u32; 3];
    control(&open(device, 0), 0x2D1080, &[], &mut answer).then_some([answer[0], answer[1]])
}

/// When this succeeds, the drive is safe to unplug.
pub fn eject(letter: char) -> Result<(), &'static str> {
    let bus = bus(letter);
    if !is_external(bus) {
        return Err(t("That drive is no longer connected."));
    }
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(400)); // Windows often needs a moment after a file closes
        }
        if if bus == USB { eject_device(letter) } else { eject_card(letter) } {
            return Ok(());
        }
    }
    Err(t("Windows says something is still using it."))
}

/// Unplugs the whole USB device, as the tray's "Safely remove hardware" does.
fn eject_device(letter: char) -> bool {
    let Some(disk) = device_of(letter) else { return false };
    let (mut parent, mut veto, mut name) = (0, 0, [0u16; 260]);
    unsafe { CM_Get_Parent(&mut parent, disk, 0) == CR_SUCCESS && CM_Request_Device_EjectW(parent, &mut veto, name.as_mut_ptr(), 260, 0) == CR_SUCCESS && veto == 0 }
}

/// A memory card leaves its built-in reader behind, so only the card is ejected.
fn eject_card(letter: char) -> bool {
    let card = open(&volume(letter), GENERIC_READ | GENERIC_WRITE);
    // Lock, dismount, eject. A failed lock means a file is still open, and then nothing is forced.
    [0x90018, 0x90020, 0x2D4808].into_iter().all(|code| control(&card, code, &[], &mut []))
}

/// The device that holds a drive letter, found by matching disk numbers.
pub fn device_of(letter: char) -> Option<u32> {
    const DISKS: GUID = GUID::from_u128(0x53f56307_b6bf_11d0_94f2_00a0c91efb8b);
    let wanted = disk(&volume(letter))?;
    unsafe {
        let list = SetupDiGetClassDevsW(&DISKS, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        let mut found = None;
        let mut interface: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
        interface.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        let mut index = 0;
        while found.is_none() && SetupDiEnumDeviceInterfaces(list, null(), &DISKS, index, &mut interface) != 0 {
            index += 1;
            let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
            info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
            let mut detail = [0u32; 512]; // a size, then the path as text
            detail[0] = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(list, &interface, detail.as_mut_ptr().cast(), 2048, null_mut(), &mut info) != 0 {
                let path = std::slice::from_raw_parts(detail.as_ptr().add(1).cast::<u16>(), 1022);
                if disk(path) == Some(wanted) {
                    found = Some(info.DevInst);
                }
            }
        }
        SetupDiDestroyDeviceInfoList(list);
        found
    }
}

/// Memory sticks, cards and network folders have none.
pub fn has_recycle_bin(path: &str) -> bool {
    const FIXED: u32 = 3;
    path.get(1..2) == Some(":") && unsafe { GetDriveTypeW(wide(&format!("{}\\", &path[..2])).as_ptr()) } == FIXED
}
