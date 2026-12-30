//! Finds out who is using what. Every check is a `Query`, so it can be run again later.
use crate::lang::{f, t};
use crate::programs::*;
use crate::{drives, settings, sound};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use windows_sys::Wdk::System::SystemInformation::NtQuerySystemInformation;
use windows_sys::Wdk::System::Threading::NtQueryInformationProcess;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::NetworkManagement::IpHelper::GetExtendedTcpTable;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::RestartManager::*;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::{CommandLineToArgvW, IsUserAnAdmin};

/// Which cable colour a thing gets.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Wire {
    #[default]
    Files,
    Ports,
    Privacy,
    Power,
}

#[derive(Clone, PartialEq)]
pub enum Query {
    File(String),
    Folder(String),
    Drive(char),
    Camera,
    Microphone,
    Location,
    Screen,
    Sound,
    Sleep,
    Ports(Vec<u16>),
    /// Turned around: what one program uses.
    Uses(Program),
}

/// Something that can be in use, and who is using it. Or, turned around, a program and what it uses.
#[derive(Clone, PartialEq)]
pub struct Thing {
    pub query: Query,
    pub glyph: char,
    pub title: String,
    pub subtitle: String,
    pub wire: Wire,
    pub free: String,
    /// Set when only an administrator can get the (full) answer.
    pub needs_admin: bool,
    /// Set when this is a program, and holders are the things it uses.
    pub subject: Option<Holder>,
    pub holders: Vec<Holder>,
}
impl Thing {
    fn new(query: Query, glyph: char, title: impl Into<String>) -> Thing {
        Thing { query, glyph, title: tidy(&title.into()), subtitle: String::new(), wire: Wire::Files, free: t("Nothing is using it").into(), needs_admin: false, subject: None, holders: vec![] }
    }
    /// The drive letter, when it can be ejected.
    pub fn drive(&self) -> Option<char> {
        if let Query::Drive(letter) = self.query {
            Some(letter)
        } else {
            None
        }
    }
    /// The real name, where the title may be a tidied one.
    pub fn file_name(&self) -> &str {
        if let Query::File(path) | Query::Folder(path) = &self.query {
            file_name(path)
        } else {
            &self.title
        }
    }
    /// Worth waiting for until it is free.
    pub fn can_watch(&self) -> bool {
        matches!(self.query, Query::File(_) | Query::Folder(_) | Query::Drive(_))
    }
    /// Whether this check still finds a program that an earlier one found.
    pub fn still_has(&self, holder: &Holder) -> bool {
        self.subject.is_some() || self.holders.iter().any(|h| h.is(holder))
    }
}

/// A check either answers or says why it couldn't.
pub type Answer = Result<Thing, String>;

const FILE: char = '\u{E8A5}';
const FOLDER: char = '\u{E8B7}';
pub const PORT: char = '\u{E968}';
pub const DRIVE: char = '\u{E88E}';
const CLOSED: char = '\u{E7C3}';
const SCREEN: [&str; 2] = ["graphicsCaptureProgrammatic", "graphicsCaptureWithoutBorder"];
/// Everything in the red wire's colour.
const PRIVATE: [Query; 4] = [Query::Camera, Query::Microphone, Query::Location, Query::Screen];

pub fn unknown_script() -> &'static str {
    t("Listening for connections")
}

pub fn is_admin() -> bool {
    static ADMIN: OnceLock<bool> = OnceLock::new();
    *ADMIN.get_or_init(|| unsafe { IsUserAnAdmin() != 0 })
}

pub fn run(query: &Query, running: &Running) -> Answer {
    let mut thing = match query {
        Query::File(path) => {
            let mut thing = Thing::new(query.clone(), FILE, file_name(path));
            thing.subtitle = parent(path);
            thing.holders = running.group(locking(path)?.into_iter().map(|pid| (pid, String::new())), |_| t("Has this file open").into(), |_| vec![]);
            thing
        }
        Query::Folder(path) => {
            let name = file_name(path);
            let root = name.ends_with(':');
            let mut thing = Thing::new(query.clone(), FOLDER, if root { path } else { name });
            thing.subtitle = if root { String::new() } else { parent(path) };
            thing.holders = inside(path, running)?;
            thing
        }
        Query::Drive(letter) => {
            let mut thing = Thing::new(query.clone(), DRIVE, drives::label(*letter));
            thing.subtitle = format!("{letter}:");
            thing.holders = inside(&format!("{letter}:\\"), running)?;
            thing
        }
        Query::Camera => device(query, &["webcam"], t("Camera"), '\u{E722}', running),
        Query::Microphone => device(query, &["microphone"], t("Microphone"), '\u{E720}', running),
        Query::Location => device(query, &["location"], t("Location"), '\u{E81D}', running),
        // shortcut: programs that copy the screen in Windows' oldest way aren't noted by Windows, so they don't show up
        Query::Screen => device(query, &SCREEN, t("Screen recording"), '\u{E7F4}', running),
        Query::Sound => playing(running),
        Query::Sleep => return sleep(running),
        Query::Ports(ports) => port_thing(ports.clone(), listening().into_iter().filter(|l| ports.contains(&l.port)).collect(), running),
        Query::Uses(program) => return uses(program, running),
    };
    thing.needs_admin = thing.can_watch() && !is_admin();
    Ok(thing)
}

/// Everything that needs no question from the user.
pub fn everything() -> Result<Vec<Thing>, String> {
    let running = Running::now();
    let mut queries: Vec<Query> = drives::external().into_iter().map(Query::Drive).collect();
    queries.extend(PRIVATE);
    queries.extend([Query::Sound, Query::Sleep]);
    let mut things = queries.iter().map(|q| run(q, &running)).collect::<Result<Vec<_>, _>>()?;
    things.extend(ports(&running));
    Ok(things)
}

/// The quick subset for the widget. It never searches through open files.
pub fn glance() -> Vec<Thing> {
    let running = Running::now();
    let mut things: Vec<Thing> = PRIVATE.iter().chain([&Query::Sound]).filter_map(|q| run(q, &running).ok()).collect();
    things.retain(|t| !matches!(t.query, Query::Location | Query::Screen) || !t.holders.is_empty()); // rare enough to show only when it happens
    let mut all = Thing::new(Query::Ports(vec![]), PORT, t("Ports"));
    all.wire = Wire::Ports;
    all.free = t("No program is listening on a port").into();
    for thing in ports(&running) {
        let Query::Ports(numbers) = &thing.query else { continue };
        let mut short = numbers.iter().take(2).map(u16::to_string).collect::<Vec<_>>().join(", ");
        if numbers.len() > 2 {
            short += &format!(" +{}", numbers.len() - 2);
        }
        all.holders.extend(thing.holders.into_iter().map(|h| Holder { detail: short.clone(), ..h }));
    }
    things.push(all);
    things.extend(drives::external().into_iter().map(|l| Thing::new(Query::Drive(l), DRIVE, drives::label(l))));
    things
}

/// Changes whenever `glance` would. Takes about a millisecond, so the widget can ask often.
pub fn signals() -> impl PartialEq {
    let devices: Vec<String> = ["webcam", "microphone", "location"].iter().chain(&SCREEN).flat_map(|d| [in_use(d, false), in_use(d, true), vec![String::new()]]).flatten().collect();
    let players: Vec<(u32, bool)> = sound::players().into_iter().map(|p| (p.pid, p.muted)).collect();
    let ports: Vec<(u16, u32)> = listening().into_iter().map(|l| (l.port, l.pid)).collect();
    (devices, players, ports, drives::letters())
}

/// Understands what the user typed or dropped: a port number, a file, a folder or a program's name.
pub fn understand(question: &str, running: &Running) -> Option<Query> {
    let question = question.trim().trim_matches('"');
    if question.is_empty() {
        return None;
    }
    if let Some(port) = as_port(question) {
        return port.map(|p| Query::Ports(vec![p]));
    }
    let mut path = question.to_string();
    if path.len() == 2 && path.ends_with(':') {
        path.push('\\'); // "E:" alone means a folder on E:, not E: itself
    }
    if let Ok(kind) = fs::metadata(&path) {
        let full = full_path(&path);
        let letter = full.chars().next().unwrap_or(' ').to_ascii_uppercase();
        return Some(if !kind.is_dir() {
            Query::File(full)
        } else if full.len() == 3 && drives::external().contains(&letter) {
            Query::Drive(letter)
        } else {
            Query::Folder(full)
        });
    }
    if question.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return None;
    }
    running.by_name(question).map(|p| Query::Uses(p.clone()))
}

/// "3000", ":3000", "localhost:3000" or "http://localhost:3000/". Some(None) when it looks like a port but can't be one.
fn as_port(question: &str) -> Option<Option<u16>> {
    let lower = question.to_ascii_lowercase();
    let text = lower.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("localhost").trim_start_matches(':');
    let digits = text.strip_suffix('/').unwrap_or(text);
    (!digits.is_empty() && digits.len() <= 5 && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.parse().ok())
}

// ---- What one program uses ----

fn uses(program: &Program, running: &Running) -> Answer {
    let title = friendly_name(program);
    let Some(now) = running.all.get(&program.pid).filter(|p| p.started == program.started) else {
        let mut closed = Thing::new(Query::Uses(program.clone()), CLOSED, title);
        closed.free = t("It's closed").into();
        return Ok(closed);
    };
    let owner = running.owner(now.pid);
    let family = running.family(owner.pid);
    let mut thing = Thing::new(Query::Uses(owner.clone()), CLOSED, friendly_name(owner));
    thing.free = t("It isn't holding anything of yours").into();
    thing.subject = Some(running.describe(owner, String::new()));
    let held = |glyph: char, name: String, detail: String, more: Vec<Fact>| Holder { glyph: Some(glyph), name, detail, more, ..Default::default() };
    for query in PRIVATE.into_iter().chain([Query::Sound, Query::Sleep]) {
        let device = run(&query, running)?;
        for holder in device.holders.iter().filter(|h| h.target.as_ref().is_some_and(|t| t.pid == owner.pid)) {
            thing.holders.push(held(device.glyph, device.title.clone(), holder.detail.clone(), vec![]));
        }
    }
    let open: Vec<Listener> = listening().into_iter().filter(|l| family.contains(&l.pid)).collect();
    if !open.is_empty() {
        let ports = numbers(&open);
        let detail = if ports.len() == 1 { unknown_script().into() } else { and_more(ports.len()) };
        thing.holders.push(held(PORT, f("Port {0}", &[&ports[0].to_string()]), detail, port_details(&open)));
    }

    const MOST: usize = 6;
    let folder = owner.path.as_deref().map(parent);
    let mut files: Vec<String> = open_files(|p| is_personal(p, folder.as_deref()), |pid| family.contains(&pid))?.into_iter().map(|f| plain(&f.1)).collect();
    files.sort_by_cached_key(|f| f.to_lowercase());
    files.dedup_by(|a, b| same(a, b));
    for file in files.iter().take(MOST) {
        thing.holders.push(held(if Path::new(file).is_dir() { FOLDER } else { FILE }, file_name(file).into(), parent(file), vec![]));
    }
    if files.len() > MOST {
        thing.holders.push(held(FILE, f("{0} more files", &[&(files.len() - MOST).to_string()]), String::new(), file_details(&files[MOST..])));
    }
    Ok(thing)
}

/// Leaves out the hundreds of caches, fonts and libraries every program keeps open.
pub fn is_personal(path: &str, program_folder: Option<&str>) -> bool {
    static SYSTEM: OnceLock<Vec<String>> = OnceLock::new();
    let system = SYSTEM.get_or_init(|| ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "LOCALAPPDATA", "APPDATA"].iter().filter_map(|v| std::env::var(v).ok()).collect());
    let path = plain(path);
    !system.iter().map(String::as_str).chain(program_folder).any(|f| is_inside(&path, f)) && !path.contains("\\$")
}

/// Drops the \\?\ that Windows puts in front of full paths.
fn plain(path: &str) -> String {
    match path.strip_prefix("\\\\?\\") {
        Some(rest) => rest.strip_prefix("UNC").filter(|r| r.starts_with('\\')).map_or(rest.to_string(), |r| format!("\\{r}")),
        None => path.to_string(),
    }
}

fn parent(path: &str) -> String {
    Path::new(path).parent().map_or(String::new(), |p| p.to_string_lossy().into_owned())
}

fn full_path(path: &str) -> String {
    let mut full = vec![0u16; 32768];
    unsafe {
        let length = GetFullPathNameW(wide(path).as_ptr(), full.len() as u32, full.as_mut_ptr(), null_mut());
        if length == 0 {
            path.to_string()
        } else {
            narrow(&full)
        }
    }
}

fn and_more(count: usize) -> String {
    f("and {0} more", &[&(count - 1).to_string()])
}

// ---- Files, folders and drives ----

fn check(error: u32) -> Result<(), String> {
    if error == 0 {
        Ok(())
    } else {
        Err(message(error))
    }
}

/// Windows' own words for an error number.
pub fn message(error: u32) -> String {
    let text = std::io::Error::from_raw_os_error(error as i32).to_string();
    text.split(" (os error").next().unwrap_or_default().trim().to_string()
}

fn locking(path: &str) -> Result<Vec<u32>, String> {
    struct Session(u32);
    impl Drop for Session {
        fn drop(&mut self) {
            unsafe { RmEndSession(self.0) };
        }
    }
    unsafe {
        let (mut session, mut key) = (0, [0u16; 33]);
        check(RmStartSession(&mut session, 0, key.as_mut_ptr()))?;
        let session = Session(session);
        let path = wide(path);
        check(RmRegisterResources(session.0, 1, &path.as_ptr(), 0, null(), 0, null()))?;
        let mut list: Vec<RM_PROCESS_INFO> = vec![];
        loop {
            let (mut needed, mut count, mut reasons) = (0, list.len() as u32, 0);
            let result = RmGetList(session.0, &mut needed, &mut count, list.as_mut_ptr(), &mut reasons);
            if result == ERROR_MORE_DATA {
                list.resize(needed as usize + 4, std::mem::zeroed());
                continue;
            }
            check(result)?;
            return Ok(list[..count as usize].iter().map(|p| p.Process.dwProcessId).collect());
        }
    }
}

fn inside(folder: &str, running: &Running) -> Result<Vec<Holder>, String> {
    let Some(root) = real_path(folder) else { return Ok(vec![]) };
    let wanted = |path: &str| is_inside(path, &root) && !path.contains("\\$Extend") && !path.contains("\\System Volume Information");
    let mut uses = open_files(wanted, |_| true)?;
    let programs = running.all.values().filter_map(|p| Some((p.pid, format!("\\\\?\\{}", p.path.as_ref()?))));
    uses.extend(programs.filter(|p| wanted(&p.1)));
    Ok(running.group(uses, describe_files, |paths| file_details(&paths.iter().map(|p| plain(p)).collect::<Vec<_>>())))
}

fn describe_files(paths: &[String]) -> String {
    let files: Vec<&String> = paths.iter().filter(|p| !Path::new(p).is_dir()).collect();
    match files.len() {
        0 => f("Is working in {0}", &[file_name(&plain(&paths[0]))]),
        1 => f("Has {0} open", &[file_name(files[0])]),
        n => f("Has {0} open, {1}", &[file_name(files[0]), &and_more(n)]),
    }
}

fn file_details(paths: &[String]) -> Vec<Fact> {
    const MOST: usize = 40;
    let mut facts: Vec<Fact> = paths.iter().take(MOST).map(|p| if Path::new(p).is_dir() { Fact::new(FOLDER, t("Folder"), p) } else { Fact::new(FILE, t("File"), p) }).collect();
    if paths.len() > MOST {
        facts.push(Fact::new(' ', "", and_more(paths.len() - MOST + 1)));
    }
    facts
}

/// Where a path leads to, after every link on the way.
pub fn real_path(path: &str) -> Option<String> {
    let handle = Handle(unsafe { CreateFileW(wide(path).as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, null_mut()) });
    let mut room = vec![0u16; 32768];
    let length = if handle.ok() { unsafe { GetFinalPathNameByHandleW(handle.0, room.as_mut_ptr(), 32768, 0) } } else { 0 };
    path_in(&room, length)
}

fn path_in(room: &[u16], length: u32) -> Option<String> {
    let length = length as usize;
    (length > 0 && length < room.len()).then(|| String::from_utf16_lossy(&room[..length]))
}

/// Handles that never answered. Waiting for a folder to be free looks every few seconds and shouldn't get stuck on them each time.
static STUCK: Mutex<BTreeSet<(u32, usize)>> = Mutex::new(BTreeSet::new());

/// For a fresh look: by now, a number may belong to something else.
pub fn retry_stuck() {
    STUCK.lock().unwrap().clear();
}

/// What the worker and the thread watching over it share.
struct Search<'a> {
    handles: Vec<(u32, HANDLE)>,
    processes: HashMap<u32, Handle>,
    wanted: &'a dyn Fn(&str) -> bool,
    next: AtomicUsize,
    /// Our own copy of the handle being asked about.
    copy: AtomicIsize,
    room: Vec<u16>,
    found: Vec<(u32, String)>,
}

/// Open files that pass the test, in the processes that pass theirs.
fn open_files(wanted: impl Fn(&str) -> bool, by: impl Fn(u32) -> bool) -> Result<Vec<(u32, String)>, String> {
    unsafe extern "system" fn worker(search: *mut core::ffi::c_void) -> u32 {
        let search = &mut *(search as *mut Search);
        while let Some(&(pid, value)) = search.handles.get(search.next.load(SeqCst)) {
            let mut copy = null_mut();
            if DuplicateHandle(search.processes[&pid].0, value, GetCurrentProcess(), &mut copy, 0, 0, DUPLICATE_SAME_ACCESS) != 0 {
                search.copy.store(copy as isize, SeqCst);
                let length = if GetFileType(copy) == FILE_TYPE_DISK { GetFinalPathNameByHandleW(copy, search.room.as_mut_ptr(), search.room.len() as u32, 0) } else { 0 };
                CloseHandle(search.copy.swap(0, SeqCst) as HANDLE);
                // Only now, because this asks for memory, and the thread may be ended while `copy` is set.
                if let Some(path) = path_in(&search.room, length).filter(|p| (search.wanted)(p)) {
                    search.found.push((pid, path));
                }
            }
            search.next.fetch_add(1, SeqCst);
        }
        0
    }

    let mut handles = file_handles(by)?;
    let mut processes = HashMap::new();
    for &(pid, _) in &handles {
        processes.entry(pid).or_insert_with(|| Handle::process(PROCESS_DUP_HANDLE, pid));
    }
    {
        let stuck = STUCK.lock().unwrap();
        handles.retain(|h| processes[&h.0].ok() && !stuck.contains(&(h.0, h.1 as usize)));
    }
    let mut search = Box::new(Search { handles, processes, wanted: &wanted, next: 0.into(), copy: 0.into(), room: vec![0; 32768], found: vec![] });
    let shared: *mut Search = &mut *search;
    unsafe {
        while (*shared).next.load(SeqCst) < search.handles.len() {
            // Asking about a busy pipe can block forever, so a worker asks, and is stopped if it gets stuck there.
            let thread = Handle(CreateThread(null(), 1 << 18, Some(worker), shared as *const _, 0, null_mut()));
            if !thread.ok() {
                return Err(message(GetLastError()));
            }
            let (mut seen, mut waits) = (usize::MAX, 0);
            while WaitForSingleObject(thread.0, 15) == WAIT_TIMEOUT {
                let now = (*shared).next.load(SeqCst);
                waits = if now == seen { waits + 1 } else { 0 };
                seen = now;
                if waits < 4 || (*shared).copy.load(SeqCst) == 0 {
                    continue;
                }
                // It waits inside Windows, holding no lock of ours, so ending it there is safe.
                // Not when it has just woken up.
                if (*shared).next.load(SeqCst) != now || (*shared).copy.load(SeqCst) == 0 {
                    continue;
                }
                TerminateThread(thread.0, 0);
                if WaitForSingleObject(thread.0, 1000) != WAIT_OBJECT_0 {
                    // Windows ends it when its question returns. Until then, leave it the memory the answer goes to.
                    std::mem::forget(search);
                    return Err(t("Windows didn't answer in time.").into());
                }
                CloseHandle((*shared).copy.swap(0, SeqCst) as HANDLE);
                if let Some(&(pid, value)) = search.handles.get((*shared).next.fetch_add(1, SeqCst)) {
                    STUCK.lock().unwrap().insert((pid, value as usize));
                }
                break;
            }
        }
        Ok(std::mem::take(&mut (*shared).found))
    }
}

fn file_handles(by: impl Fn(u32) -> bool) -> Result<Vec<(u32, HANDLE)>, String> {
    // The table Windows returns: a count and a spare number, then these.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Entry {
        object: usize,
        pid: usize,
        value: usize,
        access: u32,
        trace: u16,
        kind: u16,
        attributes: u32,
        spare: u32,
    }
    // A file of our own shows which type number means "file" on this version of Windows.
    let sample = std::env::current_exe().and_then(fs::File::open).map_err(|e| e.to_string())?;
    let (me, own) = (std::process::id() as usize, sample.as_raw_handle() as usize);
    let mut table: Vec<Entry> = Vec::new();
    let mut room = 1 << 18;
    let count = loop {
        table.reserve_exact(room);
        let mut needed = 0;
        let status = unsafe { NtQuerySystemInformation(64, table.as_mut_ptr().cast(), (room * size_of::<Entry>()) as u32, &mut needed) };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            room = (room * 2).max(needed as usize / size_of::<Entry>() + 1000);
            continue;
        }
        if status != 0 {
            return Err(f("Windows did not list the open files ({0}).", &[&format!("{status:X}")]));
        }
        break unsafe { table.as_ptr().cast::<usize>().read() };
    };
    let entries = unsafe { std::slice::from_raw_parts(table.as_ptr().cast::<u8>().add(16).cast::<Entry>(), count) };
    let file = entries.iter().find(|e| e.pid == me && e.value == own).map(|e| e.kind);
    Ok(entries.iter().filter(|e| Some(e.kind) == file && e.pid != me && by(e.pid as u32)).map(|e| (e.pid as u32, e.value as HANDLE)).collect())
}

// ---- Camera, microphone and sound ----

fn device(query: &Query, capabilities: &[&str], title: &str, glyph: char, running: &Running) -> Thing {
    let mut thing = Thing::new(query.clone(), glyph, title);
    thing.wire = Wire::Privacy;
    let mut found: Vec<Holder> = vec![];
    for package in capabilities.iter().flat_map(|c| in_use(c, false)) {
        found.extend(running.group_by_file(|p| is_from_package(p, &package), t("Using it now")));
    }
    for id in capabilities.iter().flat_map(|c| in_use(c, true)) {
        let mut path = id.replace('#', "\\");
        if path.contains('~') {
            // A short name like PROGRA~1.
            let mut long = vec![0u16; 32768];
            if unsafe { GetLongPathNameW(wide(&path).as_ptr(), long.as_mut_ptr(), 32768) } > 0 {
                path = narrow(&long);
            }
        }
        found.extend(running.group_by_file(|p| same(p, &path), t("Using it now")));
    }
    for holder in found {
        if !thing.holders.iter().any(|h| h.is(&holder)) {
            thing.holders.push(holder);
        }
    }
    thing
}

/// Windows itself notes when each program starts and stops. A start with no stop means "now".
fn in_use(capability: &str, desktop: bool) -> Vec<String> {
    let store = format!("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\{capability}{}", if desktop { "\\NonPackaged" } else { "" });
    let mut found = vec![];
    for hive in [settings::USER, settings::MACHINE] {
        for id in settings::children(hive, &store) {
            let read = |name| settings::number(hive, &format!("{store}\\{id}"), name);
            if read("LastUsedTimeStart").unwrap_or(0) > 0 && read("LastUsedTimeStop") == Some(0) {
                found.push(id);
            }
        }
    }
    found
}

/// "Name_publisher" is the package; its folder is "Name_version_cpu__publisher" or "Name_publisher".
pub fn is_from_package(path: &str, package: &str) -> bool {
    let (path, package) = (path.to_lowercase(), package.to_lowercase());
    let Some((name, publisher)) = package.rsplit_once('_') else { return false };
    path.split('\\').rev().skip(1).any(|folder| folder.strip_prefix(name).and_then(|f| f.strip_suffix(publisher)).is_some_and(|middle| middle.starts_with('_') && middle.ends_with('_')))
}

fn playing(running: &Running) -> Thing {
    let (playing, muted) = (t("Playing now"), t("Muted"));
    let mut thing = Thing::new(Query::Sound, '\u{E767}', t("Sound"));
    thing.wire = Wire::Power;
    thing.free = t("Nothing is playing").into();
    let players = sound::players().into_iter().map(|p| {
        (
            p.pid,
            if p.muted {
                muted
            } else if p.playing {
                playing
            } else {
                t("Silent, but has sound open")
            }
            .to_string(),
        )
    });
    thing.holders = running.group(players, |states| if states.iter().any(|s| s == playing) { playing.into() } else { states[0].clone() }, |_| vec![]);
    for holder in &mut thing.holders {
        holder.muted = Some(holder.detail == muted);
    }
    thing
}

pub fn mute(target: &Program, mute: bool) {
    let running = Running::now();
    if running.all.get(&target.pid).is_some_and(|p| p.started == target.started) {
        sound::mute(&running.family(target.pid), mute);
    }
}

// ---- Sleep ----

fn sleep(running: &Running) -> Answer {
    let mut thing = Thing::new(Query::Sleep, '\u{E708}', t("Sleep"));
    thing.wire = Wire::Power;
    if !is_admin() {
        thing.free = t("Windows only tells administrators what keeps a PC awake").into();
        thing.needs_admin = true;
        return Ok(thing);
    }
    thing.free = t("Nothing is keeping your PC awake").into();
    const NO_WINDOW: u32 = 0x08000000;
    // Not from %SystemRoot%: any program can change that for this user, and this runs as administrator.
    let mut system = [0u16; 260];
    unsafe { GetSystemDirectoryW(system.as_mut_ptr(), 260) };
    let powercfg = format!("{}\\powercfg.exe", narrow(&system));
    let output = std::process::Command::new(powercfg).arg("/requests").creation_flags(NO_WINDOW).output().map_err(|e| e.to_string())?;
    let mut seen = HashSet::new();
    for (name, reason) in parse_power_requests(&String::from_utf8_lossy(&output.stdout)) {
        if !seen.insert(name.clone()) {
            continue;
        }
        let path = from_device_path(&name);
        let programs = running.group_by_file(|p| same(p, &path), &reason);
        if programs.is_empty() {
            let short = name.split(" (").next().unwrap_or(&name);
            thing.holders.push(Holder { name: file_name(short).into(), detail: reason, blocked: Some(t("Part of Windows or a driver.").into()), ..Default::default() });
        }
        thing.holders.extend(programs);
    }
    Ok(thing)
}

/// Who asked, and why.
pub fn parse_power_requests(output: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = vec![];
    let (mut section, mut fresh) = ("", false);
    for line in output.lines().map(str::trim) {
        let entry = line.strip_prefix('[').and_then(|l| l.split_once(']')).map(|l| l.1.trim());
        if line.strip_suffix(':').is_some_and(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_uppercase())) {
            (section, fresh) = (line, false);
        } else if section == "PERFBOOST:" || line.is_empty() {
            fresh = false; // speeds the PC up, doesn't keep it awake
        } else if let Some(name) = entry {
            found.push((name.into(), if section == "DISPLAY:" { t("Keeps the screen on") } else { t("Keeps the PC awake") }.into()));
            fresh = true;
        } else if fresh {
            let reason = &mut found.last_mut().unwrap().1;
            *reason = format!("{reason}: {}", line.trim_end_matches('.'));
            fresh = false;
        }
    }
    found
}

fn from_device_path(path: &str) -> String {
    for letter in drives::letters() {
        let mut device = [0u16; 1024];
        unsafe { QueryDosDeviceW(wide(&format!("{letter}:")).as_ptr(), device.as_mut_ptr(), 1024) };
        let device = narrow(&device);
        if !device.is_empty() && is_inside(path, &device) {
            return format!("{letter}:{}", path.get(device.trim_end_matches('\\').len()..).unwrap_or_default());
        }
    }
    path.into()
}

// ---- Ports ----

struct Listener {
    port: u16,
    pid: u32,
    /// Only this PC can reach it.
    local: bool,
}

fn numbers(listeners: &[Listener]) -> Vec<u16> {
    let mut ports: Vec<u16> = listeners.iter().map(|l| l.port).collect();
    ports.sort();
    ports.dedup();
    ports
}

/// Ports opened by programs the user runs, one entry per program. Windows' own ports are left out; asking for one by number still finds it.
fn ports(running: &Running) -> Vec<Thing> {
    let mut owners: BTreeMap<u32, Vec<Listener>> = BTreeMap::new();
    for listener in listening() {
        if running.all.get(&listener.pid).and_then(|p| p.path.as_deref()).is_some_and(|p| !is_in_windows(p)) {
            owners.entry(running.owner(listener.pid).pid).or_default().push(listener);
        }
    }
    let mut things: Vec<Thing> = owners.into_values().map(|l| port_thing(numbers(&l), l, running)).collect();
    things.sort_by_cached_key(|t| t.holders.first().map(|h| h.name.to_lowercase()));
    things
}

fn port_thing(ports: Vec<u16>, listeners: Vec<Listener>, running: &Running) -> Thing {
    let mut thing = Thing::new(Query::Ports(ports.clone()), PORT, f("Port {0}", &[&ports[0].to_string()]));
    thing.wire = Wire::Ports;
    if ports.len() > 1 {
        thing.subtitle = and_more(ports.len());
    }
    let scripts = listeners.iter().map(|l| (l.pid, describe_script(&command_line(l.pid))));
    thing.holders = running.group(scripts, |found| if found.len() == 1 { found[0].clone() } else { unknown_script().into() }, |_| vec![]);
    let mut by_owner: HashMap<u32, Vec<Listener>> = HashMap::new();
    for listener in listeners.into_iter().filter(|l| running.all.contains_key(&l.pid)) {
        by_owner.entry(running.owner(listener.pid).pid).or_default().push(listener);
    }
    for holder in &mut thing.holders {
        if let Some(theirs) = holder.target.as_ref().and_then(|t| by_owner.get(&t.pid)) {
            holder.more.splice(0..0, port_details(theirs));
        }
    }
    thing
}

/// Ports with the same story to tell share one line.
fn port_details(listeners: &[Listener]) -> Vec<Fact> {
    let several = listeners.iter().any(|l| l.pid != listeners[0].pid);
    let mut facts: Vec<Fact> = vec![];
    for port in numbers(listeners) {
        let mut theirs = listeners.iter().filter(|l| l.port == port).peekable();
        let pid = theirs.peek().map_or(0, |l| l.pid);
        let (glyph, reach) = if theirs.all(|l| l.local) { ('\u{E72E}', t("Only this PC can connect")) } else { ('\u{E774}', t("Other devices on your network may connect")) };
        let script = describe_script(&command_line(pid));
        let mut lines = vec![];
        if script != unknown_script() {
            lines.push(script);
        }
        lines.push(reach.into());
        if several {
            lines.push(f("Process {0}", &[&pid.to_string()]));
        }
        let value = lines.join("\r\n");
        match facts.iter_mut().find(|f| f.value == value) {
            Some(same) => same.numbers.push(port.to_string()),
            None => facts.push(Fact { numbers: vec![port.to_string()], ..Fact::new(glyph, t("Ports"), value) }),
        }
    }
    facts
}

fn listening() -> Vec<Listener> {
    let mut found = vec![];
    let mut table: Vec<u32> = vec![0; 4096];
    for (family, row, address, port, pid) in [(2, 6, 1..2, 2, 5), (23, 14, 0..4, 5, 13)] {
        let mut size = (table.len() * 4) as u32;
        while unsafe { GetExtendedTcpTable(table.as_mut_ptr().cast(), &mut size, 0, family, 3, 0) } == ERROR_INSUFFICIENT_BUFFER {
            size += 1024; // room for a few that open right now
            table.resize(size as usize / 4, 0);
        }
        for entry in table[1..].chunks_exact(row).take(table[0] as usize) {
            let local = if family == 2 { entry[1] & 0xFF == 127 } else { entry[address.clone()] == [0, 0, 0, 1u32.to_be()] };
            found.push(Listener { port: u16::from_be(entry[port] as u16), pid: entry[pid], local });
        }
    }
    found
}

fn command_line(pid: u32) -> String {
    let process = Handle::process(PROCESS_QUERY_LIMITED_INFORMATION, pid);
    let mut size = 0;
    unsafe {
        if !process.ok() {
            return String::new();
        }
        NtQueryInformationProcess(process.0, 60, null_mut(), 0, &mut size);
        let mut text = vec![0u64; size as usize / 8 + 1]; // a UNICODE_STRING, then the text it points at
        if size == 0 || NtQueryInformationProcess(process.0, 60, text.as_mut_ptr().cast(), size, &mut size) != 0 {
            return String::new();
        }
        let line = &*(text.as_ptr() as *const UNICODE_STRING);
        if line.Buffer.is_null() {
            String::new()
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(line.Buffer, line.Length as usize / 2))
        }
    }
}

/// Names the project or script behind a dev server. Shows no other arguments: they can hold passwords.
pub fn describe_script(command_line: &str) -> String {
    const KINDS: [&str; 9] = [".js", ".mjs", ".cjs", ".ts", ".py", ".rb", ".php", ".jar", ".dll"];
    if command_line.trim().is_empty() {
        return unknown_script().into();
    }
    let arguments: Vec<String> = unsafe {
        let mut count = 0;
        let list = CommandLineToArgvW(wide(command_line).as_ptr(), &mut count);
        if list.is_null() {
            return unknown_script().into();
        }
        let read = |i: usize| {
            let text = *list.add(i);
            let length = (0..).take_while(|&n| *text.add(n) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
        };
        let arguments = (0..count as usize).map(read).collect();
        LocalFree(list.cast());
        arguments
    };
    let is_script = |a: &&String| KINDS.iter().any(|k| a.to_lowercase().ends_with(k));
    let Some(script) = arguments.iter().skip(1).find(is_script) else { return unknown_script().into() };
    let script = if Path::new(script).is_absolute() { full_path(script) } else { script.clone() };
    let parts: Vec<&str> = script.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    if let Some(at) = parts.iter().position(|&p| p == "node_modules") {
        if at > 0 && at + 1 < parts.len() {
            let scoped = parts[at + 1].starts_with('@') && at + 2 < parts.len();
            let module = parts[at + 1..at + 2 + scoped as usize].join("/");
            return f("Runs {0} in {1}", &[&module, parts[at - 1]]);
        }
    }
    match parts.as_slice() {
        [.., folder, file] if !folder.ends_with(':') => f("Runs {0} in {1}", &[file, folder]),
        [.., file] => f("Runs {0}", &[file]),
        [] => unknown_script().into(),
    }
}
