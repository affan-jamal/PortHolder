//! The port in the menu bar and its menu.
use crate::look;
use crate::reports::{is_part_of_macos, Row, Section};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, AllocAnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{NSData, NSSize, NSString, NSURL};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

#[derive(Clone)]
enum Act {
    End { row: Row, force: bool },
    Show(String),
    Eject(Row),
    Check,
    Forget,
    AtLogin,
}

struct App {
    icon: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    target: Retained<Target>,
    sections: RefCell<Vec<Section>>,
    /// The file, folder or drive that was asked about.
    asked: RefCell<Option<Section>>,
    /// What each item does; its tag is the place in here. Only emptied when the menu opens, so a click never finds another item's action.
    acts: RefCell<Vec<Act>>,
    red: Cell<bool>,
}
thread_local!(static APP: std::cell::OnceCell<App> = const { std::cell::OnceCell::new() });
static LOOKING: AtomicBool = AtomicBool::new(false);

fn with(what: impl FnOnce(&App, MainThreadMarker)) {
    if let Some(main) = MainThreadMarker::new() {
        APP.with(|app| app.get().map(|app| what(app, main)));
    }
}

/// Does something slow on the side, then hands the answer to the main thread, also while the menu is open.
fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(&App, MainThreadMarker, T) + Send + 'static) {
    std::thread::spawn(move || {
        let answer = work();
        DispatchQueue::main().exec_async(move || with(|app, main| then(app, main, answer)));
    });
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PortHolderTarget"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    unsafe impl NSMenuDelegate for Target {
        #[unsafe(method(menuNeedsUpdate:))]
        fn needs_update(&self, _menu: &NSMenu) {
            with(|app, main| {
                app.acts.borrow_mut().clear();
                app.fill(main);
            });
            // What was found last time shows at once; this puts it right within a moment.
            if !LOOKING.swap(true, SeqCst) {
                aside(look::everything, |app, main, sections| {
                    LOOKING.store(false, SeqCst);
                    app.colour(&sections);
                    if app.sections.replace(sections.clone()) != sections {
                        app.fill(main);
                    }
                });
            }
        }
    }

    impl Target {
        #[unsafe(method(act:))]
        fn act(&self, item: &NSMenuItem) {
            with(|app, main| {
                let act = app.acts.borrow().get(item.tag() as usize).cloned();
                if let Some(act) = act {
                    app.act(act, main);
                }
            });
        }

        #[unsafe(method(open))]
        fn open(&self) {
            // Not inside `with`, because the menu stays open for as long as this runs.
            let button = MainThreadMarker::new().and_then(|main| APP.with(|app| app.get()?.icon.button(main)));
            if let Some(button) = button {
                unsafe { button.performClick(None) };
            }
        }
    }
);

pub fn run(open: bool) {
    let main = MainThreadMarker::new().expect("starts on the main thread");
    let application = NSApplication::sharedApplication(main);
    application.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let target: Retained<Target> = unsafe { msg_send![Target::alloc(main), init] };
    let menu = NSMenu::new(main);
    menu.setAutoenablesItems(false);
    menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
    let icon = NSStatusBar::systemStatusBar().statusItemWithLength(NSSquareStatusItemLength);
    icon.setMenu(Some(&menu));
    let app = App { icon, menu, target, sections: RefCell::default(), asked: RefCell::default(), acts: RefCell::default(), red: Cell::new(true) };
    app.colour(&[]);
    APP.with(|cell| cell.set(app).ok());

    std::thread::spawn(|| {
        let mut before = None;
        loop {
            let now = look::private();
            if before.as_ref() != Some(&now) {
                before = Some(now.clone());
                DispatchQueue::main().exec_async(move || with(|app, _| app.colour(&now)));
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
    if open {
        with(|app, _| app.open_soon(2.0));
    }
    application.run();
}

fn symbol(name: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)
}

/// The app's mark for the menu bar, drawn by store/icons.py. A template: the Mac gives it the colour of the bar.
fn port(filled: bool) -> Option<Retained<NSImage>> {
    let file: &[u8] = if filled { include_bytes!("../bar-on.png") } else { include_bytes!("../bar.png") };
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(file))?;
    image.setSize(NSSize::new(18.0, 18.0));
    image.setTemplate(true);
    Some(image)
}

fn say(text: &str, more: &str, main: MainThreadMarker) -> Retained<NSAlert> {
    let alert = NSAlert::new(main);
    alert.setMessageText(&NSString::from_str(text));
    alert.setInformativeText(&NSString::from_str(more));
    NSApplication::sharedApplication(main).activate();
    alert
}

impl App {
    /// The port is red while the camera or a microphone is on, and names who it is.
    fn colour(&self, sections: &[Section]) {
        let main = MainThreadMarker::from(&*self.menu);
        let live: Vec<&Row> = sections.iter().filter(|s| s.private).flat_map(|s| &s.rows).collect();
        let Some(button) = self.icon.button(main) else { return };
        let words: Vec<String> = live.iter().map(|r| format!("{}: {}", r.name, r.badge)).collect();
        let words = if words.is_empty() { "PortHolder".into() } else { words.join("\n") };
        button.setToolTip(Some(&NSString::from_str(&words)));
        if self.red.replace(!live.is_empty()) != live.is_empty() {
            return;
        }
        let image = port(!live.is_empty());
        if let Some(image) = &image {
            image.setAccessibilityDescription(Some(&NSString::from_str(if live.is_empty() { "PortHolder" } else { "PortHolder The camera or microphone is on" })));
        }
        button.setImage(image.as_deref());
        button.setContentTintColor(if live.is_empty() { None } else { Some(NSColor::systemRedColor()) }.as_deref());
    }

    fn open_soon(&self, seconds: f64) {
        // Later, because the main queue stands still for as long as something that it started keeps the menu open.
        let nothing: Option<&AnyObject> = None;
        let _: () = unsafe { msg_send![&*self.target, performSelector: sel!(open), withObject: nothing, afterDelay: seconds] };
    }

    fn item(&self, menu: &NSMenu, title: &str, act: Option<Act>, main: MainThreadMarker) -> Retained<NSMenuItem> {
        let item = NSMenuItem::new(main);
        item.setTitle(&NSString::from_str(title));
        item.setEnabled(act.is_some());
        if let Some(act) = act {
            let mut acts = self.acts.borrow_mut();
            item.setTag(acts.len() as isize);
            acts.push(act);
            unsafe {
                item.setTarget(Some(&self.target));
                item.setAction(Some(sel!(act:)));
            }
        }
        menu.addItem(&item);
        item
    }

    fn fill(&self, main: MainThreadMarker) {
        let menu = &*self.menu;
        menu.removeAllItems();
        let (asked, sections) = (self.asked.borrow(), self.sections.borrow());
        for section in asked.iter().chain(sections.iter()).filter(|s| !s.rows.is_empty() || !s.empty.is_empty()) {
            menu.addItem(&NSMenuItem::sectionHeaderWithTitle(&NSString::from_str(&section.title), main));
            for row in &section.rows {
                self.row(menu, row, main);
            }
            if section.rows.is_empty() {
                self.item(menu, section.empty, None, main);
            }
        }
        if sections.is_empty() {
            self.item(menu, "Looking…", None, main);
        }
        menu.addItem(&NSMenuItem::separatorItem(main));
        let check = self.item(menu, "Check a File, Folder or Drive…", Some(Act::Check), main);
        check.setKeyEquivalent(&NSString::from_str("o"));
        if let Some(asked) = &*asked {
            self.item(menu, &format!("Forget “{}”", asked.title), Some(Act::Forget), main);
        }
        menu.addItem(&NSMenuItem::separatorItem(main));
        let login = self.item(menu, "Open at Login", Some(Act::AtLogin), main);
        login.setState(if at_login() { NSControlStateValueOn } else { NSControlStateValueOff });
        let quit = NSMenuItem::new(main);
        quit.setTitle(&NSString::from_str("Quit PortHolder"));
        quit.setKeyEquivalent(&NSString::from_str("q"));
        unsafe { quit.setAction(Some(sel!(terminate:))) };
        menu.addItem(&quit);
    }

    /// The program or drive with its icon; the details and what you can do are in its submenu.
    fn row(&self, menu: &NSMenu, row: &Row, main: MainThreadMarker) {
        let item = self.item(menu, &row.name, None, main);
        item.setEnabled(true);
        let image = if row.path.is_empty() { symbol("camera.fill") } else { Some(NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&row.path))) };
        if let Some(image) = image {
            image.setSize(NSSize::new(16.0, 16.0));
            item.setImage(Some(&image));
        }
        if !row.badge.is_empty() {
            item.setBadge(Some(&NSMenuItemBadge::initWithString(NSMenuItemBadge::alloc(), &NSString::from_str(&row.badge))));
        }
        let more = NSMenu::new(main);
        more.setAutoenablesItems(false);
        for fact in &row.facts {
            self.item(&more, fact, None, main);
        }
        if let Some(users) = &row.users {
            for user in users {
                self.row(&more, user, main);
            }
            if users.is_empty() {
                self.item(&more, "None of your programs is using it", None, main);
            }
            more.addItem(&NSMenuItem::separatorItem(main));
            self.item(&more, "Eject", Some(Act::Eject(row.clone())), main);
        } else if !row.path.is_empty() {
            if !row.facts.is_empty() {
                more.addItem(&NSMenuItem::separatorItem(main));
            }
            self.item(&more, "Show in Finder", Some(Act::Show(row.path.clone())), main);
            if is_part_of_macos(&row.path) {
                self.item(&more, "Part of macOS, so it can't be closed from here", None, main);
            } else {
                self.item(&more, &format!("Quit {}…", row.name), Some(Act::End { row: row.clone(), force: false }), main);
                // Takes the place of the one above while Option is held, like in the Dock.
                let force = self.item(&more, &format!("Force Quit {}…", row.name), Some(Act::End { row: row.clone(), force: true }), main);
                force.setKeyEquivalentModifierMask(NSEventModifierFlags::Option);
                force.setAlternate(true);
            }
        }
        item.setSubmenu(Some(&more));
    }

    fn act(&self, act: Act, main: MainThreadMarker) {
        match act {
            Act::End { row, force } => end(&row, force, main),
            Act::Show(path) => {
                NSWorkspace::sharedWorkspace().selectFile_inFileViewerRootedAtPath(Some(&NSString::from_str(&path)), &NSString::from_str(""));
            }
            Act::Eject(row) => {
                let url = NSURL::fileURLWithPath(&NSString::from_str(&row.path));
                if let Err(error) = NSWorkspace::sharedWorkspace().unmountAndEjectDeviceAtURL_error(&url) {
                    let names: Vec<String> = row.users.iter().flatten().map(|u| u.name.clone()).collect();
                    let more = if names.is_empty() { error.localizedDescription().to_string() } else { format!("{}\n\nIn use by: {}", error.localizedDescription(), names.join(", ")) };
                    say(&format!("“{}” wasn't ejected", row.name), &more, main).runModal();
                }
            }
            Act::Check => {
                let panel = NSOpenPanel::openPanel(main);
                panel.setCanChooseDirectories(true);
                panel.setPrompt(Some(&NSString::from_str("Check")));
                panel.setMessage(Some(&NSString::from_str("Choose a file, folder or drive to see what is using it.")));
                NSApplication::sharedApplication(main).activate();
                if panel.runModal() != NSModalResponseOK {
                    return;
                }
                if let Some(path) = panel.URL().and_then(|u| u.path()).map(|p| p.to_string()) {
                    aside(
                        move || look::path(&path),
                        |app, _, answer| {
                            app.asked.replace(Some(answer));
                            app.open_soon(0.0);
                        },
                    );
                }
            }
            Act::Forget => drop(self.asked.take()),
            Act::AtLogin => {
                let service = unsafe { SMAppService::mainAppService() };
                let done = unsafe {
                    if at_login() {
                        service.unregisterAndReturnError()
                    } else {
                        service.registerAndReturnError()
                    }
                };
                if let Err(error) = done {
                    say("That setting couldn't be changed", &error.localizedDescription().to_string(), main).runModal();
                }
            }
        }
    }
}

fn at_login() -> bool {
    unsafe { SMAppService::mainAppService().status() == SMAppServiceStatus::Enabled }
}

/// Asks first, then quits the app the way its own menu would, or ends a program that has no app.
fn end(row: &Row, force: bool, main: MainThreadMarker) {
    let apps: Vec<Retained<NSRunningApplication>> = NSWorkspace::sharedWorkspace().runningApplications().to_vec();
    let same: Vec<_> = apps.into_iter().filter(|a| a.bundleURL().and_then(|u| u.path()).is_some_and(|p| p.to_string() == row.path)).collect();
    // With two copies open, only the one that was listed. A helper is nobody's copy, so then it's all of them.
    let listed = |a: &&Retained<NSRunningApplication>| row.processes.iter().any(|(pid, _)| *pid == a.processIdentifier());
    let exact: Vec<_> = same.iter().filter(listed).cloned().collect();
    let apps = if exact.is_empty() { same } else { exact };

    let more = match (force, apps.is_empty()) {
        (false, false) => "It can ask you to save your work first.",
        (false, true) => "It has no window, so it can't ask you to save. Whatever it is doing stops.",
        (true, _) => "Anything you haven't saved in it is lost.",
    };
    let alert = say(&format!("{} {}?", if force { "Force quit" } else { "Quit" }, row.name), more, main);
    let button = alert.addButtonWithTitle(&NSString::from_str(if force { "Force Quit" } else { "Quit" }));
    button.setHasDestructiveAction(true);
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    if alert.runModal() != NSAlertFirstButtonReturn {
        return;
    }
    let mut done = true;
    for app in &apps {
        done &= if force { app.forceTerminate() } else { app.terminate() };
    }
    if apps.is_empty() {
        for (pid, file) in &row.processes {
            // The number may belong to another program by now.
            if look::file_of(*pid).as_ref() == Some(file) {
                done &= std::process::Command::new("/bin/kill").args([if force { "-KILL" } else { "-TERM" }, &pid.to_string()]).status().is_ok_and(|s| s.success());
            }
        }
    }
    if !done {
        say(&format!("macOS didn't let {} be closed", row.name), "It may belong to another user of this Mac.", main).runModal();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_menu_bar_pictures_load() {
        assert!([false, true].into_iter().all(|filled| super::port(filled).is_some_and(|image| image.isValid())));
    }
}
