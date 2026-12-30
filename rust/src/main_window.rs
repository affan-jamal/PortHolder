//! The window: a box to ask in, a light for each kind of thing, and a line for each one that is in use.
//! Words and shapes are drawn; everything you can press is a real Windows button, so the keyboard and screen readers work.
use crate::checks::{self, Query, Thing, Wire};
use crate::finish::{is_valid_name, Then};
use crate::lang::{f, t};
use crate::overlay::{Curtain, Overlay};
use crate::paint::*;
use crate::programs::*;
use crate::sound::{com, Com, ComThread};
use crate::{drives, later, settings, tray, widget, work, HUB};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::UI::Accessibility::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "PortHolder.Window";
const LIST: &str = "PortHolder.List";
const DIALOG: &str = "PortHolder.Dialog";
/// Time for the next frame of whatever moves.
const FRAME: u32 = WM_APP + 1;
const FORGET: usize = 2;
/// Stands for the program a row is about, next to the numbers of the programs in it.
const SUBJECT: usize = usize::MAX;
const NAME: &str = "PortHolder";
/// Seconds the glass takes to get to another tab.
const SLIDE: f32 = 0.26;
/// Seconds after which a third of the way is left when the wheel scrolls, and one turn of the arrows on "Check again".
const GLIDE: f32 = 0.055;
const TURN: f32 = 0.6;
/// Height of the bar at the top of the window.
const TITLE: f32 = 36.0;
const GEAR: char = '\u{E713}';
const BACK: char = '\u{E72B}';
/// The first tab, next to the kinds below.
const EVERY: usize = 8;
const EVERY_GLYPH: char = '\u{E71D}';

/// The tabs at the top, in the order of the list below them: an icon, a name and a colour.
fn kinds() -> [(char, &'static str, Wire); 8] {
    [
        ('\u{E722}', t("Camera"), Wire::Privacy),
        ('\u{E720}', t("Microphone"), Wire::Privacy),
        ('\u{E7F4}', t("Screen"), Wire::Privacy),
        ('\u{E81D}', t("Location"), Wire::Privacy),
        ('\u{E767}', t("Sound"), Wire::Power),
        ('\u{E708}', t("Sleep"), Wire::Power),
        (checks::DRIVE, t("Drives"), Wire::Files),
        (checks::PORT, t("Ports"), Wire::Ports),
    ]
}

/// Which of those lights a thing belongs to. What only a question brings up has none.
fn kind(thing: &Thing) -> usize {
    match thing.query {
        Query::Camera => 0,
        Query::Microphone => 1,
        Query::Screen => 2,
        Query::Location => 3,
        Query::Sound => 4,
        Query::Sleep => 5,
        Query::Drive(_) => 6,
        Query::Ports(_) => 7,
        _ => usize::MAX,
    }
}

/// What a button does. The first number is the row, the second the program in it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Mark,
    PickFile,
    PickFolder,
    /// Opens the settings, or goes back.
    Settings,
    /// One of the looks, and one of the ways to see at a glance.
    Theme(i32),
    Glance(i32),
    InMenu,
    WithWindows,
    Refresh,
    /// A tab: shows only one kind of thing, or EVERY.
    Kind(usize),
    /// Back from an answer to the whole list.
    All,
    Minimize,
    Shut,
    Notice,
    Details(u32, usize),
    Close(u32, usize),
    Mute(u32, usize),
    /// Close it, and whether by force.
    Yes(u32, usize, bool),
    /// Leaves everything as it is, and closes the question.
    Keep(u32, usize),
    Quit,
    Admin(u32, usize),
    Eject(u32),
    Wait(u32),
    /// Asks what should happen to a file once it is free.
    Later(u32),
    /// Asks once more before deleting, then does it.
    AskDelete(u32),
    Delete(u32),
    Move(u32),
    AskName(u32),
    /// The box for a new name, and the button next to it.
    NewName(u32),
    Rename(u32),
    /// Gives up what it waits for now, for the job that was just asked.
    Instead(u32),
    /// On the first page: what to switch on, and leaving it.
    Option(usize),
    Start,
    /// Not a button: a line of the details, as text that can be selected and copied.
    Fact(u32, usize, usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    List,
    Welcome,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// Filled: the one thing most people come for.
    Strong,
    /// Filled red: something can be lost.
    Danger,
    /// Glass in the colour of what it does.
    Tint(Tone),
    /// Clear glass: useful, and changes nothing by itself.
    Plain,
    Arrow(bool),
    Mark,
    Words,
    Field,
    Check(bool),
    /// A tab: which kind, whether it is in use, whether it is the one that shows, and whether only administrators can tell.
    Light(usize, bool, bool, bool),
    /// In the corner of the window.
    Corner(char),
    /// One of a few, side by side.
    Choice(bool),
    Switch(bool),
    /// One of a few things that can happen, under each other.
    Pick(char),
}
impl Look {
    fn font(self) -> Font {
        if matches!(self, Look::Strong | Look::Danger | Look::Tint(_)) {
            Font::Strong
        } else {
            Font::Body
        }
    }
}

/// The picture in front of the words on a button.
fn mark(act: Act) -> Option<char> {
    Some(match act {
        Act::Refresh => '\u{E72C}',
        Act::All => BACK,
        Act::PickFile => '\u{E8A5}',
        Act::PickFolder => '\u{E8B7}',
        Act::Wait(_) => '\u{EA8F}',
        Act::Later(_) => '\u{E70F}',
        Act::Eject(_) => '\u{F847}',
        Act::Admin(..) => '\u{E7EF}',
        _ => return None,
    })
}

/// Which window a button is in.
#[derive(Clone, Copy, PartialEq)]
enum Home {
    Window,
    List,
    Dialog,
}

/// A button as the layout wants it. Place is inside its parent, before scrolling.
#[derive(Clone)]
struct Wanted {
    act: Act,
    /// What a screen reader says; the label is what is drawn.
    name: String,
    label: String,
    look: Look,
    place: RECT,
    home: Home,
}

struct Control {
    window: HWND,
    is: Wanted,
}

enum Item {
    Words {
        place: RECT,
        font: Font,
        colour: u32,
        text: String,
        flags: u32,
    },
    Picture {
        x: i32,
        y: i32,
        size: i32,
        path: String,
    },
    /// Behind a box to type in.
    Field {
        place: RECT,
    },
    /// A pane of glass.
    Pane {
        place: RECT,
    },
    /// A plain surface behind words.
    Surface {
        place: RECT,
        colour: u32,
        round: f32,
    },
}

/// A question, in a window of its own on top of this one. The list stays where it is.
#[derive(Clone, Default)]
struct Prompt {
    /// What is about to happen, in a few words.
    title: String,
    /// Why it matters: what is cut off or lost.
    text: String,
    buttons: Vec<(Act, &'static str)>,
    /// How the first button looks.
    first: Option<Look>,
    /// A name to change.
    field: Option<String>,
    /// What was wrong with that name.
    problem: &'static str,
}

struct Dialog {
    window: HWND,
    /// Lies over everything behind the question, and shows it blurred.
    veil: HWND,
    behind: Picture,
    born: Instant,
    row: u32,
    holder: usize,
    prompt: Prompt,
    items: Vec<Item>,
}

impl Dialog {
    /// Fades in. Returns whether it is still on its way.
    fn appear(&self) -> bool {
        let share = (self.born.elapsed().as_secs_f32() / 0.14).min(1.0);
        for window in [self.veil, self.window] {
            unsafe { SetLayeredWindowAttributes(window, 0, (ease(share) * 255.0) as u8, LWA_ALPHA) };
        }
        share < 1.0
    }
}

struct Row {
    id: u32,
    thing: Thing,
    asked: bool,
    open: Vec<bool>,
    born: Instant,
    /// Which cable is being pulled out (SUBJECT for all), and since when.
    pulled: Option<(usize, Instant)>,
    place: RECT,
    cable: RECT,
    /// How far below its top the socket is.
    middle: i32,
    ends: Vec<i32>,
    items: Vec<Item>,
}

#[derive(Clone)]
enum OnNotice {
    Hide,
    StopWaiting,
    OpenAgain(String),
}

struct Notice {
    text: String,
    label: &'static str,
    act: OnNotice,
}

pub struct MainWindow {
    window: HWND,
    list: HWND,
    question: HWND,
    status: HWND,
    notice_text: HWND,
    /// Never shown, see `height_in_box`.
    ruler: HWND,
    scale: Cell<f32>,
    fonts: RefCell<Rc<Fonts>>,
    /// The colour of a well, for the boxes in it.
    well: Cell<HBRUSH>,
    page: Cell<Page>,
    /// What is ticked on the first page.
    options: Cell<[bool; 2]>,
    /// The outcome of the last check, to go back to after a question.
    said: RefCell<String>,
    /// What is in the list but in no row: the first page, or the names of the sections.
    loose: RefCell<Vec<Item>>,
    /// What it waits for, and the job that wants to take its place.
    awaited: RefCell<String>,
    instead: RefCell<Option<Then>>,
    rows: RefCell<Vec<Row>>,
    controls: RefCell<Vec<Control>>,
    /// Buttons of rows that another tab hides. Making them again each time would hold up the switch.
    parked: RefCell<Vec<Control>>,
    /// The only kind that is shown, if one was picked.
    only: Cell<Option<usize>>,
    /// Where the question's box, the notice and the tabs are drawn.
    frame: Cell<[RECT; 3]>,
    /// The glass behind the tab that shows: where it slides from and to, and since when.
    slide: Cell<Option<(i32, RECT, Instant)>>,
    /// Where that glass was drawn last.
    tab: Cell<RECT>,
    curtain: RefCell<Option<Curtain>>,
    /// What each window drew last, and where. The buttons on it are drawn right after and start from it.
    drawn: RefCell<[Option<(RECT, Picture)>; 3]>,
    /// Buttons are drawn on this before they show, one after the other.
    scratch: RefCell<Option<Picture>>,
    /// The list's top left corner in the window, and how far down the light reaches.
    corner: Cell<POINT>,
    deep: Cell<i32>,
    height: Cell<i32>,
    scroll: Cell<i32>,
    scrolling: Cell<Option<(i32, i32)>>,
    /// The wheel's way: where the list is, where it is going, and when it last moved.
    glide: Cell<Option<(f32, i32, Instant)>>,
    /// The arrows on "Check again": turning since when, and for how many seconds.
    spin: Cell<Option<(Instant, f32)>>,
    /// Whether frames are being asked for.
    moving: Cell<bool>,
    /// Goes up with each check, so a slow old answer never replaces a newer one.
    latest: Cell<u32>,
    checking: Cell<bool>,
    /// Buttons are being moved around. Windows can ask for a new layout in the middle of that, which then comes right after.
    arranging: Cell<bool>,
    again: Cell<bool>,
    dialog: RefCell<Option<Dialog>>,
    /// A check that had to wait until the question was answered.
    missed: Cell<bool>,
    /// Says what the buttons without words do.
    tips: HWND,
    next_row: Cell<u32>,
    request: RefCell<String>,
    /// The program the port icon was dropped on. Its name alone could mean another copy.
    chosen: RefCell<Option<Program>>,
    notice: RefCell<Option<Notice>>,
    hot: Cell<HWND>,
    over: Cell<u32>,
    keyboard: Cell<bool>,
    moves: bool,
    shake: Cell<Instant>,
    grabbed: Cell<Option<POINT>>,
    overlay: RefCell<Option<Overlay>>,
    _drawing: Drawing,
}

thread_local!(static MAIN: RefCell<Option<Rc<MainWindow>>> = const { RefCell::new(None) });

/// Which "tell me when it's free" is still wanted. 0 is none.
static AWAITED: AtomicU32 = AtomicU32::new(0);

/// Goes up when movement starts and stops, and whether a frame was asked for that isn't drawn yet.
static MOTION: AtomicU32 = AtomicU32::new(0);
static ASKED: AtomicBool = AtomicBool::new(false);

pub fn register(class: &str, proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT) {
    unsafe {
        let name = wide(class);
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), if class == widget::CLASS { IDC_HAND } else { IDC_ARROW }),
            hIcon: tray::load_icon(SM_CXICON),
            hIconSm: tray::load_icon(SM_CXSMICON),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        RegisterClassExW(&class);
    }
}

pub fn create(class: &str, title: &str, style: u32, extended: u32, parent: HWND) -> HWND {
    if class == widget::CLASS {
        register(class, widget::proc); // does nothing the second time
    }
    unsafe { CreateWindowExW(extended, wide(class).as_ptr(), wide(title).as_ptr(), style, 0, 0, 10, 10, parent, null_mut(), GetModuleHandleW(null()), null()) }
}

/// Opens the window, or brings it to the front.
pub fn show(question: &str) {
    let window = MainWindow::current().unwrap_or_else(MainWindow::open);
    unsafe {
        let was_open = IsWindowVisible(window.window) != 0;
        if !was_open || !question.is_empty() {
            window.page.set(if question.is_empty() && !alone() && settings::get("Welcomed").is_none() { Page::Welcome } else { Page::List });
            window.layout();
        }
        if !question.is_empty() {
            window.dismiss();
        }
        ShowWindow(window.window, if IsIconic(window.window) != 0 { SW_RESTORE } else { SW_SHOW });
        if window.dialog.borrow().is_some() {
            SetForegroundWindow(window.front());
            return;
        }
        SetForegroundWindow(window.window);
        window.focus();
        if !question.is_empty() {
            window.ask(question);
        } else if !was_open {
            window.check();
        }
    }
}

/// Another program sent this, and this window has more rights than most. So it is only filled in, and nothing looks at it until the user presses Enter.
fn propose(question: &str) {
    show("");
    let Some(window) = MainWindow::current().filter(|w| !question.is_empty() && w.dialog.borrow().is_none()) else { return };
    if window.page.get() == Page::Settings {
        window.act(Act::Settings);
    }
    set_text(window.question, question);
    unsafe { SetFocus(window.question) };
}

/// Runs on the windows' thread, if the window is still there.
fn with(job: impl FnOnce(&MainWindow) + Send + 'static) {
    later(move || {
        if let Some(window) = MainWindow::current() {
            job(&window);
        }
    });
}

fn set_text(window: HWND, text: &str) {
    unsafe { SetWindowTextW(window, wide(text).as_ptr()) };
}

fn get_text(window: HWND) -> String {
    let mut text = vec![0u16; unsafe { GetWindowTextLengthW(window) } as usize + 1];
    unsafe { GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32) };
    narrow(&text)
}

fn rect(left: i32, top: i32, width: i32, height: i32) -> RECT {
    RECT { left, top, right: left + width, bottom: top + height }
}

/// Fast at first, then slower and slower.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(4)
}

fn low_high(l: LPARAM) -> POINT {
    POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 }
}

// ---- Program icons ----

static ICONS: Mutex<Option<HashMap<(String, i32), isize>>> = Mutex::new(None);

/// Painting only uses icons that are ready, because reading one can make Windows run other messages in between.
pub fn ready_icon(path: &str, size: i32) -> HICON {
    ICONS.lock().unwrap().as_ref().and_then(|icons| icons.get(&(path.to_string(), size)).copied()).unwrap_or(0) as HICON
}

/// For the background thread: reads a program's icon, once.
pub fn read_icon(path: &str, size: i32) {
    if !ready_icon(path, size).is_null() {
        return;
    }
    let mut icon = null_mut();
    unsafe { PrivateExtractIconsW(wide_path(path).as_ptr(), 0, size, size, &mut icon, null_mut(), 1, 0) };
    if icon.is_null() {
        // No icon of its own: the one Explorer shows for it.
        let mut info = SHFILEINFOW::default();
        unsafe { SHGetFileInfoW(wide(path).as_ptr(), 0, &mut info, size_of::<SHFILEINFOW>() as u32, SHGFI_ICON) };
        icon = info.hIcon;
    }
    if let Some(old) = ICONS.lock().unwrap().get_or_insert_default().insert((path.to_string(), size), icon as isize) {
        unsafe { DestroyIcon(old as HICON) }; // two checks read it at the same time
    }
}

/// This one function takes exactly 260 letters.
fn wide_path(path: &str) -> [u16; 260] {
    let mut room = [0; 260];
    for (to, from) in room[..259].iter_mut().zip(path.encode_utf16()) {
        *to = from;
    }
    room
}

fn free_icons() {
    if widget::wanted() != widget::OFF {
        return; // it shows them too
    }
    for icon in ICONS.lock().unwrap().take().unwrap_or_default().into_values() {
        unsafe { DestroyIcon(icon as HICON) };
    }
}

impl MainWindow {
    pub fn current() -> Option<Rc<MainWindow>> {
        MAIN.with_borrow(|m| m.clone())
    }

    fn open() -> Rc<MainWindow> {
        register(CLASS, main_proc);
        register(LIST, list_proc);
        register(DIALOG, dialog_proc);
        unsafe {
            let window = create(CLASS, NAME, WS_OVERLAPPEDWINDOW & !WS_MAXIMIZEBOX | WS_CLIPCHILDREN, WS_EX_ACCEPTFILES, null_mut());
            let mut mouse = POINT::default();
            GetCursorPos(&mut mouse);
            let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(MonitorFromPoint(mouse, MONITOR_DEFAULTTOPRIMARY), &mut monitor);
            let area = monitor.rcWork;
            SetWindowPos(window, null_mut(), area.left, area.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            let scale = scale_of(window); // of the screen it is on now
            let (width, height) = (((760.0 * scale) as i32).min(area.right - area.left), ((680.0 * scale) as i32).min(area.bottom - area.top));
            SetWindowPos(window, null_mut(), (area.left + area.right - width) / 2, (area.top + area.bottom - height) / 2, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
            colour_title_bar(window);
            // The tray copy brings an administrator's window back to the front this way.
            if alone() {
                ChangeWindowMessageFilterEx(window, WM_COPYDATA, MSGFLT_ALLOW, null_mut());
            }
            const NO_PREFIX: u32 = 0x80; // show & as it is
            const DRAWN_BY_US: u32 = 0xD;
            let words = WS_CHILD | WS_VISIBLE | NO_PREFIX;
            let main = Rc::new(MainWindow {
                window,
                question: create("EDIT", "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32, 0, window),
                status: create("STATIC", "", words | DRAWN_BY_US, 0, window),
                notice_text: create("STATIC", "", words | DRAWN_BY_US, 0, window),
                ruler: create("EDIT", "", WS_CHILD | (ES_READONLY | ES_MULTILINE) as u32, 0, window),
                list: create(LIST, "", WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN, WS_EX_CONTROLPARENT, window),
                scale: Cell::new(scale),
                fonts: RefCell::new(Rc::new(Fonts::new(scale))),
                well: Cell::new(well()),
                page: Cell::new(Page::List),
                options: Default::default(),
                said: Default::default(),
                loose: Default::default(),
                awaited: Default::default(),
                instead: Default::default(),
                rows: Default::default(),
                controls: Default::default(),
                parked: Default::default(),
                only: Default::default(),
                frame: Default::default(),
                slide: Default::default(),
                tab: Default::default(),
                curtain: Default::default(),
                drawn: Default::default(),
                scratch: Default::default(),
                corner: Default::default(),
                deep: Cell::new(0),
                height: Cell::new(0),
                scroll: Cell::new(0),
                scrolling: Cell::new(None),
                glide: Cell::new(None),
                spin: Cell::new(None),
                moving: Cell::new(false),
                latest: Cell::new(0),
                checking: Cell::new(false),
                arranging: Cell::new(false),
                again: Cell::new(false),
                dialog: Default::default(),
                missed: Cell::new(false),
                tips: CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, null(), WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, 0, 0, 0, 0, window, null_mut(), GetModuleHandleW(null()), null()),
                next_row: Cell::new(1),
                request: Default::default(),
                chosen: Default::default(),
                notice: Default::default(),
                hot: Cell::new(null_mut()),
                over: Cell::new(0),
                keyboard: Cell::new(false),
                moves: moves(),
                shake: Cell::new(Instant::now() + Duration::from_millis(700)),
                grabbed: Cell::new(None),
                overlay: Default::default(),
                _drawing: Drawing::start(),
            });
            let old = SetWindowLongPtrW(main.question, GWLP_WNDPROC, question_proc as *const () as isize);
            OLD_QUESTION.set(old);
            main.use_fonts();
            main.colour_tips();
            name_for_screen_readers(main.question, t("File, folder, port or program to check"));
            MAIN.set(Some(main.clone()));
            SetWindowPos(window, null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); // now it takes the title bar away
            main.layout();
            main.animate();
            main
        }
    }

    fn s(&self, size: f32) -> i32 {
        (size * self.scale.get()).round() as i32
    }

    /// After Windows switched between light and dark.
    pub fn recolour(&self) {
        unsafe { DeleteObject(self.well.replace(well())) };
        colour_title_bar(self.window);
        self.colour_tips();
        self.layout();
    }

    fn use_fonts(&self) {
        let fonts = self.fonts.borrow();
        for (window, font) in [(self.question, Font::Ask), (self.status, Font::Head), (self.notice_text, Font::Body)] {
            unsafe { SendMessageW(window, WM_SETFONT, fonts.get(font) as WPARAM, 1) };
        }
    }

    // ---- Layout ----

    /// Works out where everything goes, then adds, moves and removes buttons to match.
    pub fn layout(&self) {
        if self.arranging.get() {
            return self.again.set(true);
        }
        self.forget();
        let fonts = self.fonts.borrow().clone();
        let s = |size: f32| self.s(size);
        let mut client = RECT::default();
        unsafe { GetClientRect(self.window, &mut client) };
        if client.right == 0 {
            return; // minimised
        }
        let page = self.page.get();
        for window in [self.question, self.status, self.notice_text] {
            unsafe { ShowWindow(window, if page != Page::List { SW_HIDE } else { SW_SHOWNA }) };
        }
        match page {
            Page::List => {}
            Page::Welcome => return self.layout_welcome(&fonts, client),
            Page::Settings => return self.layout_settings(&fonts, client),
        }
        let mut wanted: Vec<Wanted> = vec![];
        let left = s(20.0);
        let right = client.right - left;
        let tall = s(32.0);
        let wide_as = |act: Act, look: Look, label: &str| self.wide_as(&fonts, act, look, label);
        let button = |act: Act, name: &str, look: Look, x: i32, y: i32, width: i32| Wanted { act, name: name.into(), label: name.into(), look, place: rect(x, y, width, tall), home: Home::Window };

        // From top to bottom in the order people need it: the question, the lights, the answer, the details.
        let ask = rect(left, s(TITLE + 4.0), right - left, s(48.0));
        let inside = ask.top + s(8.0);
        wanted.push(button(Act::Mark, t("Drag onto a window, or press to type a program's name"), Look::Mark, left + s(8.0), inside, s(36.0)));
        let folder = wide_as(Act::PickFolder, Look::Plain, t("Folder"));
        let folder = button(Act::PickFolder, t("Folder"), Look::Plain, right - s(8.0) - folder, inside, folder);
        let file = wide_as(Act::PickFile, Look::Plain, t("File"));
        let file = button(Act::PickFile, t("File"), Look::Plain, folder.place.left - s(6.0) - file, inside, file);
        let line = text_size(&fonts, Font::Ask, "Ag", 999).cy;
        let question = rect(left + s(54.0), (ask.top + ask.bottom - line) / 2, file.place.left - left - s(62.0), line);
        wanted.extend([file, folder]);

        let mut y = ask.bottom;
        let mut notice = RECT::default();
        let mut notice_text = RECT::default();
        if let Some(what) = &*self.notice.borrow() {
            let width = wide_as(Act::Notice, Look::Plain, what.label);
            let room = right - left - width - s(34.0);
            let high = text_size(&fonts, Font::Body, &what.text, room).cy;
            notice = rect(left, y + s(8.0), right - left, (high + s(20.0)).max(s(48.0)));
            y = notice.bottom;
            notice_text = rect(left + s(14.0), (notice.top + notice.bottom - high) / 2, room, high);
            wanted.push(button(Act::Notice, what.label, Look::Plain, right - s(8.0) - width, (notice.top + notice.bottom - tall) / 2, width));
        }
        // An answer stands alone, without the rest of the PC around it.
        let answered = self.rows.borrow().iter().any(|r| r.asked);
        let mut lights = RECT::default();
        if !answered {
            lights = rect(left, y + s(8.0), right - left, s(76.0));
            y = lights.bottom;
            let rows = self.rows.borrow();
            let each = (lights.right - lights.left - s(8.0)) as f32 / (EVERY + 1) as f32;
            for (at, i) in [EVERY].into_iter().chain(0..EVERY).enumerate() {
                let things: Vec<&Thing> = rows.iter().map(|r| &r.thing).filter(|t| kind(t) == i).collect();
                let who: Vec<&str> = things.iter().flat_map(|t| &t.holders).map(|h| h.name.as_str()).collect();
                let idle = things.first().map_or(t("Not in use"), |t| &t.free);
                let (label, name) = match kinds().get(i) {
                    Some((_, label, _)) => (*label, format!("{label}: {}", if who.is_empty() { idle.to_string() } else { who.join(", ") })),
                    None => (t("All"), t("Show everything").to_string()),
                };
                let chosen = self.only.get().unwrap_or(EVERY) == i;
                // Only for sleep (5) is there no answer at all without an administrator.
                let look = Look::Light(i, !who.is_empty(), chosen, who.is_empty() && i == 5 && things.iter().any(|t| t.needs_admin));
                let x = lights.left + s(4.0) + (each * at as f32) as i32;
                let place = RECT { left: x + s(1.0), top: lights.top + s(4.0), right: lights.left + s(4.0) + (each * (at + 1) as f32) as i32 - s(1.0), bottom: lights.bottom - s(4.0) };
                if chosen {
                    self.slide_to(place);
                }
                wanted.push(Wanted { act: Act::Kind(i), name, label: label.into(), look, place, home: Home::Window });
            }
        } else {
            self.slide.set(None);
        }
        let mut edge = right;
        let mut tools = vec![(Act::Refresh, t("Check again"))];
        if answered || !self.request.borrow().is_empty() {
            tools.push((Act::All, t("Show everything")));
        }
        let mut buttons = vec![];
        for (act, label) in tools {
            let width = wide_as(act, Look::Plain, label);
            buttons.push(button(act, label, Look::Plain, edge - width, y + s(14.0), width));
            edge -= width + s(8.0);
        }
        wanted.extend(buttons.into_iter().rev()); // Tab goes from left to right
        let room = edge - left - s(12.0);
        let high = text_size(&fonts, Font::Head, &get_text(self.status), room).cy;
        let first_line = text_size(&fonts, Font::Head, "Ag", 999).cy;
        let status = rect(left, y + s(14.0) + (tall - first_line) / 2, room, high.max(first_line));
        let below = (y + s(14.0) + tall).max(status.bottom);

        self.corners(&mut wanted, client);
        let list = RECT { left, top: below + s(8.0), right: right + s(12.0), bottom: client.bottom - s(4.0) };

        self.height.set(self.layout_rows(&fonts, right - left, &mut wanted));
        self.frame.set([ask, notice, lights]);
        self.tab.set(self.slid());
        self.corner.set(POINT { x: list.left, y: list.top });
        self.deep.set(list.top);
        unsafe {
            for (window, place) in [(self.question, question), (self.status, status), (self.notice_text, notice_text), (self.list, list)] {
                MoveWindow(window, place.left, place.top, place.right - place.left, (place.bottom - place.top).max(0), 0);
            }
            self.scroll.set(self.scroll.get().clamp(0, self.most_scroll()));
            self.arrange(wanted);
            RedrawWindow(self.window, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
        }
    }

    /// How wide a button has to be for what is on it.
    fn wide_as(&self, fonts: &Fonts, act: Act, look: Look, label: &str) -> i32 {
        text_size(fonts, look.font(), label, 9999).cx + self.s(if mark(act).is_some() { 46.0 } else { 26.0 })
    }

    /// Where the glass behind the chosen tab goes next.
    fn slide_to(&self, place: RECT) {
        match self.slide.get() {
            Some((_, to, _)) if to.left == place.left && to.right == place.right => self.slide.set(self.slide.get().map(|(from, _, since)| (from, place, since))),
            Some((_, to, _)) if self.moves && to.top == place.top => self.slide.set(Some((self.slid().left, place, Instant::now()))),
            _ => self.slide.set(Some((place.left, place, Instant::now()))),
        }
    }

    /// Where it is now.
    fn slid(&self) -> RECT {
        let Some((from, to, since)) = self.slide.get() else { return RECT::default() };
        let left = from + ((to.left - from) as f32 * ease(since.elapsed().as_secs_f32() / SLIDE)).round() as i32;
        RECT { left, right: left + to.right - to.left, ..to }
    }

    /// The two buttons that the title bar would have, and the way to the settings.
    fn corners(&self, wanted: &mut Vec<Wanted>, client: RECT) {
        let (wide, high) = (self.s(46.0), self.s(32.0));
        let mut buttons = vec![(Act::Shut, t("Close window"), '\u{E8BB}'), (Act::Minimize, t("Minimize"), '\u{E921}')];
        if self.page.get() == Page::List {
            buttons.push((Act::Settings, t("Settings"), GEAR));
        }
        for (i, (act, name, glyph)) in buttons.into_iter().enumerate() {
            wanted.push(Wanted { act, name: name.into(), label: String::new(), look: Look::Corner(glyph), place: rect(client.right - wide * (i as i32 + 1), 0, wide, high), home: Home::Window });
        }
    }

    /// The first page: what the app does, what it doesn't, and two things to switch on.
    fn layout_welcome(&self, fonts: &Fonts, client: RECT) {
        let s = |size: f32| self.s(size);
        let left = s(22.0).max((client.right - s(540.0)) / 2);
        let width = client.right - left * 2;
        let (mut items, mut wanted, mut y) = (vec![], vec![], s(140.0));
        let mut words = |font: Font, colour: u32, text: &str, x: i32, gap: f32| {
            let high = text_size(fonts, font, text, width - x).cy;
            items.push(Item::Words { place: rect(left + x, y, width - x, high), font, colour, text: text.into(), flags: DT_WORDBREAK });
            y += high + s(gap);
            rect(left, y - high - s(gap), s(24.0), high)
        };
        words(Font::Title, theme().text, NAME, 0, 6.0);
        words(Font::Body, theme().text, t("Windows says a file is in use, but not by which program. This app tells you, and lets you close it."), 0, 18.0);
        let mut icons = vec![];
        for (icon, text) in [
            ('\u{E72E}', t("It works only on this PC. It never goes online and keeps no history.")),
            ('\u{E721}', t("It checks when you ask it to, not all the time.")),
            ('\u{E73E}', t("It never closes anything without asking you first.")),
        ] {
            icons.push((icon, words(Font::Body, theme().quiet, text, s(32.0), 10.0)));
        }
        for (icon, place) in icons {
            items.push(Item::Words { place, font: Font::Icon, colour: theme().quiet, text: icon.into(), flags: DT_SINGLELINE | DT_CENTER | DT_VCENTER });
        }
        y += s(10.0);
        for (i, label) in [t("Add \u{201C}What's using this?\u{201D} to the right-click menu"), t("Start with Windows, so Win + Alt + U always works")].into_iter().enumerate() {
            let on = self.options.get()[i];
            let name = if on { f("{0}: on", &[label]) } else { f("{0}: off", &[label]) };
            let high = text_size(fonts, Font::Body, label, width - s(32.0)).cy + s(12.0);
            wanted.push(Wanted { act: Act::Option(i), name, label: label.into(), look: Look::Check(on), place: rect(left - s(4.0), y, width + s(4.0), high), home: Home::List });
            y += high + s(2.0);
        }
        let start = t("Get started");
        wanted.push(Wanted {
            act: Act::Start,
            name: start.into(),
            label: start.into(),
            look: Look::Strong,
            place: rect(left, y + s(14.0), text_size(fonts, Font::Strong, start, 9999).cx + s(44.0), s(38.0)),
            home: Home::List,
        });
        set_text(self.list, &items.iter().filter_map(|i| if let Item::Words { text, font: Font::Title | Font::Body, .. } = i { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join(" "));
        self.fill_page(items, wanted, client, y + s(72.0));
    }

    /// Puts a whole page where the list normally is.
    fn fill_page(&self, items: Vec<Item>, mut wanted: Vec<Wanted>, client: RECT, height: i32) {
        self.loose.replace(items);
        for row in self.rows.borrow_mut().iter_mut() {
            (row.place, row.cable) = Default::default(); // they stay for when the list comes back
            row.items.clear();
        }
        self.frame.take();
        self.slide.set(None);
        self.height.set(height);
        self.corners(&mut wanted, client);
        let top = self.s(TITLE);
        self.corner.set(POINT { x: 0, y: top });
        self.deep.set(self.s(300.0));
        unsafe {
            MoveWindow(self.list, 0, top, client.right, client.bottom - top, 0);
            self.scroll.set(self.scroll.get().clamp(0, self.most_scroll()));
            self.arrange(wanted);
            RedrawWindow(self.window, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
        }
    }

    /// Each setting on a sheet of its own: an icon, what it is, why you would want it, and the choice on the right.
    fn layout_settings(&self, fonts: &Fonts, client: RECT) {
        let s = |size: f32| self.s(size);
        let (left, right) = (s(20.0), client.right - s(20.0));
        let (mut items, mut wanted, mut y) = (vec![], vec![], s(8.0));
        let back = t("Back");
        wanted.push(Wanted { act: Act::Settings, name: back.into(), label: String::new(), look: Look::Corner(BACK), place: rect(left - s(8.0), y, s(36.0), s(32.0)), home: Home::List });
        items.push(Item::Words { place: rect(left + s(36.0), y, right - left - s(36.0), s(32.0)), font: Font::Head, colour: theme().text, text: t("Settings").into(), flags: DT_SINGLELINE | DT_VCENTER });
        y += s(44.0);

        let choices = |of: &[(Act, &'static str)], chosen: usize| of.iter().enumerate().map(|(i, &(act, label))| (act, label, Look::Choice(i == chosen))).collect::<Vec<_>>();
        let look = settings::get("Theme").unwrap_or(0);
        let mut all = vec![('\u{E790}', t("Light or dark"), String::new(), choices(&[(Act::Theme(0), t("Same as Windows")), (Act::Theme(1), t("Light")), (Act::Theme(2), t("Dark"))], look as usize))];
        if !alone() {
            let glances = [(Act::Glance(widget::DESKTOP), t("On the desktop")), (Act::Glance(widget::TRAY), t("In the taskbar")), (Act::Glance(widget::OFF), t("Off"))];
            let chosen = [widget::DESKTOP, widget::TRAY, widget::OFF].iter().position(|&g| g == widget::wanted()).unwrap_or(2);
            all.push((
                '\u{E890}',
                t("See what's in use at a glance"),
                if widget::wanted() == widget::TRAY && settings::icon_in_sight() == Some(false) {
                    t("Windows hides the icon. Click ^ next to the clock, then drag the port icon onto the taskbar.").into()
                } else {
                    t("A small bar on the desktop, or an icon next to the clock. The icon gets a red dot while your camera, microphone, location or screen is in use.").into()
                },
                choices(&glances, chosen),
            ));
        }
        let mut how = t("Adds \u{201C}What's using this?\u{201D} to files, folders and drives.").to_string();
        if !crate::store::packaged() {
            how += &format!(" {}", t("On Windows 11 it is under \u{201C}Show more options\u{201D}."));
        }
        all.push(('\u{E7C9}', t("Right-click menu"), how, vec![(Act::InMenu, t("Right-click menu"), Look::Switch(settings::in_right_click_menu()))]));
        all.push(('\u{E7E8}', t("Start with Windows"), t("Win + Alt + U then works as soon as you sign in.").into(), vec![(Act::WithWindows, t("Start with Windows"), Look::Switch(settings::starts_with_windows()))]));
        // Choices stand under each other, so they share their columns, and all of them end at the same edge as the switches.
        let columns: Vec<i32> = (0..3).map(|i| all.iter().filter(|a| a.3.len() > 1).map(|a| text_size(fonts, Font::Body, a.3[i].1, 9999).cx).max().unwrap_or(0) + s(24.0)).collect();
        for (glyph, title, why, controls) in all {
            let choice = controls.len() > 1;
            let group = if choice { columns.iter().sum::<i32>() + s(6.0) } else { s(40.0) };
            let x = left + s(50.0);
            // Next to the words when that leaves them enough room, otherwise below.
            let beside = right - s(14.0) - group - x > s(260.0) || !choice;
            let room = if beside { right - s(30.0) - group - x } else { right - s(14.0) - x };
            let mut words = vec![];
            let mut high = 0;
            for (font, colour, text) in [(Font::Strong, theme().text, title), (Font::Body, theme().quiet, &why[..])] {
                if !text.is_empty() {
                    let tall = text_size(fonts, font, text, room).cy;
                    words.push((high, tall, font, colour, text.to_string()));
                    high += tall + s(2.0);
                }
            }
            high -= s(2.0);
            let block = high.max(if beside { s(34.0) } else { 0 });
            let all = block + if beside { 0 } else { s(44.0) } + s(28.0);
            items.push(Item::Pane { place: rect(left, y, right - left, all) });
            items.push(Item::Words { place: rect(left + s(12.0), y + s(14.0), s(26.0), block.min(s(34.0))), font: Font::Icon, colour: theme().quiet, text: glyph.into(), flags: DT_SINGLELINE | DT_CENTER | DT_VCENTER });
            for (down, tall, font, colour, text) in words {
                items.push(Item::Words { place: rect(x, y + s(14.0) + (block - high) / 2 + down, room, tall), font, colour, text, flags: DT_WORDBREAK });
            }
            let place = if beside { rect(right - s(14.0) - group, y + (all - s(34.0)) / 2, group, s(34.0)) } else { rect(right - s(14.0) - group, y + s(14.0) + block + s(10.0), group, s(34.0)) };
            if choice {
                items.push(Item::Surface { place, colour: theme().groove, round: PRESS + 3.0 });
            }
            let mut at = place.left + if choice { s(3.0) } else { -s(6.0) }; // a switch has room around it for the keyboard's frame
            for ((act, label, look), wide) in controls.into_iter().zip(if choice { columns.clone() } else { vec![s(52.0)] }) {
                let on = matches!(look, Look::Choice(true) | Look::Switch(true));
                let what = if choice { format!("{title}, {label}") } else { label.into() };
                let name = if on { f("{0}: on", &[&what]) } else { f("{0}: off", &[&what]) };
                let inside = if choice { s(3.0) } else { s(5.0) };
                wanted.push(Wanted { act, name, label: label.into(), look, place: rect(at, place.top + inside, wide, s(34.0) - 2 * inside), home: Home::List });
                at += wide;
            }
            y += all + s(8.0);
        }
        // People need this when they report a problem.
        items.push(Item::Words {
            place: rect(left + s(14.0), y + s(8.0), right - left - s(28.0), s(18.0)),
            font: Font::Small,
            colour: theme().quiet,
            text: format!("{NAME} {}", env!("CARGO_PKG_VERSION")),
            flags: DT_SINGLELINE,
        });
        y += s(26.0);
        set_text(self.list, t("Settings"));
        self.fill_page(items, wanted, client, y + s(24.0));
    }

    /// Text boxes break lines in other places than drawn text does, so one of them does the measuring.
    fn height_in_box(&self, fonts: &Fonts, text: &str, width: i32) -> i32 {
        unsafe {
            SendMessageW(self.ruler, WM_SETFONT, fonts.get(Font::Small) as WPARAM, 0);
            SendMessageW(self.ruler, EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as WPARAM, 0);
            MoveWindow(self.ruler, 0, 0, width, self.s(100.0), 0);
            set_text(self.ruler, text);
            SendMessageW(self.ruler, EM_GETLINECOUNT, 0, 0) as i32 * text_size(fonts, Font::Small, "Ag", 999).cy
        }
    }

    /// Puts the keyboard where typing makes sense.
    fn focus(&self) {
        let start = self.window_of(Act::Start).filter(|_| self.page.get() == Page::Welcome);
        let first = self.window_of(Act::Theme(settings::get("Theme").unwrap_or(0))); // only there on the settings page
        unsafe { SetFocus(start.or(first).unwrap_or(self.question)) };
    }

    fn arrange(&self, mut wanted: Vec<Wanted>) {
        self.arranging.set(true);
        self.layout_dialog(&mut wanted);
        // Taken out while Windows works, because creating and removing windows calls back into this one.
        let mut old = self.controls.take();
        old.extend(self.parked.take());
        let mut now: Vec<Control> = Vec::with_capacity(wanted.len());
        let scroll = self.scroll.get();
        unsafe {
            let focus = GetFocus();
            let mut last = [HWND_TOP; 3];
            for is in wanted {
                let window = match old.iter().position(|c| c.is.act == is.act && c.is.home == is.home) {
                    Some(at) => {
                        let control = old.swap_remove(at);
                        if control.is.name != is.name {
                            set_text(control.window, &is.name);
                            self.tip(TTM_UPDATETIPTEXTW, control.window, &is);
                        }
                        control.window
                    }
                    None => self.make(&is),
                };
                // The order of the windows is the order the Tab key follows.
                let after = &mut last[is.home as usize];
                let (p, up) = (is.place, if is.home == Home::List { scroll } else { 0 });
                SetWindowPos(window, *after, p.left, p.top - up, p.right - p.left, p.bottom - p.top, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOREDRAW); // new ones are hidden until they have a place; the whole window is drawn after this
                *after = window;
                if is.act == Act::Mark {
                    SetWindowPos(self.question, window, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
                    *after = self.question;
                }
                now.push(Control { window, is });
            }
            if old.iter().any(|c| c.window == focus) {
                SetFocus(self.question);
            }
            for gone in old {
                let row = match gone.is.act {
                    Act::Details(row, _) | Act::Close(row, _) | Act::Mute(row, _) if gone.is.home == Home::List => row,
                    _ => 0,
                };
                if self.rows.borrow().iter().any(|r| r.id == row) {
                    ShowWindow(gone.window, SW_HIDE);
                    self.parked.borrow_mut().push(gone);
                    continue;
                }
                self.tip(TTM_DELTOOLW, gone.window, &gone.is);
                DestroyWindow(gone.window);
            }
        }
        self.controls.replace(now);
        self.arranging.set(false);
        if self.again.take() {
            self.layout();
        }
    }

    unsafe fn make(&self, is: &Wanted) -> HWND {
        let parent = match is.home {
            Home::Window => self.window,
            Home::List => self.list,
            Home::Dialog => self.dialog.borrow().as_ref().map_or(self.window, |d| d.window),
        };
        if is.look == Look::Words {
            let window = create("EDIT", &is.name, WS_CHILD | (ES_READONLY | ES_MULTILINE) as u32, 0, parent);
            SendMessageW(window, WM_SETFONT, self.fonts.borrow().get(Font::Small) as WPARAM, 0);
            SendMessageW(window, EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as WPARAM, 0);
            name_for_screen_readers(window, &is.label);
            SetWindowLongPtrW(window, GWLP_WNDPROC, words_proc as *const () as isize);
            return window;
        }
        if is.look == Look::Field {
            let window = create("EDIT", &is.name, WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32, 0, parent);
            SendMessageW(window, WM_SETFONT, self.fonts.borrow().get(Font::Body) as WPARAM, 0);
            SendMessageW(window, EM_LIMITTEXT, 255, 0);
            name_for_screen_readers(window, t("New name"));
            return window;
        }
        let tab = if matches!(is.act, Act::Minimize | Act::Shut) { 0 } else { WS_TABSTOP };
        let window = create("BUTTON", &is.name, WS_CHILD | tab | BS_OWNERDRAW as u32, 0, parent);
        OLD_BUTTON.set(SetWindowLongPtrW(window, GWLP_WNDPROC, button_proc as *const () as isize));
        self.tip(TTM_ADDTOOLW, window, is);
        window
    }

    /// Adds, changes or removes the words that show when the mouse rests on a button without any.
    unsafe fn tip(&self, what: u32, button: HWND, is: &Wanted) {
        if !matches!(is.look, Look::Mark | Look::Corner(_) | Look::Arrow(_)) {
            return;
        }
        let mut text = wide(&is.name);
        let tool = TTTOOLINFOW {
            cbSize: (size_of::<TTTOOLINFOW>() - size_of::<*mut c_void>()) as u32, // as old Windows knows it, without its last field
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: GetParent(button),
            uId: button as usize,
            lpszText: text.as_mut_ptr(),
            ..std::mem::zeroed()
        };
        SendMessageW(self.tips, what, 0, &tool as *const _ as LPARAM);
    }

    fn colour_tips(&self) {
        unsafe { SetWindowTheme(self.tips, if theme().dark == 1 { wide("DarkMode_Explorer") } else { wide("Explorer") }.as_ptr(), null()) };
    }

    // ---- Questions ----

    /// The window that has the keyboard: the question, or else this one.
    fn front(&self) -> HWND {
        self.dialog.borrow().as_ref().map_or(self.window, |d| d.window)
    }

    /// The question in the middle: what it is about, what is at stake, the facts to recognise it by, and the answers.
    fn layout_dialog(&self, wanted: &mut Vec<Wanted>) {
        let mut dialog = self.dialog.borrow_mut();
        let Some(Dialog { window, veil, row, holder, prompt, items, .. }) = dialog.as_mut() else { return };
        let fonts = self.fonts.borrow().clone();
        let s = |size: f32| self.s(size);
        let mut client = RECT::default();
        let mut corner = POINT::default();
        unsafe {
            GetClientRect(self.window, &mut client);
            ClientToScreen(self.window, &mut corner);
        }
        let (width, pad) = (s(460.0).min(client.right - s(32.0)), s(24.0));
        let room = width - pad * 2;
        items.clear();
        let mut y = pad;

        let held = self.holder(*row, *holder);
        let thing = self.thing(*row);
        let icon = held.as_ref().and_then(|h| h.path.clone()).filter(|p| !ready_icon(p, s(32.0)).is_null());
        let x = if thing.is_some() { pad + s(46.0) } else { pad };
        let high = text_size(&fonts, Font::Head, &prompt.title, width - pad - x).cy;
        match (icon, &thing) {
            (Some(path), _) => items.push(Item::Picture { x: pad, y, size: s(32.0), path }),
            (None, Some(thing)) => {
                let place = rect(pad, y, s(32.0), s(32.0));
                items.push(Item::Surface { place, colour: wire(thing.wire), round: PRESS });
                items.push(Item::Words { place, font: Font::Icon, colour: theme().on_wire, text: filled(thing.glyph).into(), flags: DT_SINGLELINE | DT_CENTER | DT_VCENTER });
            }
            _ => {}
        }
        let first = text_size(&fonts, Font::Head, "Ag", 999).cy;
        let down = if thing.is_some() { (s(32.0) - first) / 2 } else { 0 };
        items.push(Item::Words { place: rect(x, y + down, width - pad - x, high), font: Font::Head, colour: theme().text, text: prompt.title.clone(), flags: DT_WORDBREAK });
        y += (down + high).max(if thing.is_some() { s(32.0) } else { 0 }) + s(12.0);
        if !prompt.text.is_empty() {
            let high = text_size(&fonts, Font::Body, &prompt.text, room).cy;
            items.push(Item::Words { place: rect(pad, y, room, high), font: Font::Body, colour: theme().text, text: prompt.text.clone(), flags: DT_WORDBREAK });
            y += high + s(16.0);
        }
        let facts = thing.as_ref().map(|t| facts(t, held.as_ref())).unwrap_or_default();
        if !facts.is_empty() {
            let start = y;
            let names = facts.iter().map(|f| text_size(&fonts, Font::Small, &f.0, 999).cx).max().unwrap_or(0).min(room / 3) + s(16.0);
            let hollow = items.len();
            y += s(8.0);
            for (name, value) in facts {
                let line = s(24.0);
                let mut words =
                    |x: i32, width: i32, colour: u32, text: String, cut: u32| items.push(Item::Words { place: rect(x, y, width, line), font: Font::Small, colour, text, flags: DT_SINGLELINE | DT_VCENTER | cut });
                words(pad + s(12.0), names - s(8.0), theme().quiet, name, DT_END_ELLIPSIS);
                let cut = if value.contains('\\') { DT_PATH_ELLIPSIS } else { DT_END_ELLIPSIS };
                words(pad + s(12.0) + names, room - names - s(24.0), theme().text, value, cut);
                y += line;
            }
            y += s(8.0);
            items.insert(hollow, Item::Surface { place: rect(pad, start, room, y - start), colour: theme().well, round: PRESS });
            y += s(16.0);
        }
        if let Some(name) = &prompt.field {
            let place = rect(pad, y, room, s(34.0));
            let line = text_size(&fonts, Font::Body, "Ag", 999).cy;
            items.push(Item::Field { place });
            wanted.push(Wanted { act: Act::NewName(*row), name: name.clone(), label: String::new(), look: Look::Field, place: rect(pad + s(10.0), y + (s(34.0) - line) / 2, room - s(20.0), line), home: Home::Dialog });
            y += s(34.0) + s(8.0);
            if !prompt.problem.is_empty() {
                let high = text_size(&fonts, Font::Body, prompt.problem, room).cy;
                items.push(Item::Words { place: rect(pad, y, room, high), font: Font::Body, colour: Tone::Stop.ink(), text: prompt.problem.into(), flags: DT_WORDBREAK });
                y += high + s(8.0);
            }
            y += s(8.0);
        }
        // Things to choose from stand under each other; the answers next to each other at the bottom right.
        let mut answers = vec![];
        for (i, &(act, label)) in prompt.buttons.iter().enumerate() {
            let look = match act {
                Act::AskDelete(_) => Look::Pick('\u{E74D}'),
                Act::Move(_) => Look::Pick('\u{E8DE}'),
                Act::AskName(_) => Look::Pick('\u{E8AC}'),
                _ => prompt.first.filter(|_| i == 0).unwrap_or(Look::Plain),
            };
            let mut button = Wanted { act, name: label.into(), label: label.into(), look, place: rect(pad, y, room, s(44.0)), home: Home::Dialog };
            if let Look::Pick(_) = look {
                y += s(48.0);
                wanted.push(button);
            } else {
                button.place = rect(0, 0, self.wide_as(&fonts, act, look, label) + s(6.0), s(34.0));
                answers.push(button);
            }
        }
        y += s(8.0);
        // Long words in another language: under each other when they don't fit in one line.
        let all: i32 = answers.iter().map(|b| b.place.right + s(8.0)).sum::<i32>() - s(8.0);
        let mut at = width - pad - all;
        for mut button in answers {
            let wide = button.place.right;
            if all > room {
                button.place = rect(pad, y, room, s(34.0));
                y += s(42.0);
            } else {
                button.place = rect(at, y, wide, s(34.0));
                at += wide + s(8.0);
            }
            wanted.push(button);
        }
        let height = y + if all > room { -s(8.0) } else { s(34.0) } + pad;
        unsafe {
            SetWindowPos(*veil, null_mut(), corner.x, corner.y, client.right, client.bottom, SWP_NOACTIVATE | SWP_NOZORDER);
            SetWindowPos(*window, null_mut(), corner.x + (client.right - width) / 2, corner.y + ((client.bottom - height) / 2).max(0), width, height, SWP_NOACTIVATE | SWP_NOZORDER);
            InvalidateRect(*window, null(), 0);
        }
    }

    fn paint_dialog(&self, window: HWND) {
        let dialog = self.dialog.borrow();
        let Some(dialog) = &*dialog else { return };
        if window != dialog.veil {
            return self.paint(window, Home::Dialog, |dc, fonts| draw_items(dc, fonts, dialog.items.iter(), 0));
        }
        unsafe {
            let (mut paint, mut client) = (PAINTSTRUCT::default(), RECT::default());
            GetClientRect(window, &mut client);
            let picture = Picture::new(client.right, client.bottom);
            dialog.behind.stretch_to(picture.dc, client.right, client.bottom);
            Canvas::on(picture.dc).fill(if theme().dark == 1 { 0x80080A0D } else { 0x4D1A2433 }, [0.0, 0.0, client.right as f32, client.bottom as f32], 0.0);
            let dc = BeginPaint(window, &mut paint);
            BitBlt(dc, 0, 0, client.right, client.bottom, picture.dc, 0, 0, SRCCOPY);
            EndPaint(window, &paint);
        }
    }

    /// How the window looks right now.
    fn snapshot(&self) -> Picture {
        let mut client = RECT::default();
        unsafe {
            GetClientRect(self.window, &mut client);
            let picture = Picture::new(client.right, client.bottom);
            let dc = GetDCEx(self.window, null_mut(), DCX_CACHE); // with everything that lies in it
            BitBlt(picture.dc, 0, 0, client.right, client.bottom, dc, 0, 0, SRCCOPY);
            ReleaseDC(self.window, dc);
            picture
        }
    }

    /// Lets what was there below `top` fade into what comes.
    fn smoothly(&self, top: i32, change: impl FnOnce()) {
        if !self.moves || !self.is_visible() || self.curtain.try_borrow().is_err() {
            return change();
        }
        let began = Instant::now();
        let mut client = RECT::default();
        unsafe { GetClientRect(self.window, &mut client) };
        self.curtain.replace(Some(Curtain::new(self.window, &self.snapshot(), top, client.bottom - self.s(6.0)))); // the window's own corners are round
        change();
        unsafe { RedrawWindow(self.window, null(), null_mut(), RDW_UPDATENOW | RDW_ALLCHILDREN) };
        if let Some(curtain) = &mut *self.curtain.borrow_mut() {
            curtain.since = Some(Instant::now());
        }
        // Everything starts to move at the same moment.
        if let Some((from, to, since)) = self.slide.get().filter(|s| s.2 >= began) {
            self.slide.set(Some((from, to, since + since.elapsed())));
        }
        self.animate();
    }

    /// Takes the question away.
    fn dismiss(&self) {
        let Some(gone) = self.dialog.take() else { return };
        unsafe {
            EnableWindow(self.window, 1); // first, or Windows would bring another program to the front
            self.layout();
            DestroyWindow(gone.window);
            DestroyWindow(gone.veil);
            let before = self.window_of(Act::Close(gone.row, gone.holder)).or(self.window_of(Act::Later(gone.row)));
            SetFocus(before.unwrap_or(self.question));
        }
        if self.missed.take() {
            self.check();
        }
    }

    /// Returns the height of the whole list.
    fn layout_rows(&self, fonts: &Fonts, width: i32, wanted: &mut Vec<Wanted>) -> i32 {
        let s = |size: f32| self.s(size);
        let mut top = 0;
        let rows = &mut *self.rows.borrow_mut();
        let (answered, only) = (rows.iter().any(|r| r.asked), self.only.get());
        let mut before = "";
        let mut names = vec![];
        // Rows of one kind lie on one pane, with a thin line between them.
        let mut group: Option<i32> = None;
        let pane = |top: i32, bottom: i32| Item::Pane { place: RECT { left: 0, top, right: width, bottom } };
        // The same width for each, so they stand in one column.
        let mutes = rows.iter().any(|r| r.thing.holders.iter().any(|h| h.muted.is_some()));
        let verbs = [t("Close"), t("Stop"), t("Mute"), t("Unmute")];
        let verbs = verbs[..if mutes { 4 } else { 2 }].iter().map(|verb| text_size(fonts, Font::Strong, verb, 9999).cx).max().unwrap_or(0) + s(24.0);
        for row in rows.iter_mut() {
            let shown = match only {
                _ if answered => row.asked,
                Some(only) => kind(&row.thing) == only,
                None => !row.thing.holders.is_empty() || row.thing.drive().is_some(), // an idle drive can be ejected
            };
            if !shown {
                (row.place, row.cable) = Default::default();
                row.items.clear();
                continue;
            }
            let name = section(row);
            if name != before || row.asked {
                if let Some(start) = group.take() {
                    names.push(pane(start, top));
                    top += if row.asked { s(8.0) } else { s(18.0) };
                }
            }
            if name != before {
                names.push(Item::Words { place: rect(s(10.0), top, width, s(18.0)), font: Font::Small, colour: theme().quiet, text: name.into(), flags: DT_SINGLELINE });
                top += s(22.0);
                before = name;
            }
            match group {
                None => group = Some(top),
                Some(_) => names.push(Item::Surface { place: rect(s(42.0), top, width - s(54.0), 1), colour: theme().hair, round: 0.0 }),
            }
            let thing = &row.thing;
            let live = !thing.holders.is_empty();
            // An answer has room for two lines and a cable; in the list, everything is on one line.
            let flat = !row.asked;
            let free = width - s(66.0);
            let titles = if flat { (width * 3 / 10).clamp(s(110.0), s(200.0)) } else { (free * 3 / 10).clamp(s(96.0), s(230.0)) };
            let left = if flat { s(42.0) } else { s(66.0) };
            let cable = left - s(12.0) + titles;
            let right = if flat { left + titles } else { cable + ((free - titles) / 7).max(s(46.0)) };
            let room = width - s(12.0) - right;
            let tall = if flat { s(44.0) } else { s(66.0) };
            let press = if flat { s(28.0) } else { s(32.0) };
            row.middle = tall / 2;
            row.items.clear();
            row.ends.clear();
            let items = &mut row.items;

            let one_line = |items: &mut Vec<Item>, x: i32, y: i32, width: i32, first: (Font, &str), second: &str, colour: u32| {
                let flags = DT_SINGLELINE | DT_END_ELLIPSIS | DT_VCENTER;
                let wide = text_size(fonts, first.0, first.1, 9999).cx.min(width);
                items.push(Item::Words { place: rect(x, y, wide, tall), font: first.0, colour, text: first.1.into(), flags });
                let left = width - wide - s(8.0);
                if !second.is_empty() && left > s(40.0) {
                    items.push(Item::Words { place: rect(x + wide + s(8.0), y + s(1.0), left, tall), font: Font::Small, colour: theme().quiet, text: second.into(), flags });
                }
            };
            let two_lines = |items: &mut Vec<Item>, x: i32, y: i32, width: i32, first: (Font, &str), second: &str, colour: u32| {
                let one = second.is_empty();
                let flags = DT_SINGLELINE | DT_END_ELLIPSIS;
                items.push(Item::Words { place: rect(x, y + if one { (tall - s(22.0)) / 2 } else { s(12.0) }, width, s(22.0)), font: first.0, colour, text: first.1.into(), flags });
                if !one {
                    items.push(Item::Words { place: rect(x, y + s(35.0), width, s(17.0)), font: Font::Small, colour: theme().quiet, text: second.into(), flags });
                }
            };
            let button = |act: Act, name: String, label: &str, look: Look, x: i32, y: i32| {
                let width = match act {
                    Act::Details(..) => s(32.0),
                    Act::Close(..) | Act::Mute(..) => verbs,
                    _ => self.wide_as(fonts, act, look, label),
                };
                Wanted { act, name, label: label.into(), look, place: rect(x, y, width, press), home: Home::List }
            };
            // Buttons next to each other, on a new line when there is no room. Returns where they end.
            let flow = |wanted: &mut Vec<Wanted>, buttons: Vec<Wanted>, x: i32, y: i32, right: i32| {
                let (mut at, mut line) = (x, y);
                for mut button in buttons {
                    let width = button.place.right - button.place.left;
                    if at > x && at + width > right {
                        (at, line) = (x, line + s(40.0));
                    }
                    button.place = rect(at, line, width, s(32.0));
                    at += width + s(8.0);
                    wanted.push(button);
                }
                line + s(32.0)
            };
            // A note under a program. Returns where it ends.
            let say = |items: &mut Vec<Item>, text: &str, x: i32, y: i32| {
                let high = text_size(fonts, Font::Body, text, width - s(12.0) - x).cy;
                items.push(Item::Words { place: rect(x, y, width - s(12.0) - x, high), font: Font::Body, colour: theme().quiet, text: text.into(), flags: DT_WORDBREAK });
                y + high + s(12.0)
            };

            let colour = if live || thing.subject.is_some() { theme().text } else { theme().quiet };
            if flat {
                one_line(items, left, top, titles - s(12.0), (Font::Body, &thing.title), &thing.subtitle, colour);
            } else {
                two_lines(items, left, top, titles - s(16.0), (Font::Name, &thing.title), &thing.subtitle, colour);
            }
            if let Some(subject) = &thing.subject {
                items.push(Item::Picture { x: s(33.0) - s(12.0), y: top + row.middle - s(12.0), size: s(24.0), path: subject.path.clone().unwrap_or_default() });
            } else {
                items.push(Item::Words {
                    place: if flat { rect(s(8.0), top, s(24.0), tall) } else { rect(s(12.0), top + row.middle - s(21.0), s(42.0), s(42.0)) },
                    font: Font::Icon,
                    colour: match (live, flat) {
                        (true, true) => wire(thing.wire),
                        (true, false) => theme().on_wire,
                        _ => theme().quiet,
                    },
                    text: if live { filled(thing.glyph) } else { thing.glyph }.into(),
                    flags: DT_SINGLELINE | DT_CENTER | DT_VCENTER,
                });
            }
            let mut left_end = top + tall;
            let mut y = top;
            if let Some(subject) = &thing.subject {
                if subject.blocked.is_none() {
                    let verb = verb(subject);
                    wanted.push(button(Act::Close(row.id, SUBJECT), format!("{verb} {}", subject.name), verb, firm(subject), left, left_end));
                    left_end += s(45.0);
                }
            }

            for (i, holder) in thing.holders.iter().enumerate() {
                row.ends.push(y - top);
                let blocked = holder.blocked.as_ref().filter(|_| holder.muted.is_none());
                let mut edge = width - if flat { s(8.0) } else { s(12.0) };
                let place = |edge: &mut i32, act: Act, name: String, label: &str, look: Look| {
                    let mut b = button(act, name, label, look, 0, y + (tall - press) / 2);
                    let width = b.place.right;
                    b.place.left = *edge - width;
                    b.place.right = *edge;
                    *edge -= width + s(2.0);
                    b
                };
                let mut buttons = vec![];
                if !holder.more.is_empty() {
                    let does = if row.open[i] { f("Hide details of {0}", &[&holder.name]) } else { f("Show details of {0}", &[&holder.name]) };
                    buttons.push(place(&mut edge, Act::Details(row.id, i), does, "", Look::Arrow(row.open[i])));
                } else {
                    edge -= s(34.0); // the column stays, so the buttons next to it line up
                }
                if let Some(muted) = holder.muted {
                    let label = if muted { t("Unmute") } else { t("Mute") };
                    buttons.push(place(&mut edge, Act::Mute(row.id, i), format!("{label} {}", holder.name), label, Look::Tint(Tone::Go)));
                } else if holder.blocked.is_none() && holder.target.is_some() {
                    buttons.push(place(
                        &mut edge,
                        Act::Close(row.id, i),
                        format!("{} {}", verb(holder), holder.name),
                        verb(holder),
                        if row.asked && thing.holders.len() == 1 { firm(holder) } else { Look::Tint(if holder.has_window { Tone::Go } else { Tone::Stop }) },
                    ));
                }
                buttons.reverse(); // Tab goes from left to right
                wanted.extend(buttons);
                let size = if flat { s(24.0) } else { s(28.0) };
                let picture = rect(right + s(4.0), y + (tall - size) / 2, size, size);
                match holder.glyph {
                    Some(glyph) => items.push(Item::Words { place: picture, font: Font::Icon, colour: theme().text, text: glyph.into(), flags: DT_SINGLELINE | DT_CENTER | DT_VCENTER }),
                    None => items.push(Item::Picture { x: picture.left, y: picture.top, size, path: holder.path.clone().unwrap_or_default() }),
                }
                let x = picture.right + s(10.0);
                if flat {
                    let detail = if holder.detail == checks::unknown_script() { "" } else { &holder.detail }; // every port listens
                    let detail = blocked.map_or(detail, |b| b);
                    one_line(items, x, y, edge - s(12.0) - x, (Font::Strong, &holder.name), detail, theme().text);
                } else {
                    two_lines(items, x, y, edge - s(12.0) - x, (Font::Name, &holder.name), &holder.detail, theme().text);
                }
                y += tall;
                if row.open[i] {
                    // A table in a hollow: its columns are those of the row above it.
                    let (hollow, end) = (items.len(), width - s(6.0));
                    let start = y;
                    let mut label = "";
                    for (n, fact) in holder.more.iter().enumerate() {
                        let again = fact.name == label && fact.numbers.is_empty(); // one file after another
                        label = &fact.name;
                        if n > 0 && !again {
                            y += s(8.0);
                            items.push(Item::Surface { place: rect(left, y, end - s(12.0) - left, 1), colour: theme().hair, round: 0.0 });
                        }
                        y += s(if again { 4.0 } else { 9.0 });
                        let line = s(24.0);
                        let room = end - s(12.0) - x;
                        let mut words = |place: RECT, font: Font, colour: u32, text: &str, flags: u32| items.push(Item::Words { place, font, colour, text: text.into(), flags: flags | DT_SINGLELINE | DT_VCENTER });
                        if !again {
                            let glyph = if flat { rect(s(8.0), y, s(24.0), line) } else { rect(s(21.0), y, s(24.0), line) };
                            words(glyph, Font::Glyph, theme().quiet, &fact.glyph.to_string(), DT_CENTER);
                            words(rect(left, y, x - s(12.0) - left, line), Font::Small, theme().quiet, &fact.name, DT_END_ELLIPSIS);
                        }
                        // The numbers, and next to them what is true for all of them, or below when there is no room.
                        let (mut at, mut down) = (0, 0);
                        for number in &fact.numbers {
                            let wide = text_size(fonts, Font::Small, number, 9999).cx + s(16.0);
                            if at > 0 && at + wide > room {
                                (at, down) = (0, down + line + s(4.0));
                            }
                            let place = rect(x + at, y + down, wide, line);
                            items.push(Item::Surface { place, colour: theme().glass, round: CHIP });
                            items.push(Item::Words { place, font: Font::Small, colour: theme().text, text: number.clone(), flags: DT_SINGLELINE | DT_VCENTER | DT_CENTER });
                            at += wide + s(4.0);
                        }
                        let one = text_size(fonts, Font::Small, &fact.value, 9999);
                        let beside = at + s(8.0) + one.cx + s(4.0) <= room && !fact.value.contains('\n');
                        let inset = if at > 0 && beside { at + s(8.0) } else { 0 };
                        if at > 0 && !beside {
                            down += line + s(4.0);
                        }
                        let high = self.height_in_box(fonts, &fact.value, room - inset);
                        let lead = if high < line { (line - high) / 2 } else { s(3.0) };
                        let spoken = format!("{} {}", fact.name, fact.numbers.join(", "));
                        wanted.push(Wanted {
                            act: Act::Fact(row.id, i, n),
                            name: fact.value.clone(),
                            label: spoken.trim().into(),
                            look: Look::Words,
                            place: rect(x + inset, y + down + lead, room - inset, high),
                            home: Home::List,
                        });
                        y += (down + lead + high).max(down + line);
                    }
                    y += s(9.0);
                    items.insert(hollow, Item::Surface { place: rect(s(6.0), start, end - s(6.0), y - start), colour: theme().well, round: PRESS });
                    y += s(if flat { 6.0 } else { 14.0 });
                }
                // In the list it is on the line itself.
                if let Some(note) = blocked.filter(|_| !flat) {
                    y = say(items, note, x, y);
                }
            }
            let mut actions = vec![];
            if thing.drive().is_some() && !live {
                actions.push(button(Act::Eject(row.id), f("Eject {0}", &[&thing.title]), t("Eject"), if flat { Look::Tint(Tone::Go) } else { Look::Strong }, 0, 0));
            }
            if thing.needs_admin && !live {
                actions.push(button(Act::Admin(row.id, SUBJECT), t("Check as administrator").into(), t("Check as administrator"), Look::Tint(Tone::Go), 0, 0));
            }
            if !live {
                let text = if thing.needs_admin && thing.can_watch() { t("Nothing found, but some programs only show up for administrators") } else { &thing.free };
                let mut room = room;
                // One button fits at the end of the line, in the column of the others.
                if let (true, 1) = (flat, actions.len()) {
                    room -= s(30.0);
                    let mut button = actions.remove(0);
                    let width = button.place.right;
                    button.place = rect(right + room - width, y + (tall - press) / 2, width, press);
                    room -= width + s(12.0);
                    wanted.push(button);
                }
                let high = text_size(fonts, Font::Body, text, room).cy;
                let block = (high + s(20.0)).max(tall);
                items.push(Item::Words { place: rect(right, y + (block - high) / 2, room, high), font: Font::Body, colour: theme().quiet, text: text.into(), flags: DT_WORDBREAK });
                y += block;
            }
            if thing.can_watch() && live {
                let label = if thing.drive().is_some() { t("Eject when it's free") } else { t("Tell me when it's free") };
                actions.push(button(Act::Wait(row.id), label.into(), label, Look::Tint(Tone::Go), 0, 0));
                // Not for a whole drive.
                if thing.drive().is_none() && !matches!(&thing.query, Query::Folder(path) if file_name(path).ends_with(':')) {
                    let label = t("Delete, move or rename it\u{2026}");
                    actions.push(button(Act::Later(row.id), label.into(), label, Look::Plain, 0, 0));
                }
            }
            if !actions.is_empty() {
                y = flow(wanted, actions, left, y, width - s(12.0)) + s(16.0); // about the thing, so below the thing
            }
            if let Some(note) = thing.subject.as_ref().and_then(|s| s.blocked.as_ref()) {
                y = say(items, note, left, y);
            }
            row.place = RECT { left: 0, top, right: width, bottom: y.max(left_end) };
            row.cable = RECT { left: cable, top, right, bottom: row.place.bottom };
            top = row.place.bottom;
        }
        if let Some(start) = group {
            names.push(pane(start, top));
        }
        if top == 0 && !rows.is_empty() {
            let text = match only {
                Some(6) => t("No USB drive is plugged in"),
                Some(7) => t("No program is listening on a port"),
                _ => t("Drop a file or folder here to see which program holds on to it."),
            };
            names.push(Item::Words { place: rect(0, s(4.0), width, s(60.0)), font: Font::Body, colour: theme().quiet, text: text.into(), flags: DT_WORDBREAK });
        }
        self.loose.replace(names);
        top + s(12.0)
    }

    // ---- Scrolling ----

    fn list_height(&self) -> i32 {
        let mut client = RECT::default();
        unsafe { GetClientRect(self.list, &mut client) };
        client.bottom
    }

    fn most_scroll(&self) -> i32 {
        (self.height.get() - self.list_height()).max(0)
    }

    fn to_top(&self) {
        self.glide.set(None);
        self.scroll.set(0);
    }

    fn scroll_to(&self, to: i32) {
        self.glide.set(None);
        let to = to.clamp(0, self.most_scroll());
        let by = self.scroll.replace(to) - to;
        if by != 0 {
            self.forget();
            unsafe {
                ScrollWindowEx(self.list, 0, by, null(), null(), null_mut(), null_mut(), SW_INVALIDATE | SW_SCROLLCHILDREN);
                UpdateWindow(self.list); // before the bar below, or both together would be the whole list
                if self.page.get() != Page::List {
                    RedrawWindow(self.list, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
                    // there the light reaches further down
                }
                let mut bar = RECT::default();
                GetClientRect(self.list, &mut bar);
                bar.left = bar.right - self.s(12.0);
                InvalidateRect(self.list, &bar, 0);
                UpdateWindow(self.list);
            }
        }
    }

    /// Top and height of the scroll bar's thumb. None when everything fits.
    fn thumb(&self) -> Option<(i32, i32)> {
        let (view, all) = (self.list_height(), self.height.get());
        (all > view && view > 0).then(|| {
            let high = (view * view / all).max(self.s(30.0));
            (self.scroll.get() * (view - high) / self.most_scroll().max(1), high)
        })
    }

    fn bring_into_view(&self, window: HWND) {
        let place = self.controls.borrow().iter().find(|c| c.window == window && c.is.home == Home::List).map(|c| c.is.place);
        // The whole row when it fits, or a question would show without what it is about.
        let row = |p: &RECT| self.rows.borrow().iter().map(|r| r.place).find(|r| r.top <= p.top && p.top < r.bottom && r.bottom - r.top <= self.list_height());
        let place = place.map(|p| row(&p).unwrap_or(p));
        if let Some(place) = place {
            let (scroll, room) = (self.scroll.get(), self.s(16.0));
            if place.top - room < scroll {
                self.scroll_to(place.top - room);
            } else if place.bottom + room > scroll + self.list_height() {
                self.scroll_to(place.bottom + room - self.list_height());
            }
        }
    }

    // ---- Drawing ----

    fn paint_frame(&self) {
        self.paint(self.window, Home::Window, |dc, fonts| {
            if self.page.get() != Page::Welcome {
                draw_text(dc, fonts, Font::Small, theme().quiet, NAME, rect(self.s(20.0), 0, self.s(300.0), self.s(TITLE)), DT_SINGLELINE | DT_VCENTER);
            }
        });
    }

    fn paint_list(&self) {
        let up = self.scroll.get();
        self.paint(self.list, Home::List, |dc, fonts| draw_items(dc, fonts, self.rows.borrow().iter().flat_map(|r| &r.items).chain(&*self.loose.borrow()), up));
    }

    /// Draws the part of a window that needs it in memory first, so nothing flickers.
    fn paint(&self, window: HWND, home: Home, words: impl Fn(HDC, &Fonts)) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut paint);
            let mut parts = vec![paint.rcPaint];
            if home == Home::Window && paint.rcPaint.bottom > self.corner.get().y {
                // The list covers most of this window, so only what shows around it.
                let (mut list, all) = (RECT::default(), paint.rcPaint);
                GetClientRect(self.list, &mut list);
                OffsetRect(&mut list, self.corner.get().x, self.corner.get().y);
                parts = vec![
                    RECT { top: all.top.max(list.top), right: all.right.min(list.left), ..all },
                    RECT { top: all.top.max(list.top), left: all.left.max(list.right), ..all },
                    RECT { top: all.top.max(list.bottom), ..all },
                    RECT { bottom: all.bottom.min(list.top), ..all },
                ];
            }
            for r in parts.into_iter().filter(|r| r.right > r.left && r.bottom > r.top) {
                let picture = self.scene(home, r);
                words(picture.dc, &self.fonts.borrow());
                BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, picture.dc, r.left, r.top, SRCCOPY);
                self.drawn.borrow_mut()[home as usize] = Some((r, picture));
                SetTimer(self.window, FORGET, 200, None); // it takes a few megabytes
            }
            EndPaint(window, &paint);
        }
    }

    /// What lies behind a button or a line of text, which is made of glass and starts from that.
    fn behind(&self, home: Home, r: RECT) -> Picture {
        if let Some((all, drawn)) = &self.drawn.borrow()[home as usize] {
            if r.left >= all.left && r.top >= all.top && r.right <= all.right && r.bottom <= all.bottom {
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let picture = self.scratch.take().filter(|p| p.size.0 >= w && p.size.1 >= h).unwrap_or_else(|| Picture::new(w.max(self.s(160.0)), h.max(self.s(70.0))));
                unsafe { BitBlt(picture.dc, 0, 0, r.right - r.left, r.bottom - r.top, drawn.dc, r.left, r.top, SRCCOPY) };
                return picture;
            }
        }
        let picture = self.scene(home, r);
        unsafe { SetViewportOrgEx(picture.dc, 0, 0, null_mut()) };
        picture
    }

    /// Whatever lies behind the buttons has changed.
    fn forget(&self) {
        self.drawn.take();
    }

    /// Part of a window without its buttons and words.
    fn scene(&self, home: Home, r: RECT) -> Picture {
        let picture = Picture::new(r.right - r.left, r.bottom - r.top);
        let mut client = RECT::default();
        unsafe { GetClientRect(if home == Home::Dialog { self.front() } else { self.window }, &mut client) };
        let (corner, deep) = match home {
            Home::Window => (POINT::default(), self.deep.get()),
            Home::List => (self.corner.get(), self.deep.get()),
            Home::Dialog => (POINT::default(), client.bottom),
        };
        picture.light(r.left + corner.x, r.top + corner.y, client.right, deep);
        unsafe { SetViewportOrgEx(picture.dc, -r.left, -r.top, null_mut()) };
        let canvas = Canvas::on(picture.dc);
        let floats = |r: RECT| [r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32];
        let s = |size: f32| size * self.scale.get();
        match home {
            Home::Window if self.page.get() == Page::List => {
                let [ask, notice, lights] = self.frame.get();
                canvas.pane(floats(ask), s(PANE));
                canvas.fill(solid(theme().well), floats(ask), s(PANE));
                if unsafe { GetFocus() } == self.question {
                    let [x, y, w, h] = floats(ask);
                    canvas.frame(clear(Tone::Go.ink(), 150), s(1.0), [x + 0.5, y + 0.5, w - 1.0, h - 1.0], s(PANE));
                // here is where you type
                } else {
                    canvas.rim(floats(ask), s(PANE));
                }
                for place in [notice, lights] {
                    if place.right > place.left {
                        canvas.pane(floats(place), s(PANE));
                    }
                }
                let tab = floats(self.tab.get());
                if tab[2] > 0.0 {
                    canvas.fill(theme().glass_hot, tab, s(PRESS));
                    canvas.rim(tab, s(PRESS));
                }
            }
            Home::Window => {}
            Home::List => {
                let up = self.scroll.get();
                self.draw_surfaces(&canvas, &self.loose.borrow(), up as f32, r);
                for row in self.rows.borrow().iter().filter(|row| row.place.bottom - up > r.top && row.place.top - up < r.bottom) {
                    self.draw_row(&canvas, row, up as f32, r);
                }
                if self.page.get() == Page::Welcome {
                    self.draw_welcome(&canvas, up as f32);
                }
                if let Some((top, high)) = self.thumb() {
                    let mut client = RECT::default();
                    unsafe { GetClientRect(self.list, &mut client) };
                    canvas.fill(clear(theme().quiet, 110), [client.right as f32 - s(8.0), top as f32 + s(2.0), s(5.0), high as f32 - s(4.0)], s(2.5));
                }
            }
            Home::Dialog => {
                canvas.fill(theme().glass, floats(client), 0.0);
                if let Ok(Some(dialog)) = self.dialog.try_borrow().as_deref() {
                    self.draw_surfaces(&canvas, &dialog.items, 0.0, r);
                }
            }
        }
        drop(canvas);
        picture
    }

    fn draw_row(&self, canvas: &Canvas, row: &Row, up: f32, dirty: RECT) {
        let s = |size: f32| size * self.scale.get();
        let (top, live) = (row.place.top as f32 - up, !row.thing.holders.is_empty());
        if !row.asked && row.id == self.over.get() {
            canvas.fill(theme().over, [s(4.0), top + s(3.0), row.place.right as f32 - s(8.0), (row.place.bottom - row.place.top) as f32 - s(5.0)], s(PRESS));
        }
        if row.asked {
            let plate = [s(33.0 - 19.0), top + row.middle as f32 - s(19.0), s(38.0), s(38.0)];
            canvas.fill(if live && row.thing.subject.is_none() { solid(wire(row.thing.wire)) } else { theme().glass }, plate, s(PRESS));
        }
        if live && row.asked {
            self.draw_cables(canvas, row, top, dirty);
        }
        self.draw_surfaces(canvas, &row.items, up, dirty);
    }

    fn draw_surfaces(&self, canvas: &Canvas, items: &[Item], up: f32, dirty: RECT) {
        let s = |size: f32| size * self.scale.get();
        let near = |r: &RECT| {
            (r.bottom as f32 - up + s(4.0) > dirty.top as f32 && r.top as f32 - up - s(4.0) < dirty.bottom as f32).then(|| [r.left as f32, r.top as f32 - up, (r.right - r.left) as f32, (r.bottom - r.top) as f32])
        };
        for item in items {
            match item {
                Item::Field { place } => {
                    if let Some([x, y, w, h]) = near(place) {
                        canvas.fill(solid(theme().well), [x, y, w, h], s(PRESS));
                        canvas.frame(clear(Tone::Go.ink(), 200), s(1.0), [x + 0.5, y + 0.5, w - 1.0, h - 1.0], s(PRESS));
                    }
                }
                Item::Pane { place } => {
                    if let Some(place) = near(place) {
                        canvas.pane(place, s(PANE));
                    }
                }
                Item::Surface { place, colour, round } => {
                    if let Some(place) = near(place) {
                        canvas.fill(if colour >> 24 == 0 { solid(*colour) } else { *colour }, place, s(*round));
                    }
                }
                _ => {}
            }
        }
    }

    /// The answer and the notice. Real texts for screen readers, but only we know what lies behind them.
    fn draw_line(&self, draw: &DRAWITEMSTRUCT, font: Font) {
        unsafe {
            let mut place = draw.rcItem;
            MapWindowPoints(draw.hwndItem, self.window, &mut place as *mut _ as _, 2);
            let picture = self.behind(Home::Window, place);
            draw_text(picture.dc, &self.fonts.borrow(), font, theme().text, &get_text(draw.hwndItem), draw.rcItem, DT_WORDBREAK);
            BitBlt(draw.hDC, 0, 0, draw.rcItem.right, draw.rcItem.bottom, picture.dc, 0, 0, SRCCOPY);
        }
    }

    /// The port, and the cables of what is using it.
    fn draw_welcome(&self, canvas: &Canvas, up: f32) {
        let s = |size: f32| size * self.scale.get();
        let mut client = RECT::default();
        unsafe { GetClientRect(self.list, &mut client) };
        let (left, edge) = (s(22.0).max((client.right as f32 - s(540.0)) / 2.0), client.right as f32 + s(12.0));
        let y = s(60.0) - up;
        let plate = [left, y - s(48.0), s(96.0), s(96.0)];
        canvas.pane(plate, s(PANE));
        canvas.port(port_rim(), PORT, left + s(48.0), y, s(2.8));
        let from = left + s(96.0);
        let reach = edge - from;
        for (kind, end) in [(Wire::Files, -34.0), (Wire::Power, 34.0), (Wire::Ports, 0.0)] {
            canvas.curve(solid(wire(kind)), s(4.0), [(from, y + s(end * 0.12)), (from + reach * 0.35, y + s(end * 0.12)), (from + reach * 0.45, y + s(end)), (edge, y + s(end))]);
        }
    }

    fn draw_cables(&self, canvas: &Canvas, row: &Row, top: f32, dirty: RECT) {
        let s = |size: f32| size * self.scale.get();
        let colour = wire(row.thing.wire);
        let length = if self.moves { ease((row.born.elapsed().as_secs_f32() / 0.36).min(1.0)) } else { 1.0 };
        let left = row.cable.left as f32;
        let width = (row.cable.right - row.cable.left) as f32 * length;
        let middle = top + row.middle as f32;
        let cable = |curve: [(f32, f32); 4]| canvas.curve(solid(colour), s(3.0), curve);
        let plug = |(x, y): (f32, f32)| {
            let x = x - s(6.0);
            canvas.turn(x, y, -90.0);
            canvas.port(colour, PORT, x, y, s(0.8));
            canvas.turn(x, y, 90.0);
        };
        // More than a few cables share a trunk, or they would merge into one thick band.
        let shared = row.ends.len() > 3 && row.pulled.is_none_or(|p| p.0 != SUBJECT);
        let trunk = left + s(14.0) + (width - s(16.0)).max(0.0) * 0.4;
        if shared {
            let (from, last) = ((left + s(14.0), middle), row.ends[row.ends.len() - 1] as f32 * length + middle);
            let bend = (trunk, middle + s(24.0) * length);
            let end = (trunk, (last - s(20.0)).max(bend.1));
            cable([from, (trunk, middle), (trunk, middle), bend]);
            cable([bend, bend, end, end]);
            plug(from);
        }
        for (i, end) in row.ends.iter().enumerate() {
            let branch = shared && i > 0;
            let y = *end as f32 + middle;
            if branch && (y < dirty.top as f32 - s(40.0) || y > dirty.bottom as f32 + s(40.0)) {
                continue; // scrolled out of sight
            }
            let pulled = row.pulled.filter(|p| p.0 == i || p.0 == SUBJECT).map(|p| (p.1.elapsed().as_secs_f32() / 0.48).min(1.0).powi(3));
            let (out, drop) = pulled.map_or((0.0, 0.0), |p| (p * (width - s(26.0)).max(0.0), (p * std::f32::consts::PI).sin() * s(14.0)));
            let a = (left + s(14.0) + out, middle + drop);
            let d = (left + (width - s(2.0)).max(s(14.0)), *end as f32 * length + middle);
            let sag = if i == 0 { s(9.0) } else { 0.0 };
            let curve = if branch {
                let x = (trunk + out).min(d.0);
                [(x, d.1 - s(20.0) * length), (x, d.1), (x, d.1), d]
            } else {
                [a, (a.0 + (d.0 - a.0) * 0.55, a.1 + sag), (a.0 + (d.0 - a.0) * 0.45, d.1 + sag), d]
            };
            cable(curve);
            if !branch {
                plug(a);
            }
            if let Some(age) = pulled.map(|p| p / 0.7).filter(|&age| age < 1.0) {
                for spark in 0..7 {
                    let angle = spark as f32 * std::f32::consts::TAU / 7.0 + 0.4;
                    let near = 5.0 + 13.0 * age;
                    let (x, y) = if branch { (trunk, d.1) } else { (left + s(2.0), middle) };
                    let at = |far: f32| (x + s(angle.cos() * far), y + s(angle.sin() * far));
                    canvas.line(solid(theme().text), s(2.0 * (1.0 - age) + 0.4), at(near), at(near + 7.0 * (1.0 - age) + 1.0));
                }
            }
        }
    }

    fn draw_button(&self, draw: &DRAWITEMSTRUCT) {
        let controls = self.controls.borrow();
        let Some(is) = controls.iter().find(|c| c.window == draw.hwndItem).map(|c| &c.is) else { return };
        let s = |size: f32| size * self.scale.get();
        let theme = theme();
        let (w, h) = (draw.rcItem.right, draw.rcItem.bottom);
        let (wide, high) = (w as f32, h as f32);
        let hot = self.hot.get() == draw.hwndItem;
        let share = if is.act == Act::Refresh && self.checking.get() && !self.moves {
            0.45
        } else if draw.itemState & ODS_SELECTED != 0 {
            0.7
        } else {
            1.0
        };
        let film = |colour: u32| clear(colour & 0xFFFFFF, ((colour >> 24) as f32 * share) as u8);
        let calm = matches!(is.act, Act::Close(..) | Act::Mute(..)) && !hot;
        // The more a button matters, the more it stands out: filled, tinted glass, clear glass, only words.
        let glass = if hot { theme.glass_hot } else { theme.glass };
        let (fill, rim, ink) = match is.look {
            Look::Strong | Look::Danger => {
                let tone = if is.look == Look::Strong { Tone::Go } else { Tone::Stop };
                (solid(mix(tone.solid(), 0, if hot { 0.88 } else { 1.0 })), theme.dark == 1, 0xFFFFFF)
            }
            // A whole column of coloured buttons would shout, so those in the list only colour under the mouse.
            Look::Tint(tone) if calm => (theme.glass, true, tone.ink()),
            Look::Tint(tone) => (clear(tone.ink(), if hot { 46 } else { 28 }), false, tone.ink()),
            Look::Plain | Look::Pick(_) => (glass, true, theme.text),
            Look::Light(_, on, chosen, _) => (if hot && !chosen { theme.over } else { 0 }, false, if on || hot || chosen { theme.text } else { theme.quiet }),
            Look::Corner('\u{E8BB}') if hot => (0xFFC42B1C, false, 0xFFFFFF), // as every window has it
            Look::Choice(true) => (theme.lift, true, theme.text),
            Look::Choice(false) | Look::Mark | Look::Check(_) | Look::Switch(_) => (0, false, if hot || is.look == Look::Mark { theme.text } else { theme.quiet }),
            _ => (if hot { glass } else { 0 }, false, if hot { theme.text } else { theme.quiet }),
        };
        let ink = mix(ink, theme.sheet, share);
        let whole = [0.0, 0.0, wide, high];
        unsafe {
            let up = if is.home == Home::List { self.scroll.get() } else { 0 };
            let picture = self.behind(is.home, rect(is.place.left, is.place.top - up, w, h));
            {
                let canvas = Canvas::on(picture.dc);
                let round = if matches!(is.look, Look::Corner(g) if g != BACK) { 0.0 } else { s(PRESS) };
                if fill != 0 {
                    canvas.fill(film(fill), whole, round);
                }
                if rim {
                    canvas.rim(whole, round);
                }
                match is.look {
                    Look::Tint(tone) if !calm => canvas.frame(clear(tone.ink(), 70), 1.0, [0.5, 0.5, wide - 1.0, high - 1.0], round),
                    Look::Check(on) => {
                        let side = s(18.0);
                        let square = [s(4.0), (high - side) / 2.0, side, side];
                        if on {
                            canvas.fill(solid(Tone::Go.solid()), square, s(4.0));
                        } else {
                            canvas.frame(solid(if hot { theme.text } else { theme.quiet }), s(1.5), square, s(4.0));
                        }
                    }
                    Look::Switch(on) => {
                        let track = [s(6.0) + 0.5, (high - s(20.0)) / 2.0 + 0.5, s(40.0) - 1.0, s(20.0) - 1.0];
                        let knob = track[0] - 0.5 + if on { s(24.0) } else { s(4.0) };
                        if on {
                            canvas.fill(solid(mix(Tone::Go.solid(), 0, if hot { 0.88 } else { 1.0 })), track, s(10.0));
                        } else {
                            canvas.frame(solid(if hot { theme.text } else { theme.quiet }), s(1.5), track, s(10.0));
                        }
                        canvas.fill(solid(if on { 0xFFFFFF } else { theme.quiet }), [knob, track[1] - 0.5 + s(4.0), s(12.0), s(12.0)], s(6.0));
                    }
                    Look::Light(_, _, _, locked) => {
                        let side = s(30.0);
                        if locked {
                            canvas.words("\u{E72E}", ICON_FONT, s(11.0), solid(ink), [(wide + side) / 2.0 - s(5.0), s(5.0), s(16.0), s(16.0)], true);
                        }
                    }
                    Look::Mark => {
                        let (x, y) = (wide / 2.0, high / 2.0);
                        // While it is dragged, it is with the mouse.
                        if self.overlay.borrow().is_none() {
                            canvas.turn(x, y + s(9.0), self.shake_angle());
                            canvas.port(port_rim(), PORT, x, y, s(1.3));
                            canvas.turn(x, y + s(9.0), -self.shake_angle());
                        }
                    }
                    _ => {}
                }
                if draw.itemState & ODS_FOCUS != 0 && self.keyboard.get() {
                    let filled = matches!(is.look, Look::Strong | Look::Danger);
                    canvas.frame(solid(if filled { ink } else { theme.text }), s(2.0), [s(2.5), s(2.5), wide - s(5.0), high - s(5.0)], s(PRESS - 2.0));
                }
            }
            let fonts = self.fonts.borrow();
            let flags = DT_SINGLELINE | DT_CENTER | DT_VCENTER;
            match is.look {
                Look::Strong | Look::Danger | Look::Tint(_) | Look::Plain | Look::Choice(_) => {
                    let mut place = draw.rcItem;
                    if let Some(glyph) = mark(is.act) {
                        let all = text_size(&fonts, is.look.font(), &is.label, 9999).cx + s(20.0) as i32;
                        place.left = (w - all) / 2;
                        let colour = if is.look == Look::Plain { mix(theme.quiet, theme.sheet, share) } else { ink };
                        if let (Act::Refresh, Some((since, end))) = (is.act, self.spin.get()) {
                            let (canvas, side) = (Canvas::on(picture.dc), s(16.0));
                            let (x, y) = (place.left as f32 + s(7.0), high / 2.0);
                            canvas.turn(x, y, (since.elapsed().as_secs_f32().min(end) / TURN).fract() * 360.0);
                            canvas.icon_shape(glyph, side, solid(colour), x, y);
                        } else {
                            draw_text(picture.dc, &fonts, Font::Glyph, colour, &glyph.to_string(), rect(place.left - s(1.0) as i32, 0, s(16.0) as i32, h), flags);
                        }
                        place = rect(place.left + s(20.0) as i32, 0, w, h);
                        draw_text(picture.dc, &fonts, is.look.font(), ink, &is.label, place, DT_SINGLELINE | DT_VCENTER);
                    } else {
                        draw_text(picture.dc, &fonts, is.look.font(), ink, &is.label, place, flags);
                    }
                }
                Look::Arrow(open) => draw_text(picture.dc, &fonts, Font::SmallIcon, ink, if open { "\u{E70E}" } else { "\u{E70D}" }, draw.rcItem, flags),
                Look::Check(on) => {
                    if on {
                        draw_text(picture.dc, &fonts, Font::SmallIcon, 0xFFFFFF, "\u{E73E}", rect(s(4.0) as i32, 0, s(18.0) as i32 + 1, h), flags);
                    }
                    let high = text_size(&fonts, Font::Body, &is.label, w - s(36.0) as i32).cy;
                    draw_text(picture.dc, &fonts, Font::Body, theme.text, &is.label, rect(s(36.0) as i32, (h - high) / 2, w - s(36.0) as i32, high), DT_WORDBREAK);
                }
                Look::Light(i, on, chosen, _) => {
                    let (glyph, colour) = kinds().get(i).map_or((EVERY_GLYPH, ink), |k| (k.0, wire(k.2)));
                    let glyph = if on || chosen { filled(glyph) } else { glyph };
                    draw_text(picture.dc, &fonts, Font::Icon, if on { colour } else { ink }, &glyph.to_string(), rect(0, s(8.0) as i32, w, s(30.0) as i32), flags);
                    draw_text(picture.dc, &fonts, Font::Small, ink, &is.label, rect(0, s(43.0) as i32, w, s(18.0) as i32), flags | DT_END_ELLIPSIS);
                }
                Look::Corner(glyph) => draw_text(picture.dc, &fonts, if glyph == GEAR || glyph == BACK { Font::Glyph } else { Font::SmallIcon }, ink, &glyph.to_string(), draw.rcItem, flags),
                Look::Pick(glyph) => {
                    let tone = if matches!(is.act, Act::AskDelete(_)) { Tone::Stop } else { Tone::Go };
                    draw_text(picture.dc, &fonts, Font::Icon, tone.ink(), &glyph.to_string(), rect(s(12.0) as i32, 0, s(24.0) as i32, h), flags);
                    draw_text(picture.dc, &fonts, Font::Body, ink, &is.label, rect(s(48.0) as i32, 0, w - s(56.0) as i32, h), DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
                }
                Look::Switch(_) | Look::Mark | Look::Words | Look::Field => {}
            }
            BitBlt(draw.hDC, 0, 0, w, h, picture.dc, 0, 0, SRCCOPY);
            self.scratch.replace(Some(picture));
        }
    }

    // ---- Movement ----

    /// Asks for a frame each time the screen shows one, whatever its refresh rate, until everything rests. Timers only manage about 60 a second.
    fn animate(&self) {
        if !self.moves || self.moving.replace(true) {
            return;
        }
        let (run, window) = (MOTION.fetch_add(1, SeqCst) + 1, self.window as isize);
        std::thread::spawn(move || {
            while MOTION.load(SeqCst) == run {
                if unsafe { DwmFlush() } != 0 {
                    sleep(Duration::from_millis(8));
                }
                // One at a time, or a slow PC would only draw and never listen.
                if !ASKED.swap(true, SeqCst) && unsafe { PostMessageW(window as HWND, FRAME, 0, 0) } == 0 {
                    break; // the window is gone
                }
            }
        });
    }

    /// Redraws only what moves, and stops when everything rests, so an open window costs nothing.
    fn tick(&self) {
        let mut busy = false;
        self.forget();
        if let Some((at, to, last)) = self.glide.get() {
            let to = to.min(self.most_scroll());
            let at = to as f32 + (at - to as f32) * (-last.elapsed().as_secs_f32() / GLIDE).exp();
            let there = (at - to as f32).abs() < 0.5;
            self.scroll_to(at.round() as i32);
            self.glide.set((!there).then(|| (at, to, Instant::now())));
            self.hover();
            busy = !there;
        }
        if let Some((since, end)) = self.spin.get() {
            self.redraw(Act::Refresh);
            if since.elapsed().as_secs_f32() < end {
                busy = true;
            } else {
                self.spin.set(None);
            }
        }
        let up = self.scroll.get();
        for row in self.rows.borrow().iter() {
            let since = |start: Instant| start.elapsed().as_secs_f32();
            if since(row.born) < 0.45 || row.pulled.is_some_and(|p| since(p.1) < 0.6) {
                busy = true;
                let place = RECT { left: row.cable.left - self.s(22.0), top: row.cable.top - up, right: row.cable.right, bottom: row.cable.bottom - up };
                unsafe { InvalidateRect(self.list, &place, 0) };
            }
        }
        if self.shake.get() + Duration::from_millis(600) > Instant::now() {
            busy = true;
            self.redraw(Act::Mark);
        }
        if self.slide.get().is_some_and(|(from, to, since)| from != to.left && since.elapsed().as_secs_f32() < SLIDE + 0.03) {
            busy = true;
            // Only what the glass leaves and what it comes to.
            let now = self.slid();
            let before = self.tab.replace(now);
            let part = RECT { left: before.left.min(now.left) - 2, right: before.right.max(now.right) + 2, ..now };
            unsafe { RedrawWindow(self.window, &part, null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN) };
        }
        if self.curtain.borrow().as_ref().is_some_and(|c| c.fade()) {
            busy = true;
        } else {
            self.curtain.take();
        }
        if let Some(dialog) = &*self.dialog.borrow() {
            busy |= dialog.appear();
        }
        unsafe { RedrawWindow(self.window, null(), null_mut(), RDW_UPDATENOW | RDW_ALLCHILDREN) };
        if !busy {
            self.moving.set(false);
            MOTION.fetch_add(1, SeqCst);
        }
        ASKED.store(false, SeqCst);
    }

    /// The port icon gives a little shake when the window opens: it wants to be picked up.
    fn shake_angle(&self) -> f32 {
        const ANGLES: [f32; 7] = [0.0, -14.0, 12.0, -9.0, 6.0, -3.0, 0.0];
        let at = Instant::now().saturating_duration_since(self.shake.get()).as_secs_f32() / 0.09;
        let step = at as usize;
        if !self.moves || step + 1 >= ANGLES.len() {
            return 0.0;
        }
        let eased = (1.0 - (at.fract() * std::f32::consts::PI).cos()) / 2.0;
        ANGLES[step] + (ANGLES[step + 1] - ANGLES[step]) * eased
    }

    fn window_of(&self, act: Act) -> Option<HWND> {
        self.controls.borrow().iter().find(|c| c.is.act == act).map(|c| c.window)
    }

    fn redraw(&self, act: Act) {
        if let Some(window) = self.window_of(act) {
            unsafe { InvalidateRect(window, null(), 0) };
        }
    }

    /// Lights up the row under the mouse.
    fn hover(&self) {
        let mut mouse = POINT::default();
        let over = unsafe {
            GetCursorPos(&mut mouse);
            let under = WindowFromPoint(mouse);
            ScreenToClient(self.list, &mut mouse);
            under == self.list || IsChild(self.list, under) != 0
        };
        let y = mouse.y + self.scroll.get();
        let id = self.rows.borrow().iter().find(|r| over && r.place.top <= y && y < r.place.bottom).map_or(0, |r| r.id);
        let before = self.over.replace(id);
        if before == id {
            return;
        }
        self.forget();
        let up = self.scroll.get();
        for row in self.rows.borrow().iter().filter(|r| r.id == id || r.id == before) {
            let place = RECT { top: row.place.top - up, bottom: row.place.bottom - up, ..row.place };
            unsafe { RedrawWindow(self.list, &place, null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN) };
        }
    }

    // ---- Dragging the port icon ----

    fn drag_mark(&self, button: HWND, at: POINT) {
        let Some(from) = self.grabbed.get() else { return };
        if self.overlay.borrow().is_none() {
            if (at.x - from.x).abs() + (at.y - from.y).abs() < self.s(5.0) {
                return;
            }
            self.overlay.replace(Some(Overlay::new()));
            self.redraw(Act::Mark);
        }
        unsafe {
            let (mut tip, mut place) = (at, RECT::default());
            ClientToScreen(button, &mut tip);
            GetWindowRect(button, &mut place);
            let under = crate::programs::at(tip);
            let around = under.as_ref().and_then(|(_, window)| {
                let mut edge = RECT::default();
                (DwmGetWindowAttribute(*window, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut edge as *mut _ as _, 16) == 0).then_some(edge)
            });
            let name = under.map(|(program, _)| friendly_name(&program));
            let from = POINT { x: (place.left + place.right) / 2, y: (place.top + place.bottom) / 2 };
            if let Some(overlay) = &*self.overlay.borrow() {
                overlay.point(from, tip, around, name.as_deref(), self.scale.get());
            }
        }
    }

    /// Returns whether there was anything to stop.
    fn stop_dragging(&self) -> bool {
        self.grabbed.set(None);
        let was = self.overlay.take().is_some();
        self.redraw(Act::Mark);
        was
    }

    fn drop_mark(&self, mut tip: POINT, button: HWND) {
        unsafe { ClientToScreen(button, &mut tip) };
        let Some((program, _)) = crate::programs::at(tip) else {
            self.say(t("Drop the port icon on another program's window."));
            return;
        };
        self.request.replace(friendly_name(&program));
        self.chosen.replace(Some(program));
        set_text(self.question, &self.request.borrow());
        self.check();
    }

    // ---- Checking ----

    fn ask(&self, what: &str) {
        set_text(self.question, what);
        unsafe { SendMessageW(self.question, EM_SETSEL, what.len(), what.len() as LPARAM) }; // the caret goes to the end
        self.request.replace(what.into());
        self.chosen.replace(None);
        self.only.set(None);
        self.to_top();
        self.check();
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.window) != 0 && self.page.get() == Page::List }
    }

    /// Something to know, above the list.
    pub fn tell(&self, message: String) {
        self.notice(message, t("OK"), OnNotice::Hide);
    }

    fn check(&self) {
        if !self.is_visible() {
            return;
        }
        if self.dialog.borrow().is_some() {
            return self.missed.set(true); // the question is about a row, so the rows stay
        }
        let mine = self.latest.get() + 1;
        self.latest.set(mine);
        self.checking.set(true);
        self.spin.set(Some((Instant::now(), f32::INFINITY)));
        self.redraw(Act::Refresh);
        self.animate();
        let request = self.request.borrow().trim().to_string();
        let chosen = self.chosen.borrow().clone();
        let asking = !request.is_empty();
        // A repeated check keeps the old answer in sight until there is a new one.
        if asking && !self.rows.borrow().iter().any(|r| r.asked) || self.said.borrow().is_empty() {
            self.say(t("Checking\u{2026}"));
        }
        if !asking && self.rows.borrow().iter().any(|r| r.asked) {
            self.rows.borrow_mut().retain(|r| !r.asked);
            self.layout();
        }
        let small = self.s(24.0);
        let large = self.s(28.0);
        checks::retry_stuck();
        std::thread::spawn(move || {
            // Reads the icons here, so the window never waits for the disk.
            let warm = |thing: &Thing, asked: bool| {
                thing.subject.iter().filter_map(|s| s.path.as_ref()).for_each(|p| read_icon(p, small));
                thing.holders.iter().filter_map(|h| h.path.as_ref()).for_each(|p| read_icon(p, if asked { large } else { small }));
            };
            let mut understood = true;
            if asking {
                let running = Running::now();
                let query = chosen.map(Query::Uses).or_else(|| checks::understand(&request, &running));
                understood = query.is_some();
                let answer = query.map(|q| checks::run(&q, &running)).transpose();
                if let Ok(Some(thing)) = &answer {
                    warm(thing, true);
                }
                with(move |w| w.answer(mine, answer));
            }
            let things = checks::everything();
            things.iter().flatten().for_each(|thing| warm(thing, false));
            with(move |w| w.everything(mine, things, understood));
        });
    }

    fn row(&self, thing: Thing, asked: bool) -> Row {
        let id = self.next_row.get();
        self.next_row.set(id + 1);
        let now = Instant::now();
        let zero = RECT::default();
        Row { id, open: vec![false; thing.holders.len()], thing, asked, born: now, pulled: None, place: zero, cable: zero, middle: 0, ends: vec![], items: vec![] }
    }

    /// The arrows finish the turn they are in, so even a quick check that finds nothing new shows that it ran.
    fn checked(&self) {
        self.checking.set(false);
        self.spin.set(self.spin.get().map(|(since, _)| (since, (since.elapsed().as_secs_f32() / TURN).ceil() * TURN)));
        self.redraw(Act::Refresh);
    }

    fn failed(&self, error: &str) {
        self.latest.set(self.latest.get() + 1);
        self.checked();
        self.say(&f("That check didn't work: {0}", &[error]));
    }

    fn answer(&self, ticket: u32, answer: Result<Option<Thing>, String>) {
        if ticket != self.latest.get() {
            return;
        }
        match answer {
            Err(error) => self.failed(&error),
            Ok(thing) => {
                if let Some(thing) = &thing {
                    self.conclude(headline(thing));
                }
                let first = !self.rows.borrow().iter().any(|r| r.asked);
                let show = || {
                    let row = thing.map(|t| self.row(t, true));
                    let mut rows = self.rows.borrow_mut();
                    rows.retain(|r| !r.asked);
                    rows.splice(0..0, row);
                    drop(rows);
                    self.to_top();
                    self.layout();
                };
                if first {
                    self.smoothly(self.frame.get()[0].bottom, show);
                } else {
                    show();
                }
                self.animate();
            }
        }
    }

    fn everything(&self, ticket: u32, things: Result<Vec<Thing>, String>, understood: bool) {
        if ticket != self.latest.get() {
            return;
        }
        let mut things = match things {
            Ok(things) => things,
            Err(error) => return self.failed(&error),
        };
        things.sort_by_key(|t| (kind(t), t.holders.is_empty()));
        let same = self.rows.borrow().iter().filter(|r| !r.asked).map(|r| &r.thing).eq(&things);
        // New rows are empty until the next layout, so when nothing changed the old ones stay.
        if !same {
            // A row that is still there stays the same row: its buttons are kept, and so is what was unfolded.
            let mut old = self.rows.take();
            let mut new: Vec<Row> = old.extract_if(.., |r| r.asked).collect();
            for thing in things {
                let mut row = self.row(thing, false);
                if let Some(at) = old.iter().position(|o| o.thing.query == row.thing.query) {
                    let was = old.swap_remove(at);
                    (row.id, row.born) = (was.id, was.born);
                    for ((open, now), (was_open, before)) in row.open.iter_mut().zip(&row.thing.holders).zip(was.open.iter().zip(&was.thing.holders)) {
                        *open = *was_open && now.name == before.name && !now.more.is_empty();
                    }
                }
                new.push(row);
            }
            self.rows.replace(new);
            self.over.set(0);
        }
        let rows = self.rows.borrow();
        let summary: Vec<String> = rows.iter().map(|r| summary(&r.thing)).collect();
        drop(rows);
        self.checked();
        set_text(self.list, &summary.join(" ")); // the words on the list are only drawn, so this is what a screen reader gets
        if !understood {
            self.conclude(f("\u{201C}{0}\u{201D} isn't a port, a running program, or a file or folder on this PC", &[self.request.borrow().trim()]));
        } else {
            self.count();
        }
        if same {
            unsafe { InvalidateRect(self.list, null(), 0) }; // the same rows, but an icon can be new
            return;
        }
        self.layout();
        self.animate();
        self.hover();
    }

    /// The headline of the list, about the rows that show.
    fn count(&self) {
        if self.checking.get() || self.rows.borrow().iter().any(|r| r.asked) {
            return;
        }
        let shows = |r: &&Row| !r.thing.holders.is_empty() && self.only.get().is_none_or(|only| kind(&r.thing) == only);
        let busy = self.rows.borrow().iter().filter(shows).count();
        self.conclude(match (busy, self.only.get()) {
            (0, Some(only)) => kinds()[only].1.into(), // the page says the rest
            (0, None) => t("Nothing is in use right now").into(),
            (1, _) => t("1 thing is in use").into(),
            (n, _) => f("{0} things are in use", &[&n.to_string()]),
        });
    }

    /// The answer, which comes back after anything else that was said.
    fn conclude(&self, said: String) {
        if *self.said.borrow() != said || get_text(self.status) != said {
            self.say(&said);
        }
        self.said.replace(said);
    }

    fn say(&self, text: &str) {
        announce(self.status, text);
        self.layout_if_taller();
    }

    /// The line above the list only moves things when it wraps.
    fn layout_if_taller(&self) {
        let mut client = RECT::default();
        unsafe { GetClientRect(self.status, &mut client) };
        let need = text_size(&self.fonts.borrow(), Font::Head, &get_text(self.status), client.right).cy;
        if need != client.bottom {
            self.layout();
        }
    }

    fn notice(&self, text: String, label: &'static str, act: OnNotice) {
        announce(self.notice_text, &text);
        self.notice.replace(Some(Notice { text, label, act }));
        if self.page.get() == Page::Settings {
            self.act(Act::Settings); // or nobody would see it
        }
        self.layout();
    }

    fn hide_notice(&self) {
        self.notice.replace(None);
        self.layout();
    }

    // ---- Buttons ----

    fn act(&self, act: Act) {
        match act {
            Act::Mark => {
                unsafe { SetFocus(self.question) };
                self.say(t("Drag the port icon onto a window, or type a program's name here."));
            }
            Act::PickFile | Act::PickFolder => {
                let folder = act == Act::PickFolder;
                if let Some(path) = pick(self.window, folder, if folder { t("Which folder is in use?") } else { t("Which file is in use?") }) {
                    self.ask(&path);
                }
            }
            Act::Refresh if self.checking.get() => {}
            Act::Refresh => self.check(),
            Act::Kind(i) => {
                let next = (i != EVERY && self.only.get() != Some(i)).then_some(i);
                if next != self.only.get() {
                    self.smoothly(self.frame.get()[2].bottom, || {
                        self.only.set(next);
                        self.to_top();
                        self.count();
                        self.layout();
                    });
                }
            }
            Act::All => self.smoothly(self.frame.get()[0].bottom, || {
                self.only.set(None);
                self.to_top();
                self.chosen.take();
                if self.request.take().is_empty() {
                    self.count();
                    self.layout();
                } else {
                    set_text(self.question, "");
                    self.say(t("Checking\u{2026}"));
                    self.check();
                }
                self.focus();
            }),
            Act::Minimize => unsafe { _ = ShowWindow(self.window, SW_MINIMIZE) },
            Act::Shut => unsafe { _ = PostMessageW(self.window, WM_CLOSE, 0, 0) },
            Act::Settings => {
                let open = self.page.get() == Page::Settings;
                self.smoothly(self.s(TITLE), || {
                    self.page.set(if open { Page::List } else { Page::Settings });
                    self.to_top();
                    self.layout();
                    self.focus();
                });
                if open {
                    self.check(); // the page took the place of the list
                }
            }
            Act::Theme(i) => self.smoothly(0, || {
                settings::remember("Theme", i);
                read_theme();
                tray::follow_theme();
                self.layout();
            }),
            Act::Glance(how) => self.smoothly(self.s(TITLE), || {
                tray::show_widget(how);
                self.layout();
            }),
            Act::InMenu => self.smoothly(self.s(TITLE), || {
                settings::put_in_right_click_menu(!settings::in_right_click_menu());
                self.layout();
            }),
            Act::WithWindows => self.smoothly(self.s(TITLE), || {
                start_with_windows(!settings::starts_with_windows());
                self.layout();
            }),
            Act::Notice => {
                let act = self.notice.borrow().as_ref().map(|n| n.act.clone());
                match act {
                    Some(OnNotice::StopWaiting) => AWAITED.store(0, SeqCst),
                    Some(OnNotice::OpenAgain(path)) => _ = launch(&path, "open", ""),
                    _ => {}
                }
                self.hide_notice();
            }
            Act::Details(row, holder) => self.smoothly(self.corner.get().y, || {
                self.change(row, |r| {
                    if let Some(open) = r.open.get_mut(holder) {
                        *open = !*open;
                    }
                })
            }),
            Act::Close(row, holder) => {
                if let Some(h) = self.holder(row, holder) {
                    let Some(thing) = self.thing(row) else { return };
                    let (title, how, yes, look) = if h.has_window {
                        (f("Close {0}?", &[&h.name]), t("All its windows close. If something isn't saved, it can still ask you."), t("Close it"), Look::Strong)
                    } else {
                        (f("Stop {0}?", &[&h.name]), t("It stops at once, and anything it hasn't saved is lost."), t("Stop it"), Look::Danger)
                    };
                    let buttons = vec![(Act::Yes(row, holder, !h.has_window), yes), (Act::Keep(row, holder), t("Leave it open"))];
                    self.prompt(row, holder, Prompt { title, text: format!("{} {how}", at_stake(&thing)), buttons, first: Some(look), ..Default::default() });
                }
            }
            Act::Keep(..) => {
                self.instead.take();
                self.dismiss();
            }
            Act::Quit => unsafe { PostQuitMessage(0) },
            Act::Yes(row, holder, force) => self.close(row, holder, force),
            Act::Mute(row, holder) => {
                if let Some(Holder { target: Some(target), muted: Some(muted), .. }) = self.holder(row, holder) {
                    work(move || checks::mute(&target, !muted), |_| with(|w| w.check()));
                }
            }
            Act::Admin(..) => {
                self.dismiss();
                self.restart_as_admin();
            }
            Act::Eject(row) => {
                if let Some((letter, name)) = self.thing(row).and_then(|t| Some((t.drive()?, t.title))) {
                    self.say(&f("Ejecting {0}\u{2026}", &[&name]));
                    work(
                        move || drives::eject(letter),
                        move |result| {
                            with(move |w| match result {
                                Ok(()) => {
                                    w.tell(f("{0} is ejected. You can unplug it now.", &[&name]));
                                    w.check();
                                }
                                Err(problem) => w.say(problem),
                            })
                        },
                    );
                }
            }
            Act::Wait(row) => {
                let then = if self.thing(row).is_some_and(|t| t.drive().is_some()) { Then::Eject } else { Then::Tell };
                self.wait_for(row, then);
            }
            Act::Later(row) => {
                let Some(thing) = self.thing(row) else { return };
                let buttons = vec![(Act::AskDelete(row), t("Delete it\u{2026}")), (Act::Move(row), t("Move it\u{2026}")), (Act::AskName(row), t("Rename it\u{2026}")), (Act::Keep(row, SUBJECT), t("Leave it as it is"))];
                self.prompt(row, SUBJECT, Prompt { title: f("What should happen to {0} when it's free?", &[&thing.title]), buttons, ..Default::default() });
            }
            Act::AskDelete(row) => {
                let Some(thing) = self.thing(row) else { return };
                let mut text = match thing.query {
                    Query::Folder(_) => f("As soon as nothing uses it, {0} goes there with everything in it. You can restore it from there.", &[&thing.title]),
                    _ => f("As soon as nothing uses it, {0} goes there. You can restore it from there.", &[&thing.title]),
                };
                if let Query::File(path) | Query::Folder(path) = &thing.query {
                    if !drives::has_recycle_bin(path) {
                        text = f("The drive that {0} is on may not have a Recycle Bin. Then Windows asks you again before it is gone for good.", &[&thing.title]);
                    }
                }
                let buttons = vec![(Act::Delete(row), t("Delete it when it's free")), (Act::Keep(row, SUBJECT), t("Leave it as it is"))];
                self.prompt(row, SUBJECT, Prompt { title: f("Move {0} to the Recycle Bin?", &[&thing.title]), text, buttons, first: Some(Look::Danger), ..Default::default() });
            }
            Act::Delete(row) => self.wait_for(row, Then::Delete),
            Act::Move(row) => {
                if let Some(folder) = pick(self.front(), true, t("Where should it go?")) {
                    self.wait_for(row, Then::Move(folder));
                }
            }
            Act::AskName(row) => {
                if let Some(thing) = self.thing(row) {
                    let name = thing.file_name();
                    let buttons = vec![(Act::Rename(row), t("Rename it when it's free")), (Act::Keep(row, SUBJECT), t("Leave it as it is"))];
                    self.prompt(row, SUBJECT, Prompt { title: f("New name for {0}", &[&thing.title]), buttons, first: Some(Look::Strong), field: Some(name.into()), ..Default::default() });
                    if let Some(field) = self.window_of(Act::NewName(row)) {
                        // The part before ".txt" is what people change.
                        let folder = matches!(thing.query, Query::Folder(_));
                        let end = name.rfind('.').filter(|&dot| dot > 0 && !folder).unwrap_or(name.len());
                        unsafe {
                            SetFocus(field);
                            SendMessageW(field, EM_SETSEL, 0, name[..end].encode_utf16().count() as LPARAM);
                        }
                    }
                }
            }
            Act::NewName(row) | Act::Rename(row) => {
                let (Some(field), Some(thing)) = (self.window_of(Act::NewName(row)), self.thing(row)) else { return };
                let name = get_text(field).trim().to_string();
                if name == thing.file_name() || !is_valid_name(&name) {
                    let problem = t("Type a different name, without any of these: \\ / : * ? \" < > |");
                    if let Some(dialog) = &mut *self.dialog.borrow_mut() {
                        dialog.prompt.problem = problem;
                    }
                    self.layout();
                    speak(self.front(), problem);
                    unsafe { SetFocus(field) };
                    return;
                }
                self.wait_for(row, Then::Rename(name));
            }
            Act::Instead(row) => {
                AWAITED.store(0, SeqCst);
                if let Some(then) = self.instead.take() {
                    self.wait_for(row, then);
                }
            }
            Act::Option(i) => {
                let mut options = self.options.get();
                options[i] = !options[i];
                self.options.set(options);
                self.layout();
            }
            Act::Start => {
                settings::remember("Welcomed", 1);
                let [menu, startup] = self.options.get();
                if menu {
                    settings::put_in_right_click_menu(true);
                }
                if startup {
                    start_with_windows(true);
                }
                self.smoothly(0, || {
                    self.page.set(Page::List);
                    self.to_top();
                    self.layout();
                    self.focus();
                });
                self.check();
            }
            Act::Fact(..) => {}
        }
    }

    fn press(&self, button: HWND) {
        let act = self.controls.borrow().iter().find(|c| c.window == button).map(|c| c.is.act);
        if let Some(act) = act {
            self.act(act);
        }
    }

    pub fn open_settings(&self) {
        if self.page.get() == Page::List {
            self.act(Act::Settings);
        }
    }

    fn thing(&self, row: u32) -> Option<Thing> {
        self.rows.borrow().iter().find(|r| r.id == row).map(|r| r.thing.clone())
    }

    fn holder(&self, row: u32, holder: usize) -> Option<Holder> {
        let thing = self.thing(row)?;
        if holder == SUBJECT {
            thing.subject
        } else {
            thing.holders.get(holder).cloned()
        }
    }

    fn change(&self, row: u32, change: impl FnOnce(&mut Row)) {
        if let Some(row) = self.rows.borrow_mut().iter_mut().find(|r| r.id == row) {
            change(row);
        }
        self.layout();
    }

    fn prompt(&self, row: u32, holder: usize, prompt: Prompt) {
        self.latest.set(self.latest.get() + 1); // a check still running must not change the rows under the question
        if self.checking.replace(false) {
            self.missed.set(true);
        }
        if let Some(path) = self.holder(row, holder).and_then(|h| h.path) {
            read_icon(&path, self.s(32.0));
        }
        let old = self.dialog.take().map(|d| (d.window, d.veil, d.behind, d.born));
        let (window, veil, behind, born) = old.unwrap_or_else(|| unsafe {
            let behind = self.snapshot().frosted();
            let veil = create(DIALOG, "", WS_POPUP, WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, self.window);
            let window = create(DIALOG, "", WS_POPUP | WS_CLIPCHILDREN, WS_EX_CONTROLPARENT | WS_EX_LAYERED, veil);
            for window in [veil, window] {
                DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &DWMWCP_ROUND as *const _ as _, 4);
            }
            DwmSetWindowAttribute(window, DWMWA_BORDER_COLOR as u32, &bgr(theme().edge) as *const _ as _, 4);
            (window, veil, behind, if self.moves { Instant::now() } else { Instant::now() - Duration::from_secs(1) })
        });
        set_text(window, &prompt.title);
        let text = prompt.text.clone();
        self.dialog.replace(Some(Dialog { window, veil, behind, born, row, holder, prompt, items: vec![] }));
        self.layout();
        if let Some(dialog) = &*self.dialog.borrow() {
            dialog.appear();
        }
        unsafe {
            ShowWindow(veil, SW_SHOWNOACTIVATE);
            ShowWindow(window, SW_SHOW);
            EnableWindow(self.window, 0);
            SetForegroundWindow(window);
        }
        self.animate();
        speak(window, &text); // the title is read by itself

        // The harmless answer is the one Enter picks.
        if let Some(keep) = self.window_of(Act::Keep(row, holder)) {
            unsafe { SetFocus(keep) };
        }
    }

    /// Quitting would drop the job without a word.
    pub fn ask_to_quit(&self, name: &str) {
        let buttons = vec![(Act::Quit, t("Quit anyway")), (Act::Keep(0, SUBJECT), t("Keep waiting"))];
        self.prompt(0, SUBJECT, Prompt { title: f("Stop waiting for {0}?", &[name]), text: t("If you quit now, nothing will happen to it.").into(), buttons, first: Some(Look::Strong), ..Default::default() });
    }

    // ---- Closing ----

    fn close(&self, row: u32, holder: usize, force: bool) {
        let (Some(thing), Some(held)) = (self.thing(row), self.holder(row, holder)) else { return };
        let Some(target) = held.target.clone() else { return };
        self.dismiss();
        self.say(&f("Closing {0}\u{2026}", &[&held.name]));
        let (query, looking_for) = (thing.query.clone(), held.clone());
        let job = move || -> Result<bool, u32> {
            if force {
                force_close(&target)?;
            } else {
                ask_to_close(&target);
            }
            for _ in 0..5 {
                sleep(Duration::from_millis(400));
                if checks::run(&query, &Running::now()).is_ok_and(|now| !now.still_has(&looking_for)) {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        work(job, move |result| {
            with(move |w| {
                let name = &held.name;
                if !matches!(result, Ok(true)) {
                    w.say(&w.said.borrow().clone());
                }
                // A check may have changed the list meanwhile, and a question must be about the program it names.
                let now = w.thing(row).and_then(|t| if holder == SUBJECT { t.subject.filter(|s| s.is(&held)).map(|_| SUBJECT) } else { t.holders.iter().position(|h| h.is(&held)) });
                match result {
                    Ok(true) => w.closed(row, holder, held),
                    Ok(false) if force => w.tell(f("{0} is still using it. Restarting your PC will free it.", &[name])),
                    Ok(false) => {
                        let Some(holder) = now else { return };
                        let (title, text) = (f("Force {0} to close?", &[name]), t("It is still open, and may be asking you to save. If you force it, everything you haven't saved in it is lost.").into());
                        w.prompt(
                            row,
                            holder,
                            Prompt { title, text, first: Some(Look::Danger), buttons: vec![(Act::Yes(row, holder, true), t("Force it to close")), (Act::Keep(row, holder), t("Leave it open"))], ..Default::default() },
                        )
                    }
                    Err(ERROR_ACCESS_DENIED) if !checks::is_admin() => {
                        let Some(holder) = now else { return };
                        let buttons = vec![(Act::Admin(row, holder), t("Check as administrator")), (Act::Keep(row, holder), t("Leave it open"))];
                        w.prompt(row, holder, Prompt { title: f("Only an administrator can close {0}.", &[name]), buttons, first: Some(Look::Strong), ..Default::default() })
                    }
                    Err(error) => w.tell(f("Couldn't close it: {0}", &[&checks::message(error)])),
                }
            })
        });
    }

    /// Pulls the plug out, then checks again.
    fn closed(&self, row: u32, holder: usize, held: Holder) {
        self.change(row, |r| r.pulled = Some((holder, Instant::now())));
        self.animate();
        if let (true, Some(path), false) = (held.has_window, held.path, checks::is_admin()) {
            self.notice(f("{0} is closed.", &[&held.name]), t("Open it again"), OnNotice::OpenAgain(path));
        }
        let pause = if self.moves { 520 } else { 0 };
        work(move || sleep(Duration::from_millis(pause)), |_| with(|w| w.check()));
    }

    /// Looks every few seconds until nothing holds it, then does what was asked.
    fn wait_for(&self, row: u32, then: Then) {
        static TICKETS: AtomicU32 = AtomicU32::new(0);
        let Some(thing) = self.thing(row) else { return };
        if AWAITED.load(SeqCst) != 0 {
            let title = f("Stop waiting for {0}?", &[&self.awaited.borrow()]);
            let text = t("Only one thing can wait at a time. Nothing will happen to that one if you go on.").into();
            let buttons = vec![(Act::Instead(row), t("Wait for this instead")), (Act::Keep(row, SUBJECT), t("Keep waiting"))];
            self.instead.replace(Some(then));
            return self.prompt(row, SUBJECT, Prompt { title, text, buttons, first: Some(Look::Strong), ..Default::default() });
        }
        self.awaited.replace(thing.title.clone());
        let ticket = TICKETS.fetch_add(1, SeqCst) + 1;
        AWAITED.store(ticket, SeqCst);
        self.dismiss();
        self.say(&self.said.borrow().clone());
        self.notice(then.waiting(&thing.title), t("Stop waiting"), OnNotice::StopWaiting);
        let gone = matches!(then, Then::Delete | Then::Move(_) | Then::Rename(_));
        let places = then.places(&thing);
        std::thread::spawn(move || {
            let message = loop {
                sleep(Duration::from_millis(2500));
                if AWAITED.load(SeqCst) != ticket {
                    return;
                }
                match checks::run(&thing.query, &Running::now()) {
                    Err(error) => break f("Stopped waiting for {0}: {1}", &[&thing.title, &error]),
                    Ok(now) if !now.holders.is_empty() => {}
                    // Checked once more, because "Stop waiting" may have been pressed during the check.
                    Ok(_) if AWAITED.load(SeqCst) != ticket => return,
                    Ok(_) => break then.run_there(&thing, &places),
                }
            };
            with(move |w| {
                if AWAITED.compare_exchange(ticket, 0, SeqCst, SeqCst).is_err() {
                    return;
                }
                let hidden = unsafe { IsWindowVisible(w.window) } == 0;
                if hidden && !alone() {
                    tray::notify(&message);
                    unsafe { DestroyWindow(w.window) };
                    return;
                }
                if hidden {
                    show("");
                }
                w.tell(message);
                if gone {
                    // It isn't where the question says any more.
                    set_text(w.question, "");
                    w.request.take();
                }
                w.check();
            });
        });
    }

    fn restart_as_admin(&self) {
        let mut question = self.request.borrow().trim().replace('"', ""); // a quote would end the argument early
        if question.ends_with('\\') {
            question.push('\\'); // or it would swallow the closing quote
        }
        let arguments = if question.is_empty() { "--admin".into() } else { format!("--admin \"{question}\"") };
        if launch(&settings::exe(), "runas", &arguments) {
            unsafe { SendMessageW(self.window, WM_CLOSE, 0, 0) }; // not destroyed, in case it still waits for something
        }
    }

    /// The name of what it waits for.
    pub fn waiting(&self) -> Option<String> {
        (AWAITED.load(SeqCst) != 0).then(|| self.awaited.borrow().clone())
    }

    // ---- Messages ----

    fn message(&self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        unsafe {
            match message {
                WM_PAINT => self.paint_frame(),
                WM_ERASEBKGND => return Some(1),
                // Without the button, another program can still ask for it.
                WM_SIZE if w == SIZE_MAXIMIZED as WPARAM => _ = ShowWindow(self.window, SW_RESTORE),
                WM_SIZE => {
                    self.curtain.take();
                    self.layout();
                }
                FRAME => self.tick(),
                WM_TIMER if w == FORGET => {
                    KillTimer(self.window, FORGET);
                    self.forget();
                    self.scratch.take();
                }
                WM_ACTIVATE => {
                    if w & 0xFFFF != 0 {
                        self.layout(); // the widget or the right-click menu may have been changed from the tray
                        return None;
                    }
                }
                WM_GETMINMAXINFO => {
                    let info = &mut *(l as *mut MINMAXINFO);
                    info.ptMinTrackSize = POINT { x: self.s(684.0), y: self.s(420.0) };
                    info.ptMaxTrackSize.x = self.s(860.0); // wider, and the lines fall apart
                }
                WM_NCCALCSIZE if w != 0 => {
                    // The title bar's place is ours; the edges stay, so the window can still be resized and keeps its shadow.
                    let place = l as *mut RECT;
                    let top = (*place).top;
                    let result = DefWindowProcW(self.window, message, w, l);
                    (*place).top = top;
                    return Some(result);
                }
                WM_NCHITTEST => {
                    let hit = DefWindowProcW(self.window, message, w, l);
                    let edges = HTLEFT..=HTBOTTOMRIGHT;
                    if hit <= 0 || edges.contains(&(hit as u32)) && hit as u32 != HTTOP {
                        return Some(hit);
                    }
                    let mut at = low_high(l);
                    ScreenToClient(self.window, &mut at);
                    // Everything between the buttons moves the window.
                    return Some(if at.y < self.s(5.0) { HTTOP } else { HTCAPTION } as LRESULT);
                }
                WM_DPICHANGED => {
                    self.dismiss();
                    self.scale.set((w & 0xFFFF) as f32 / 96.0);
                    self.fonts.replace(Rc::new(Fonts::new(self.scale.get())));
                    self.use_fonts();
                    free_icons();
                    for control in self.controls.take().into_iter().chain(self.parked.take()) {
                        DestroyWindow(control.window); // made again with the new font
                    }
                    let p = &*(l as *const RECT);
                    SetWindowPos(self.window, null_mut(), p.left, p.top, p.right - p.left, p.bottom - p.top, SWP_NOZORDER | SWP_NOACTIVATE);
                    self.layout();
                    self.check(); // reads the icons again at the new size
                }
                WM_DROPFILES => {
                    self.dismiss();
                    // Not with DragQueryFileW: any program can send this, and Windows reads where the sender says, also outside the block.
                    let (block, size) = (GlobalLock(w as HGLOBAL) as *const u8, GlobalSize(w as HGLOBAL));
                    let path = if block.is_null() { None } else { first_dropped(std::slice::from_raw_parts(block, size)) };
                    GlobalUnlock(w as HGLOBAL);
                    DragFinish(w as HDROP);
                    if let Some(path) = path {
                        SetForegroundWindow(self.window);
                        self.ask(&path);
                    }
                }
                WM_COPYDATA => {
                    let question = tray::received(l);
                    later(move || if alone() { propose(&question) } else { show(&question) });
                    return Some(1);
                }
                WM_MOUSEWHEEL => self.wheel(w),
                WM_SETFOCUS => self.focus(),
                WM_CLOSE => {
                    self.latest.set(self.latest.get() + 1);
                    self.checking.set(false); // its answer no longer counts, and nothing may move out of sight
                    self.spin.set(None);
                    if AWAITED.load(SeqCst) != 0 {
                        ShowWindow(self.window, SW_HIDE); // still waiting for something to be free, so stay out of sight until it is
                    } else {
                        DestroyWindow(self.window);
                    }
                }
                WM_DESTROY => {
                    AWAITED.store(0, SeqCst);
                    self.stop_dragging();
                    MAIN.set(None);
                    free_icons();
                    if alone() {
                        PostQuitMessage(0);
                    }
                }
                _ => return self.child_message(message, w, l),
            }
        }
        Some(0)
    }

    /// Messages that buttons and texts send to the window they are in.
    unsafe fn child_message(&self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match message {
            WM_COMMAND if l as HWND == self.question => match (w >> 16) as u32 {
                EN_CHANGE => _ = InvalidateRect(self.question, null(), 1),
                EN_SETFOCUS | EN_KILLFOCUS => {
                    self.forget();
                    InvalidateRect(self.window, &self.frame.get()[0], 0);
                }
                _ => {}
            },
            WM_COMMAND if (w >> 16) as u32 == BN_CLICKED => {
                // Afterwards, because a press often removes its own button, and Windows still writes into that when this returns.
                with(move |w| w.press(l as HWND));
            }
            WM_DRAWITEM => {
                let draw = &*(l as *const DRAWITEMSTRUCT);
                match draw.hwndItem {
                    window if window == self.status => self.draw_line(draw, Font::Head),
                    window if window == self.notice_text => self.draw_line(draw, Font::Body),
                    _ => self.draw_button(draw),
                }
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
                // Whatever Windows writes in lies in a well.
                SetBkColor(w as HDC, bgr(theme().well));
                SetTextColor(w as HDC, bgr(theme().text));
                return Some(self.well.get() as LRESULT);
            }
            _ => return None,
        }
        Some(0)
    }

    fn dialog_message(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match message {
            WM_PAINT => self.paint_dialog(window),
            WM_ERASEBKGND => return Some(1),
            WM_CLOSE => self.act(Act::Keep(0, SUBJECT)),
            // A press next to the question leaves everything as it is.
            WM_LBUTTONUP if window != self.front() => self.act(Act::Keep(0, SUBJECT)),
            _ => return unsafe { self.child_message(message, w, l) },
        }
        Some(0)
    }

    fn wheel(&self, w: WPARAM) {
        let now = self.scroll.get();
        let (at, to, last) = self.glide.get().unwrap_or((now as f32, now, Instant::now()));
        let to = (to - (w >> 16) as i16 as i32 * self.s(68.0) / 120).clamp(0, self.most_scroll());
        if self.moves {
            self.glide.set(Some((at, to, last)));
            self.animate();
        } else {
            self.scroll_to(to);
            self.hover();
        }
    }

    fn list_message(&self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let at = low_high(l);
        unsafe {
            match message {
                WM_PAINT => self.paint_list(),
                WM_ERASEBKGND => return Some(1),
                WM_MOUSEWHEEL => self.wheel(w),
                WM_LBUTTONDOWN => {
                    let mut client = RECT::default();
                    GetClientRect(self.list, &mut client);
                    if let (Some((top, high)), true) = (self.thumb(), at.x > client.right - self.s(12.0)) {
                        if at.y < top || at.y > top + high {
                            let view = self.list_height();
                            self.scroll_to(self.scroll.get() + if at.y < top { -view } else { view });
                        } else {
                            self.scrolling.set(Some((at.y, self.scroll.get())));
                            SetCapture(self.list);
                        }
                    }
                }
                WM_MOUSEMOVE => {
                    if let (Some((from, scroll)), Some((_, high))) = (self.scrolling.get(), self.thumb()) {
                        self.scroll_to(scroll + (at.y - from) * self.most_scroll() / (self.list_height() - high).max(1));
                    } else {
                        track(self.list);
                        self.hover();
                    }
                }
                WM_MOUSELEAVE => self.hover(),
                WM_LBUTTONUP => _ = ReleaseCapture(),
                WM_CAPTURECHANGED => self.scrolling.set(None),
                _ => return self.child_message(message, w, l),
            }
        }
        Some(0)
    }

    /// Returns true when the button itself shouldn't see the message.
    fn button_message(&self, button: HWND, message: u32, l: LPARAM) -> bool {
        let mark = self.window_of(Act::Mark) == Some(button);
        unsafe {
            match message {
                WM_MOUSEMOVE => {
                    if self.hot.replace(button) != button {
                        InvalidateRect(button, null(), 0);
                        track(button);
                    }
                    self.hover();
                    if mark {
                        self.drag_mark(button, low_high(l));
                    }
                }
                WM_MOUSELEAVE => {
                    if self.hot.get() == button {
                        self.hot.set(null_mut());
                    }
                    InvalidateRect(button, null(), 0);
                    self.hover();
                }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    self.keyboard.set(false);
                    if mark {
                        self.grabbed.set(Some(low_high(l)));
                    }
                }
                WM_LBUTTONUP if mark => {
                    if self.stop_dragging() {
                        ReleaseCapture();
                        self.drop_mark(low_high(l), button);
                        return true;
                    }
                }
                WM_CAPTURECHANGED if mark => _ = self.stop_dragging(),
                WM_SETCURSOR => {
                    SetCursor(LoadCursorW(null_mut(), if mark { IDC_SIZEALL } else { IDC_HAND }));
                    return true;
                }
                WM_ERASEBKGND => return true,
                WM_SETFOCUS => self.bring_into_view(button),
                _ => {}
            }
        }
        false
    }
}

impl Drop for MainWindow {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.well.get()) };
    }
}

/// Words and pictures that lie `up` higher than where they are placed.
fn draw_items<'a>(dc: HDC, fonts: &Fonts, items: impl Iterator<Item = &'a Item>, up: i32) {
    for item in items {
        match item {
            Item::Words { place, font, colour, text, flags } => {
                let place = RECT { top: place.top - up, bottom: place.bottom - up, ..*place };
                if unsafe { RectVisible(dc, &place) } != 0 {
                    draw_text(dc, fonts, *font, *colour, text, place, *flags);
                }
            }
            Item::Field { .. } | Item::Pane { .. } | Item::Surface { .. } => {}
            Item::Picture { x, y, size, path } => unsafe {
                let place = rect(*x, *y - up, *size, *size);
                if RectVisible(dc, &place) == 0 {
                    continue;
                }
                let picture = if path.is_empty() { null_mut() } else { ready_icon(path, *size) };
                if picture.is_null() {
                    draw_text(dc, fonts, Font::Icon, theme().text, "\u{E7C3}", place, DT_SINGLELINE | DT_CENTER | DT_VCENTER);
                } else {
                    DrawIconEx(dc, *x, *y - up, picture, *size, *size, 0, null_mut(), DI_NORMAL);
                }
            },
        }
    }
}

/// What to recognise it by in a question: a few lines about the program, or about the file and who has it.
fn facts(thing: &Thing, held: Option<&Holder>) -> Vec<(String, String)> {
    const MOST: usize = 3;
    let mut all: Vec<(String, Vec<String>)> = vec![];
    match held {
        Some(holder) => {
            for fact in &holder.more {
                let value = if fact.numbers.is_empty() { fact.value.replace("\r\n", ", ") } else { fact.numbers.join(", ") };
                match all.iter_mut().find(|a| a.0 == fact.name) {
                    Some(same) => same.1.push(value),
                    None => all.push((fact.name.clone(), vec![value])),
                }
            }
        }
        None => {
            all.push((t("Used by").into(), thing.holders.iter().map(|h| h.name.clone()).collect()));
            if let Query::File(path) | Query::Folder(path) = &thing.query {
                all.push((t("Path").into(), vec![path.clone()]));
            }
        }
    }
    let mut lines = vec![];
    for (name, values) in all.into_iter().filter(|a| !a.1.is_empty()) {
        let more = values.len().saturating_sub(MOST);
        for (i, value) in values.into_iter().take(MOST).enumerate() {
            lines.push((if i == 0 { name.clone() } else { String::new() }, value));
        }
        if more > 0 {
            lines.push((String::new(), f("and {0} more", &[&more.to_string()])));
        }
    }
    lines
}

/// True in the window that runs as administrator next to the tray copy.
fn alone() -> bool {
    let mut name = [0u16; 64];
    unsafe { GetClassNameW(crate::hub(), name.as_mut_ptr(), 64) };
    narrow(&name) == HUB
}

/// Closing asks the program first; stopping can lose something.
fn firm(holder: &Holder) -> Look {
    if holder.has_window {
        Look::Strong
    } else {
        Look::Danger
    }
}

fn verb(holder: &Holder) -> &'static str {
    if holder.has_window {
        t("Close")
    } else {
        t("Stop")
    }
}

/// Windows can refuse this for a Store app when the user once switched it off in Settings, so it opens the right page.
pub fn start_with_windows(on: bool) {
    if !settings::start_with_windows(on) {
        launch("ms-settings:startupapps", "open", "");
    }
}

/// The name above a row's part of the list. What was asked needs none: the answer is right above it.
fn section(row: &Row) -> &'static str {
    match row.thing.wire {
        _ if row.asked => "",
        Wire::Privacy => t("Privacy"),
        Wire::Files => t("Drives"),
        Wire::Power => t("Sound and sleep"),
        Wire::Ports => t("Ports"),
    }
}

/// The answer in one line.
fn headline(thing: &Thing) -> String {
    let (name, count) = (&thing.title, thing.holders.len().to_string());
    match (&thing.query, thing.holders.len()) {
        (Query::Uses(_), 0) if thing.subject.is_none() => f("{0} isn't running", &[name]),
        (Query::Uses(_), 0) => f("{0} isn't using anything of yours", &[name]),
        (Query::Uses(_), 1) => f("{0} is using 1 thing", &[name]),
        (Query::Uses(_), _) => f("{0} is using {1} things", &[name, &count]),
        (_, 0) if thing.needs_admin => f("Found nothing that uses {0}", &[name]),
        (_, 0) => f("Nothing is using {0}", &[name]),
        (_, 1) => f("{0} is using {1}", &[&thing.holders[0].name, name]),
        _ => f("{0} programs are using {1}", &[&count, name]),
    }
}

/// What closing the program would cut off.
fn at_stake(thing: &Thing) -> String {
    match thing.query {
        Query::Ports(_) => f("Anything connected to {0} is cut off.", &[format!("{} {}", thing.title, thing.subtitle).trim()]),
        Query::Camera | Query::Microphone | Query::Location | Query::Screen => f("It is using this now: {0}. A call or recording would end.", &[&thing.title]),
        Query::Sound => t("The sound it plays stops.").into(),
        Query::Sleep => t("After that, your PC can go to sleep again.").into(),
        Query::Uses(_) => match &thing.holders[..] {
            [] => String::new(),
            [one] => f("It is using {0}.", &[&one.name]),
            [one, rest @ ..] => f("It is using {0} and {1} more.", &[&one.name, &rest.len().to_string()]),
        },
        _ => f("It is using {0}.", &[&thing.title]),
    }
}

/// One row in words.
fn summary(thing: &Thing) -> String {
    let who: Vec<String> = thing.holders.iter().map(|h| if h.detail.is_empty() { h.name.clone() } else { format!("{}, {}", h.name, h.detail) }).collect();
    format!("{} {}: {}.", thing.title, thing.subtitle, if who.is_empty() { thing.free.clone() } else { who.join("; ") })
}

/// Shows text and has a screen reader say it.
fn announce(window: HWND, text: &str) {
    set_text(window, text);
    unsafe { InvalidateRect(window, null(), 0) };
    unsafe { NotifyWinEvent(EVENT_OBJECT_LIVEREGIONCHANGED, window, OBJID_CLIENT, 0) };
}

/// Has a screen reader say something that is already on the screen elsewhere.
fn speak(window: HWND, text: &str) {
    unsafe {
        let mut provider = null_mut();
        if UiaHostProviderFromHwnd(window, &mut provider) >= 0 && !provider.is_null() {
            let provider = Com(provider);
            let (text, id) = (SysAllocString(wide(text).as_ptr()), SysAllocString(wide("question").as_ptr()));
            UiaRaiseNotificationEvent(provider.0, NotificationKind_Other, NotificationProcessing_ImportantMostRecent, text, id);
            SysFreeString(text);
            SysFreeString(id);
        }
    }
}

/// A text box has no name of its own.
fn name_for_screen_readers(window: HWND, name: &str) {
    const NAMES: GUID = GUID::from_u128(0xb5f8350b_0548_48b1_a6ee_88bd00b4a5e7);
    const PROPERTIES: GUID = GUID::from_u128(0x6e26e776_04f0_495d_80e4_3330352e3169);
    const NAME: GUID = GUID::from_u128(0x608d3df8_8128_4aa7_a428_f55e49267291);
    let _com = ComThread::start();
    if let Some(names) = Com::create(&NAMES, &PROPERTIES) {
        unsafe { com!(names, 7, HWND, u32, u32, GUID, *const u16)(names.0, window, OBJID_CLIENT as u32, 0, NAME, wide(name).as_ptr()) };
    }
}

fn well() -> HBRUSH {
    unsafe { CreateSolidBrush(bgr(theme().well)) }
}

fn colour_title_bar(window: HWND) {
    for (attribute, value) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, theme().dark as u32), (DWMWA_CAPTION_COLOR, bgr(theme().ground))] {
        unsafe { DwmSetWindowAttribute(window, attribute as u32, &value as *const _ as _, 4) };
    }
}

fn track(window: HWND) {
    unsafe { TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 }) };
}

/// Returns whether it started.
fn launch(path: &str, how: &str, arguments: &str) -> bool {
    unsafe { ShellExecuteW(null_mut(), wide(how).as_ptr(), wide(path).as_ptr(), wide(arguments).as_ptr(), null(), SW_SHOWNORMAL) as usize > 32 }
}

/// The first path in a block of dropped files: where the paths start, a point, two numbers of which the last says how the text is written, and the paths.
pub fn first_dropped(block: &[u8]) -> Option<String> {
    let number = |at: usize| Some(u32::from_le_bytes(block.get(at..at + 4)?.try_into().ok()?));
    let (start, wide) = (number(0)? as usize, number(16)? != 0);
    let text = block.get(start..).filter(|_| start >= 20)?;
    let path = if wide { narrow(&text.as_chunks().0.iter().map(|&c| u16::from_le_bytes(c)).collect::<Vec<_>>()) } else { String::from_utf8_lossy(text.split(|&c| c == 0).next()?).into_owned() };
    (!path.is_empty()).then_some(path)
}

/// Windows' own window for choosing a file or folder.
fn pick(owner: HWND, folder: bool, title: &str) -> Option<String> {
    const DIALOG: GUID = GUID::from_u128(0xDC1C5A9C_E88A_4DDE_A5A1_60F82A20AEF7);
    const OPEN_DIALOG: GUID = GUID::from_u128(0xD57C7288_D4AD_4768_BE02_9D969532D960);
    // Share aware, or it refuses exactly the files that are in use.
    let options = FOS_FORCEFILESYSTEM | FOS_SHAREAWARE | if folder { FOS_PICKFOLDERS } else { FOS_FILEMUSTEXIST };
    let title = wide(title);
    let _com = ComThread::start();
    unsafe {
        let dialog = Com::create(&DIALOG, &OPEN_DIALOG)?;
        com!(dialog, 9, u32)(dialog.0, options);
        com!(dialog, 17, *const u16)(dialog.0, title.as_ptr());
        if com!(dialog, 3, HWND)(dialog.0, owner) != 0 {
            return None;
        }
        let item = Com::from(|out| com!(dialog, 20, *mut *mut c_void)(dialog.0, out))?;
        let mut path: *mut u16 = null_mut();
        if com!(item, 5, i32, *mut *mut u16)(item.0, SIGDN_FILESYSPATH, &mut path) != 0 {
            return None;
        }
        let length = (0..).take_while(|&i| *path.add(i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(path, length));
        CoTaskMemFree(path.cast());
        Some(text)
    }
}

/// Keys that work anywhere in the window. Returns true when the message is dealt with.
pub fn takes_key(message: &MSG) -> bool {
    let Some(main) = MainWindow::current() else { return false };
    unsafe {
        let front = main.front();
        if message.hwnd != front && IsChild(front, message.hwnd) == 0 {
            return false;
        }
        if front != main.window {
            if message.message == WM_KEYDOWN {
                match message.wParam as VIRTUAL_KEY {
                    VK_ESCAPE => main.act(Act::Keep(0, SUBJECT)),
                    VK_RETURN => main.press(GetFocus()),
                    _ => {
                        main.keyboard.set(true);
                        return IsDialogMessageW(front, message) != 0;
                    }
                }
                return true;
            }
            return IsDialogMessageW(front, message) != 0;
        }
        if message.message == WM_KEYDOWN {
            let focus = GetFocus();
            let page = main.list_height() - main.s(40.0);
            match message.wParam as VIRTUAL_KEY {
                VK_F5 => main.act(Act::Refresh),
                VK_ESCAPE => {
                    if main.stop_dragging() {
                        ReleaseCapture();
                    } else if main.page.get() == Page::Settings {
                        main.act(Act::Settings);
                    } else if main.window_of(Act::All).is_some() || main.only.get().is_some() {
                        main.act(Act::All);
                    } else {
                        PostMessageW(main.window, WM_CLOSE, 0, 0);
                    }
                }
                VK_RETURN if focus == main.question => main.ask(&get_text(main.question)),
                VK_RETURN => main.press(focus),
                VK_UP => main.scroll_to(main.scroll.get() - main.s(68.0)),
                VK_DOWN => main.scroll_to(main.scroll.get() + main.s(68.0)),
                VK_PRIOR => main.scroll_to(main.scroll.get() - page),
                VK_NEXT => main.scroll_to(main.scroll.get() + page),
                key => {
                    if key == VK_TAB {
                        main.keyboard.set(true);
                    }
                    return IsDialogMessageW(main.window, message) != 0;
                }
            }
            return true;
        }
        IsDialogMessageW(main.window, message) != 0
    }
}

thread_local!(static OLD_BUTTON: Cell<isize> = const { Cell::new(0) }; static OLD_QUESTION: Cell<isize> = const { Cell::new(0) });

/// Passes a message on to the way a window worked before we changed it.
unsafe fn before(old: isize, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(old), window, message, w, l)
}

unsafe extern "system" fn main_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let main = MainWindow::current().filter(|m| m.window == window);
    main.and_then(|m| m.message(message, w, l)).unwrap_or_else(|| DefWindowProcW(window, message, w, l))
}

unsafe extern "system" fn list_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let main = MainWindow::current().filter(|m| m.list == window);
    main.and_then(|m| m.list_message(message, w, l)).unwrap_or_else(|| DefWindowProcW(window, message, w, l))
}

unsafe extern "system" fn dialog_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let main = MainWindow::current().filter(|m| m.dialog.try_borrow().is_ok_and(|d| d.as_ref().is_some_and(|d| d.window == window || d.veil == window)));
    main.and_then(|m| m.dialog_message(window, message, w, l)).unwrap_or_else(|| DefWindowProcW(window, message, w, l))
}

unsafe extern "system" fn button_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if MainWindow::current().is_some_and(|m| m.button_message(window, message, l)) {
        return 1;
    }
    // A second quick press is a press like any other.
    before(OLD_BUTTON.get(), window, if message == WM_LBUTTONDBLCLK { WM_LBUTTONDOWN } else { message }, w, l)
}

/// The words in the details. A text box of several lines keeps the wheel for itself, so the list wouldn't scroll under it.
unsafe extern "system" fn words_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_MOUSEWHEEL {
        return SendMessageW(GetParent(window), message, w, l);
    }
    before(OLD_QUESTION.get(), window, message, w, l) // the question is a text box too, so what was there before is the same
}

/// The hint in the empty question box.
unsafe extern "system" fn question_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let result = before(OLD_QUESTION.get(), window, message, w, l);
    if message == WM_PAINT && GetWindowTextLengthW(window) == 0 {
        if let Some(main) = MainWindow::current() {
            let mut client = RECT::default();
            GetClientRect(window, &mut client);
            client.left += main.s(2.0);
            let dc = GetDC(window);
            draw_text(dc, &main.fonts.borrow(), Font::Ask, theme().quiet, t("Drop a file here, or type a port or program"), client, DT_SINGLELINE | DT_END_ELLIPSIS);
            ReleaseDC(window, dc);
        }
    }
    result
}
