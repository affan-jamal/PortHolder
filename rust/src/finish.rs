//! What to do once nothing uses a file, folder or drive any more.
use crate::checks::{real_path, Query, Thing};
use crate::drives;
use crate::lang::f;
use crate::programs::{file_name, wide};
use std::path::Path;
use windows_sys::Win32::UI::Shell::*;

#[derive(Clone, PartialEq, Debug)]
pub enum Then {
    Tell,
    Eject,
    Delete,
    /// Into this folder.
    Move(String),
    Rename(String),
}

impl Then {
    /// What the user reads while it waits.
    pub fn waiting(&self, name: &str) -> String {
        match self {
            Then::Tell => f("Waiting for {0} to be free. You can close this window.", &[name]),
            Then::Eject => f("Waiting for {0} to be free. Then it will be ejected. You can close this window.", &[name]),
            Then::Delete => f("Waiting for {0} to be free. Then it goes to the Recycle Bin. You can close this window.", &[name]),
            Then::Move(to) => f("Waiting for {0} to be free. Then it moves to {1}. You can close this window.", &[name, to]),
            Then::Rename(to) => f("Waiting for {0} to be free. Then it will be renamed to {1}. You can close this window.", &[name, to]),
        }
    }

    /// Where the thing really is, and where it should go, after every link on the way.
    pub fn places(&self, thing: &Thing) -> [Option<String>; 2] {
        let from = if let Query::File(path) | Query::Folder(path) = &thing.query { real_path(path) } else { None };
        [from, if let Then::Move(folder) = self { real_path(folder) } else { None }]
    }

    /// While it waited, another program can have swapped a folder on the way for a link to somewhere else. Then nothing happens.
    pub fn run_there(&self, thing: &Thing, places: &[Option<String>; 2]) -> String {
        if self.places(thing) == *places {
            self.run(thing)
        } else {
            f("{0} is free, but Windows couldn't finish the job. Try it in File Explorer.", &[&thing.title])
        }
    }

    /// Does it, and says how that went.
    pub fn run(&self, thing: &Thing) -> String {
        let name = thing.title.as_str();
        let (Query::File(from) | Query::Folder(from)) = &thing.query else {
            let Some(letter) = thing.drive().filter(|_| *self == Then::Eject) else { return f("{0} is free now.", &[name]) };
            return match drives::eject(letter) {
                Ok(()) => f("{0} is ejected. You can unplug it now.", &[name]),
                Err(problem) => f("{0} couldn't be ejected. {1}", &[name, problem]),
            };
        };
        let (kind, to, done) = match self {
            Then::Tell | Then::Eject => return f("{0} is free now.", &[name]),
            Then::Delete => (FO_DELETE, None, f("{0} is in the Recycle Bin.", &[name])),
            Then::Move(folder) => (FO_MOVE, Some(Path::new(folder).join(file_name(from))), f("{0} is now in {1}.", &[name, folder])),
            Then::Rename(new) => (FO_RENAME, Some(Path::new(from).with_file_name(new)), f("{0} is now called {1}.", &[name, new])),
        };
        let to = to.map(|p| p.to_string_lossy().into_owned());
        // Changing only capitals finds the file itself, and that is fine.
        if to.as_ref().is_some_and(|to| Path::new(to).exists() && !crate::programs::same(to, from)) {
            return f("{0} is free, but something with that name is already there. Nothing was changed.", &[name]);
        }
        if file_operation(kind, from, to.as_deref()) {
            done
        } else {
            f("{0} is free, but Windows couldn't finish the job. Try it in File Explorer.", &[name])
        }
    }
}

pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty() && !name.ends_with(['.', ' ']) && !name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) && !name.contains(char::is_control)
}

/// Never replaces anything, and asks first when a drive has no Recycle Bin.
// shortcut: Windows' own function stops at paths of 260 letters, use IFileOperation if longer ones matter
fn file_operation(kind: u32, from: &str, to: Option<&str>) -> bool {
    let list = |path: &str| wide(&format!("{path}\0")); // it takes a list, which ends with an empty one
    let (source, target) = (list(from), to.map(list));
    let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOCONFIRMMKDIR | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING | FOF_RENAMEONCOLLISION;
    let mut job = SHFILEOPSTRUCTW { wFunc: kind, pFrom: source.as_ptr(), pTo: target.as_ref().map_or(std::ptr::null(), |t| t.as_ptr()), fFlags: flags as u16, ..Default::default() };
    let ok = unsafe { SHFileOperationW(&mut job) } == 0 && job.fAnyOperationsAborted == 0;
    ok && to.map_or(!Path::new(from).exists(), |to| Path::new(to).exists())
}
