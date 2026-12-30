//! Asking macOS what is in use.
use crate::reports::*;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::path::Path;
use std::process::Command;
use std::ptr::null;

extern "C" {
    fn proc_pidpath(pid: i32, buffer: *mut c_void, size: u32) -> i32;
}

/// The program's own file. None when it has ended, or belongs to another user and macOS won't say.
pub fn file_of(pid: i32) -> Option<String> {
    let mut buffer = vec![0u8; 4096];
    let length = unsafe { proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    buffer.truncate(usize::try_from(length).ok().filter(|&l| l > 0)?);
    String::from_utf8(buffer).ok()
}

fn with_files(pids: impl IntoIterator<Item = i32>) -> Vec<(i32, String)> {
    let me = std::process::id() as i32;
    pids.into_iter().filter(|&pid| pid != me).filter_map(|pid| Some((pid, file_of(pid)?))).collect()
}

fn run(program: &str, args: &[&str]) -> String {
    // A stop code of 1 only means that something wasn't found, so what it did find still counts.
    let out = Command::new(program).args(args).env("LC_ALL", "en_US.UTF-8").output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

fn lsof(args: &[&str]) -> BTreeMap<i32, Vec<String>> {
    open_by_process(&run("/usr/sbin/lsof", &[&["-w", "-n", "-P", "-F", "pn"], args].concat()))
}

// ---- Camera, microphone and sound ----

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}
impl Address {
    fn new(selector: &[u8; 4]) -> Address {
        Address { selector: u32::from_be_bytes(*selector), scope: u32::from_be_bytes(*b"glob"), element: 0 }
    }
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyDataSize(object: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32) -> i32;
    fn AudioObjectGetPropertyData(object: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
}
#[link(name = "CoreMediaIO", kind = "framework")]
extern "C" {
    fn CMIOObjectGetPropertyDataSize(object: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32) -> i32;
    fn CMIOObjectGetPropertyData(object: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: u32, used: *mut u32, data: *mut c_void) -> i32;
}

/// The object that stands for all of the sound, or all of the cameras.
const SYSTEM: u32 = 1;

/// Asks for a list of numbers. A single number is a list of one.
fn sound(object: u32, what: &[u8; 4]) -> Vec<u32> {
    let (address, mut size) = (Address::new(what), 0);
    unsafe {
        if AudioObjectGetPropertyDataSize(object, &address, 0, null(), &mut size) != 0 {
            return vec![];
        }
        let mut numbers = vec![0u32; size as usize / 4];
        size = numbers.len() as u32 * 4;
        let failed = AudioObjectGetPropertyData(object, &address, 0, null(), &mut size, numbers.as_mut_ptr().cast()) != 0;
        numbers.truncate(if failed { 0 } else { size as usize / 4 });
        numbers
    }
}

fn camera(object: u32, what: &[u8; 4]) -> Vec<u32> {
    let (address, mut size) = (Address::new(what), 0);
    unsafe {
        if CMIOObjectGetPropertyDataSize(object, &address, 0, null(), &mut size) != 0 {
            return vec![];
        }
        let mut numbers = vec![0u32; size as usize / 4];
        let mut used = 0;
        let failed = CMIOObjectGetPropertyData(object, &address, 0, null(), numbers.len() as u32 * 4, &mut used, numbers.as_mut_ptr().cast()) != 0;
        numbers.truncate(if failed { 0 } else { used as usize / 4 });
        numbers
    }
}

fn is_on(answer: Vec<u32>) -> bool {
    answer.first().is_some_and(|&n| n != 0)
}

/// Camera and microphone, then sound. Quick enough to ask every few seconds.
pub fn private() -> [Section; 2] {
    let camera_on = camera(SYSTEM, b"dev#").into_iter().any(|device| is_on(camera(device, b"gone")));
    let programs = sound(SYSTEM, b"prs#");
    let which = |what| rows(with_files(programs.iter().filter(|&&p| is_on(sound(p, what))).filter_map(|&p| sound(p, b"ppid").first().map(|&pid| pid as i32))));
    let mut listening = which(b"piri");
    for row in &mut listening {
        row.badge = "Microphone".into();
    }
    if camera_on {
        listening.insert(0, Row { name: "Camera".into(), badge: "On".into(), facts: vec!["macOS doesn't tell apps which program is using the camera.".into()], ..Default::default() });
    }
    [Section { title: "Camera and microphone".into(), rows: listening, empty: "Not in use", private: true }, Section { title: "Playing sound".into(), rows: which(b"piro"), empty: "", private: false }]
}

// ---- The rest ----

fn ports_section() -> Section {
    let open = lsof(&["-iTCP", "-sTCP:LISTEN"]);
    let mut all = rows(with_files(open.keys().copied()));
    // For tools such as node, the folder tells which project it is.
    let tools: Vec<String> = all.iter().filter(|r| app_of(&r.processes[0].1).is_none()).map(|r| r.processes[0].0.to_string()).collect();
    let folders = if tools.is_empty() { BTreeMap::new() } else { lsof(&["-a", "-d", "cwd", "-p", &tools.join(",")]) };
    for row in &mut all {
        let names: Vec<String> = row.processes.iter().filter_map(|(pid, _)| open.get(pid)).flatten().cloned().collect();
        let ports = ports(&names);
        row.badge = short_ports(&ports);
        row.facts = ports.iter().map(|(port, open)| format!("Port {port}: {}", if *open { "other devices on your network may connect" } else { "only this Mac can connect" })).collect();
        if let Some(folder) = folders.get(&row.processes[0].0).and_then(|f| f.first()).filter(|f| *f != "/") {
            row.facts.push(format!("Runs in {folder}"));
        }
        if row.name == "ControlCenter" && (ports.contains_key(&5000) || ports.contains_key(&7000)) {
            row.facts.push("This is AirPlay Receiver. Turn it off in System Settings, under AirDrop & Handoff.".into());
        }
    }
    Section { title: "Ports".into(), rows: all, empty: "No program is listening", private: false }
}

fn awake_section() -> Section {
    let awake = keeping_awake(&run("/usr/bin/pmset", &["-g", "assertions"]));
    let mut all = rows(with_files(awake.keys().copied()));
    for row in &mut all {
        row.badge = if row.processes.iter().any(|(pid, _)| awake[pid]) { "Screen" } else { "" }.into();
    }
    Section { title: "Keeping your Mac awake".into(), rows: all, empty: "", private: false }
}

fn users(path: &str) -> Vec<Row> {
    let whole_drive = Path::new(path).parent() == Some(Path::new("/Volumes"));
    // shortcut: lsof reads every folder below this one, which takes long for a very big one; use proc_listpidspath if that bothers people.
    let open = if Path::new(path).is_dir() && !whole_drive { lsof(&["+D", path]) } else { lsof(&["--", path]) };
    let mut all = rows(with_files(open.keys().copied()));
    for row in &mut all {
        let files: BTreeSet<&String> = row.processes.iter().filter_map(|(pid, _)| open.get(pid)).flatten().collect();
        row.facts = files.iter().take(8).map(|f| f.to_string()).collect();
        if files.len() > 8 {
            row.facts.push(format!("and {} more", files.len() - 8));
        }
    }
    all
}

/// Who uses a file, folder or drive.
pub fn path(path: &str) -> Section {
    // lsof only knows the real place, so follow links such as /tmp first.
    let real = std::fs::canonicalize(path).map(|p| p.to_string_lossy().into_owned()).unwrap_or(path.into());
    let name = Path::new(path).file_name().map_or(path.into(), |n| n.to_string_lossy().into_owned());
    Section { title: name, rows: users(&real), empty: "None of your programs is using it", private: false }
}

fn drives_section() -> Section {
    let mounted = std::fs::read_dir("/Volumes").into_iter().flatten().flatten();
    // The Mac's own drive is only a link there.
    let drives = mounted.filter(|d| d.file_type().is_ok_and(|t| t.is_dir())).map(|d| {
        let path = d.path().to_string_lossy().into_owned();
        let users = users(&path);
        Row { name: d.file_name().to_string_lossy().into_owned(), badge: if users.is_empty() { "" } else { "In use" }.into(), path, users: Some(users), ..Default::default() }
    });
    Section { title: "Drives".into(), rows: drives.collect(), empty: "", private: false }
}

pub fn everything() -> Vec<Section> {
    std::thread::scope(|s| {
        let rest = [s.spawn(ports_section), s.spawn(awake_section), s.spawn(drives_section)];
        let mut all: Vec<Section> = private().into();
        all.extend(rest.into_iter().filter_map(|t| t.join().ok()));
        all
    })
}
