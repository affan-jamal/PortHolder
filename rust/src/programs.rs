//! The programs running at one moment, and closing them.
use crate::lang::{f, t};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Globalization::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::System::Time::FileTimeToSystemTime;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Text as Windows wants it.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Text as Windows gives it: up to the first zero.
pub fn narrow(text: &[u16]) -> String {
    String::from_utf16_lossy(&text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())])
}

/// Closes itself. Null when opening failed.
pub struct Handle(pub HANDLE);
impl Handle {
    pub fn process(access: u32, pid: u32) -> Handle {
        Handle(unsafe { OpenProcess(access, 0, pid) })
    }
    pub fn ok(&self) -> bool {
        !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        if self.ok() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Program {
    pub pid: u32,
    pub parent: u32,
    pub exe: String,
    pub path: Option<String>,
    pub started: u64,
    pub critical: bool,
}

/// One line of the details under a program.
#[derive(Clone, PartialEq)]
pub struct Fact {
    pub glyph: char,
    pub name: String,
    /// Port numbers that the value is true for.
    pub numbers: Vec<String>,
    pub value: String,
}
impl Fact {
    pub fn new(glyph: char, name: impl Into<String>, value: impl Into<String>) -> Fact {
        Fact { glyph, name: name.into(), numbers: vec![], value: value.into() }
    }
}

/// One program that is using something, and what closing it would act on.
#[derive(Clone, Default, PartialEq)]
pub struct Holder {
    pub name: String,
    pub detail: String,
    pub path: Option<String>,
    /// Shown instead of a program's icon, for a file or device that a program is holding.
    pub glyph: Option<char>,
    /// Only for sound: whether it is muted.
    pub muted: Option<bool>,
    pub more: Vec<Fact>,
    pub target: Option<Program>,
    pub has_window: bool,
    /// Why we don't offer to close it.
    pub blocked: Option<String>,
}
impl Holder {
    /// Two checks show the same program when these match.
    pub fn is(&self, other: &Holder) -> bool {
        match (&self.target, &other.target) {
            (Some(a), Some(b)) => a.pid == b.pid && a.started == b.started,
            (None, None) => self.name == other.name && self.detail == other.detail,
            _ => false,
        }
    }
}

pub struct Running {
    pub all: BTreeMap<u32, Program>,
    windowed: HashSet<u32>,
}

const WINDOWS_PARTS: [&str; 11] =
    ["svchost.exe", "services.exe", "winlogon.exe", "dwm.exe", "sihost.exe", "audiodg.exe", "spoolsv.exe", "fontdrvhost.exe", "applicationframehost.exe", "searchindexer.exe", "runtimebroker.exe"];

impl Running {
    pub fn now() -> Running {
        let mut all = BTreeMap::new();
        unsafe {
            let snapshot = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0));
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snapshot.0, &mut entry);
            while more != 0 {
                let mut program = Program { pid: entry.th32ProcessID, parent: entry.th32ParentProcessID, exe: narrow(&entry.szExeFile), ..Default::default() };
                fill(&mut program);
                all.insert(program.pid, program);
                more = Process32NextW(snapshot.0, &mut entry);
            }
        }
        Running { all, windowed: windows().into_iter().map(|w| w.1).collect() }
    }

    /// Helper processes (a browser tab, an Electron worker) lead back to the one that owns the window.
    pub fn owner(&self, pid: u32) -> &Program {
        let program = &self.all[&pid];
        let mut at = program;
        loop {
            if self.windowed.contains(&at.pid) {
                return at;
            }
            match self.all.get(&at.parent) {
                Some(parent) if at.path.is_some() && parent.path == at.path && parent.started < at.started => at = parent,
                _ => return program,
            }
        }
    }

    /// A program together with its helpers.
    pub fn family(&self, owner: u32) -> HashSet<u32> {
        self.all.keys().copied().filter(|&p| self.owner(p).pid == owner).collect()
    }

    /// Turns "process X uses Y" facts into one entry per program.
    pub fn group(&self, uses: impl IntoIterator<Item = (u32, String)>, describe: impl Fn(&[String]) -> String, more: impl Fn(&[String]) -> Vec<Fact>) -> Vec<Holder> {
        let me = std::process::id();
        let mut owners: BTreeMap<u32, Vec<String>> = BTreeMap::new();
        for (pid, what) in uses {
            if pid != me && self.all.contains_key(&pid) {
                let list = owners.entry(self.owner(pid).pid).or_default();
                if !list.iter().any(|w| same(w, &what)) {
                    list.push(what);
                }
            }
        }
        let mut holders: Vec<Holder> = owners
            .into_iter()
            .map(|(pid, what)| {
                let mut holder = self.describe(&self.all[&pid], describe(&what));
                holder.more.splice(0..0, more(&what));
                holder
            })
            .collect();
        holders.sort_by_cached_key(|h| h.name.to_lowercase());
        holders
    }

    /// For facts that name only a program file, not a process: Windows doesn't say which copy it is.
    pub fn group_by_file(&self, matches: impl Fn(&str) -> bool, detail: &str) -> Vec<Holder> {
        let uses = self.all.values().filter(|p| p.path.as_deref().is_some_and(&matches)).map(|p| (p.pid, String::new()));
        let mut holders = self.group(uses, |_| detail.to_string(), |_| vec![]);
        let copies = holders.len();
        if copies > 1 {
            holders.truncate(1);
            holders[0].blocked.get_or_insert(f("{0} copies are running, so close the right one yourself.", &[&copies.to_string()]));
        }
        holders
    }

    /// The best match for a typed name. One with a window beats a background one.
    pub fn by_name(&self, name: &str) -> Option<&Program> {
        let name = name.to_lowercase();
        let fit = |candidate: &str| match candidate.to_lowercase().find(&name) {
            None => 3,
            Some(0) if candidate.chars().count() == name.chars().count() => 0,
            Some(0) => 1,
            Some(_) => 2,
        };
        self.all
            .values()
            .filter(|p| p.path.is_some())
            .map(|p| self.owner(p.pid))
            .map(|p| (fit(stem(&p.exe)).min(fit(&friendly_name(p))), !self.windowed.contains(&p.pid), p))
            .filter(|m| m.0 < 3)
            .min_by_key(|m| (m.0, m.1))
            .map(|m| m.2)
    }

    pub fn describe(&self, program: &Program, detail: String) -> Holder {
        let mut more = vec![];
        if let Some(path) = &program.path {
            more.push(Fact::new('\u{ECAA}', t("Program"), path));
        }
        let pid = program.pid.to_string();
        more.push(Fact::new('\u{E823}', t("Process"), if program.started > 0 { f("{0}, running since {1}", &[&pid, &local_time(program.started)]) } else { pid }));
        Holder {
            name: friendly_name(program),
            detail,
            path: program.path.clone(),
            more,
            has_window: self.windowed.contains(&program.pid),
            blocked: why_not_close(program).map(String::from),
            target: Some(program.clone()),
            ..Default::default()
        }
    }
}

pub fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

pub fn is_inside(path: &str, folder: &str) -> bool {
    let folder = folder.trim_end_matches('\\');
    path.get(..folder.len()).is_some_and(|start| same(start, folder)) && matches!(path.as_bytes().get(folder.len()), None | Some(b'\\'))
}

/// Programs and files choose their own names, and those end up in our questions. So no line breaks, nothing that turns the reading direction around, and not endless.
pub fn tidy(name: &str) -> String {
    const MOST: usize = 120;
    let turns = |c: char| matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    let mut tidy: String = name.chars().filter(|&c| !turns(c)).map(|c| if c.is_control() { ' ' } else { c }).take(MOST + 1).collect();
    if tidy.chars().count() > MOST {
        tidy.pop();
        tidy.push('\u{2026}');
    }
    tidy
}

pub fn file_name(path: &str) -> &str {
    path.trim_end_matches('\\').rsplit(['\\', '/']).next().unwrap_or("")
}

fn stem(exe: &str) -> &str {
    exe.rsplit_once('.').map_or(exe, |s| s.0)
}

fn fill(program: &mut Program) {
    unsafe {
        let handle = Handle::process(PROCESS_QUERY_LIMITED_INFORMATION, program.pid);
        // Windows can still list a program for a moment after it has ended.
        let mut code = 0;
        if !handle.ok() || GetExitCodeProcess(handle.0, &mut code) != 0 && code != STILL_ACTIVE as u32 {
            return;
        }
        let mut short = [0u16; 512];
        let mut size = short.len() as u32;
        if QueryFullProcessImageNameW(handle.0, 0, short.as_mut_ptr(), &mut size) != 0 {
            program.path = Some(String::from_utf16_lossy(&short[..size as usize]));
        } else if GetLastError() == ERROR_INSUFFICIENT_BUFFER {
            let mut long = vec![0u16; 32768];
            size = 32768;
            if QueryFullProcessImageNameW(handle.0, 0, long.as_mut_ptr(), &mut size) != 0 {
                program.path = Some(String::from_utf16_lossy(&long[..size as usize]));
            }
        }
        let mut times: [FILETIME; 4] = std::mem::zeroed();
        let [created, exited, kernel, user] = &mut times;
        if GetProcessTimes(handle.0, created, exited, kernel, user) != 0 {
            program.started = (created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64;
        }
        let mut critical: BOOL = 0;
        IsProcessCritical(handle.0, &mut critical);
        program.critical = critical != 0;
    }
}

pub fn look(pid: u32) -> Program {
    let mut program = Program { pid, ..Default::default() };
    fill(&mut program);
    program.exe = file_name(program.path.as_deref().unwrap_or("")).to_string();
    program
}

/// Visible top-level windows and the process id that owns each.
fn windows() -> Vec<(HWND, u32)> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        if IsWindowVisible(window) != 0 && GetWindow(window, GW_OWNER).is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            (*(found as *mut Vec<(HWND, u32)>)).push((window, pid));
        }
        1
    }
    let mut found = vec![];
    unsafe { EnumWindows(Some(each), &mut found as *mut _ as LPARAM) };
    found
}

/// The program behind the window at a point on the screen, and that window. None over our own windows.
pub fn at(point: POINT) -> Option<(Program, HWND)> {
    unsafe extern "system" fn each(child: HWND, state: LPARAM) -> BOOL {
        let state = &mut *(state as *mut (u32, u32));
        let mut pid = 0;
        GetWindowThreadProcessId(child, &mut pid);
        if pid == state.0 {
            return 1;
        }
        state.1 = pid;
        0
    }
    unsafe {
        let window = GetAncestor(WindowFromPoint(point), GA_ROOT);
        let mut pid = 0;
        if window.is_null() || GetWindowThreadProcessId(window, &mut pid) == 0 || pid == std::process::id() {
            return None;
        }
        let mut found = look(pid);
        if same(&found.exe, "ApplicationFrameHost.exe") {
            // Store apps draw inside a frame that belongs to Windows; the real program owns a window within it.
            let mut inner = (pid, 0);
            EnumChildWindows(window, Some(each), &mut inner as *mut _ as LPARAM);
            if inner.1 != 0 {
                found = look(inner.1);
            }
        }
        found.path.is_some().then_some((found, window))
    }
}

/// By its place, because anyone can call a program svchost.exe. Not from %SystemRoot%, which any program can change for this user.
pub fn is_in_windows(path: &str) -> bool {
    static FOLDER: OnceLock<String> = OnceLock::new();
    is_inside(
        path,
        FOLDER.get_or_init(|| {
            let mut folder = [0u16; 260];
            unsafe { GetSystemWindowsDirectoryW(folder.as_mut_ptr(), 260) };
            narrow(&folder)
        }),
    )
}

pub fn why_not_close(program: &Program) -> Option<&'static str> {
    let exe = program.exe.to_lowercase();
    if exe == "explorer.exe" {
        Some(t("Close its folder windows yourself."))
    } else if program.pid <= 4 || program.critical || WINDOWS_PARTS.contains(&exe.as_str()) && program.path.as_deref().is_some_and(is_in_windows) {
        Some(t("Part of Windows, so it stays open."))
    } else if program.path.is_none() {
        Some(t("Windows protects this program."))
    } else {
        None
    }
}

pub fn friendly_name(program: &Program) -> String {
    static NAMES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    if program.pid == 4 {
        return "Windows".into();
    }
    let Some(path) = &program.path else { return stem(&program.exe).to_string() };
    let names = NAMES.get_or_init(Default::default);
    if let Some(name) = names.lock().unwrap().get(path) {
        return name.clone();
    }
    // Without holding the list, because a file on a slow network can take long.
    let name = tidy(&description(path).unwrap_or_else(|| stem(&program.exe).to_string()));
    names.lock().unwrap().insert(path.clone(), name.clone());
    name
}

/// What the program file calls itself.
fn description(path: &str) -> Option<String> {
    unsafe {
        let path = wide(path);
        let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let read = |key: &str| {
            let (mut at, mut length) = (null_mut(), 0);
            (VerQueryValueW(data.as_ptr().cast(), wide(key).as_ptr(), &mut at, &mut length) != 0 && length > 0).then_some((at as *const u16, length as usize))
        };
        let mut languages = vec![];
        if let Some((at, length)) = read("\\VarFileInfo\\Translation") {
            if length >= 4 {
                languages.push((at.read_unaligned(), at.add(1).read_unaligned()));
            }
        }
        languages.extend([(0x409, 0x4B0), (0x409, 0x4E4), (0x409, 0)]);
        languages.into_iter().find_map(|(language, page)| {
            let (at, length) = read(&format!("\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"))?;
            // The file itself says how long this is, so never read past what we have of it.
            let room = (data.as_ptr_range().end as usize).saturating_sub(at as usize) / 2;
            let name = narrow(std::slice::from_raw_parts(at, length.min(room))).trim().to_string();
            (!name.is_empty()).then_some(name)
        })
    }
}

/// A moment, written the way this PC writes dates.
fn local_time(moment: u64) -> String {
    unsafe {
        let moment = FILETIME { dwLowDateTime: moment as u32, dwHighDateTime: (moment >> 32) as u32 };
        let mut local = std::mem::zeroed();
        let mut time = std::mem::zeroed();
        FileTimeToLocalFileTime(&moment, &mut local);
        FileTimeToSystemTime(&local, &mut time);
        let (mut day, mut hour) = ([0u16; 80], [0u16; 80]);
        GetDateFormatEx(null(), DATE_SHORTDATE, &time, null(), day.as_mut_ptr(), 80, null());
        GetTimeFormatEx(null(), TIME_NOSECONDS, &time, null(), hour.as_mut_ptr(), 80);
        format!("{} {}", narrow(&day), narrow(&hour))
    }
}

/// Asks politely, as the X button does, so the program can offer to save.
pub fn ask_to_close(target: &Program) {
    if is_same(target) {
        for (window, _) in windows().into_iter().filter(|w| w.1 == target.pid) {
            unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
        }
    }
}

/// Fails with Windows' error number.
pub fn force_close(target: &Program) -> Result<(), u32> {
    unsafe {
        let handle = Handle::process(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, target.pid);
        if !handle.ok() {
            let error = GetLastError();
            return if error == ERROR_INVALID_PARAMETER { Ok(()) } else { Err(error) };
            // it has just gone
        }
        // Checked with the handle open, so the process id can't move to another program in between.
        if is_same(target) && TerminateProcess(handle.0, 1) == 0 {
            return Err(GetLastError());
        }
        Ok(())
    }
}

/// Windows reuses process ids, so check it is still the program the user saw.
fn is_same(program: &Program) -> bool {
    let now = look(program.pid);
    now.path.is_some() && now.path == program.path && now.started == program.started
}
