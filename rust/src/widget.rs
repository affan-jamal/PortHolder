//! What is in use, at a glance: a small strip that floats above other windows, or a panel at the icon in the taskbar.
use crate::checks::{glance, signals, Query, Thing, Wire};
use crate::lang::{f, t};
use crate::main_window::{create, read_icon, ready_icon};
use crate::paint::*;
use crate::programs::{wide, Holder};
use crate::{later, settings, tray};
use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "WhatsUsingIt-rust.Widget";
const QUIET_AGAIN: usize = 3;
/// How the user wants it, as the settings keep it.
pub const OFF: i32 = 0;
pub const DESKTOP: i32 = 1;
pub const TRAY: i32 = 2;

/// Height of the strip and width of each light in it.
const TALL: f32 = 40.0;
const EACH: f32 = 34.0;
/// The part with dots on its left, to move it by.
const GRIP: f32 = 18.0;
/// The icon of a program in the note.
const ICON: f32 = 20.0;

pub struct Widget {
    window: HWND,
    /// Next to the strip, so the strip itself never moves or changes size. In the taskbar there is only this, as the panel.
    note: HWND,
    in_tray: bool,
    /// When the panel closed, because the click that closes it can be on the icon that opens it.
    closed: Cell<Instant>,
    things: RefCell<Vec<Thing>>,
    /// Which light is explained in words.
    told: Cell<Option<usize>>,
    grabbed: Cell<Option<(i32, i32)>>,
    moved: Cell<bool>,
    stop: Arc<AtomicBool>,
    _drawing: Drawing,
}

thread_local!(static WIDGET: RefCell<Option<Rc<Widget>>> = const { RefCell::new(None) });

/// After Windows switched between light and dark.
pub fn redraw() {
    if let Some(widget) = current() {
        if widget.in_tray {
            widget.tell_tray();
        } else {
            widget.tell(widget.told.get());
        }
    }
}

/// A click on the icon in the taskbar.
pub fn open_panel() {
    if let Some(widget) = current().filter(|w| w.closed.get().elapsed() > Duration::from_millis(300)) {
        widget.panel();
    }
}

fn current() -> Option<Rc<Widget>> {
    WIDGET.with_borrow(|w| w.clone())
}

pub fn wanted() -> i32 {
    settings::get("Widget").unwrap_or(OFF)
}

pub fn show(how: i32) {
    if let Some(old) = WIDGET.take() {
        old.stop.store(true, Relaxed);
        unsafe {
            DestroyWindow(old.note);
            DestroyWindow(old.window);
        }
        if old.in_tray {
            tray::tell(false, String::new());
        }
    }
    if how != DESKTOP && how != TRAY {
        return;
    }
    unsafe {
        // Above others, out of the taskbar, never taking the keyboard.
        let in_tray = how == TRAY;
        let extended = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let window = create(CLASS, "What's using it? widget", WS_POPUP, extended | WS_EX_NOACTIVATE, null_mut());
        let note = create(CLASS, "What's using it? note", WS_POPUP, if in_tray { extended } else { extended | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT }, null_mut()); // clicks pass through the note, not the panel
        let mut area = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut area as *mut _ as _, 0);
        let s = |size: f32| (size * scale_of(window)) as i32;
        let corner = (area.right - s(260.0), area.bottom - s(64.0));
        let mut place = (settings::get("WidgetX").unwrap_or(corner.0), settings::get("WidgetY").unwrap_or(corner.1));
        if MonitorFromPoint(POINT { x: place.0 + s(20.0), y: place.1 + s(20.0) }, MONITOR_DEFAULTTONULL).is_null() {
            place = corner; // that screen is gone
        }
        SetWindowPos(window, null_mut(), place.0, place.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let stop = Arc::new(AtomicBool::new(false));
        let widget = Rc::new(Widget {
            window,
            note,
            in_tray,
            closed: Cell::new(Instant::now() - Duration::from_secs(1)),
            things: Default::default(),
            told: Cell::new(None),
            grabbed: Cell::new(None),
            moved: Cell::new(false),
            stop: stop.clone(),
            _drawing: Drawing::start(),
        });
        WIDGET.set(Some(widget.clone()));
        if !in_tray {
            widget.draw();
            ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        let window = window as isize;
        std::thread::spawn(move || watch(&stop, window));
    }
}

/// Looks every three seconds, but only does the full check when something changed.
fn watch(stop: &AtomicBool, window: isize) {
    let mut last = None;
    while !stop.load(Relaxed) {
        let size = (ICON * scale_of(window as HWND)).round() as i32;
        let now = Some((signals(), size));
        if now != last {
            last = now;
            let things = glance();
            things.iter().flat_map(|t| &t.holders).filter_map(|h| h.path.as_ref()).for_each(|p| read_icon(p, size)); // here, so the note never waits for the disk
            later(move || {
                if let Some(widget) = current() {
                    widget.update(things);
                }
            });
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

/// A drive's light is on while it is plugged in.
fn is_live(thing: &Thing) -> bool {
    !thing.holders.is_empty() || thing.drive().is_some()
}

/// Its icon as in the tabs of the window: filled and in colour while it is in use.
fn light(canvas: &Canvas, thing: &Thing, size: f32, place: [f32; 4]) {
    let (icon, colour) = if is_live(thing) { (filled(thing.glyph), wire(thing.wire)) } else { (thing.glyph, theme().quiet) };
    canvas.words(&icon.to_string(), ICON_FONT, size, solid(colour), place, true);
}

/// The programs in the note: each once, in order, with what it does there.
fn who(thing: &Thing) -> Vec<&Holder> {
    let mut who: Vec<&Holder> = thing.holders.iter().collect();
    who.sort_by_key(|h| (h.name.to_lowercase(), &h.detail));
    who.dedup_by(|a, b| a.name == b.name && a.detail == b.detail);
    who
}

/// One thing and who uses it, in words.
fn said(thing: &Thing) -> String {
    let who = who(thing);
    let mut names: Vec<&str> = who.iter().map(|h| h.name.as_str()).collect();
    names.dedup();
    format!("{}: {}", thing.title, if names.is_empty() { thing.free.clone() } else { names.join(", ") })
}

const ROW: f32 = 30.0;
const HEAD: f32 = 50.0;

/// A thing as it is drawn: its light and name, and a line for each program.
struct Card<'a> {
    thing: &'a Thing,
    who: Vec<&'a Holder>,
    /// How many programs get a line, and the words for the rest.
    shown: usize,
    more: String,
    /// Under the name when there is nothing to list.
    under: String,
    count: String,
    width: f32,
    height: f32,
    scale: f32,
}
impl Card<'_> {
    fn new(thing: &Thing, scale: f32) -> Card<'_> {
        const MOST: usize = 7;
        let who = who(thing);
        let shown = if who.len() > MOST { MOST - 1 } else { who.len() };
        let more = if shown < who.len() { f("and {0} more", &[&(who.len() - shown).to_string()]) } else { String::new() };
        let under = match thing.query {
            Query::Drive(letter) => f("Plugged in as {0}:", &[&letter.to_string()]),
            _ if who.is_empty() => thing.free.clone(),
            _ => String::new(),
        };
        let count = if who.len() > 1 { who.len().to_string() } else { String::new() };
        let list = shown + !more.is_empty() as usize;
        let mut card = Card { thing, who, shown, more, under, count, width: 0.0, height: 0.0, scale };
        let s = |size: f32| size * scale;
        let heading = s(74.0) + card.wide(&thing.title, true, 14.0).max(card.wide(&card.under, false, 12.0)) + card.wide(&card.count, false, 12.0);
        let rows = card.who[..shown].iter().map(|h| s(76.0) + card.wide(&h.name, false, 14.0).min(s(210.0)) + card.wide(&h.detail, false, 12.0));
        card.width = rows.fold(heading, f32::max);
        card.height = s(HEAD + if list > 0 { 8.0 + ROW * list as f32 } else { 0.0 });
        card
    }

    fn wide(&self, text: &str, bold: bool, size: f32) -> f32 {
        if text.is_empty() {
            0.0
        } else {
            Canvas::width_of(text, text_font(bold), size * self.scale) + 2.0 * self.scale
        }
    }

    fn line(&self, i: usize) -> f32 {
        (HEAD + 4.0 + ROW * i as f32) * self.scale
    }

    fn icon(&self, i: usize) -> HICON {
        self.who[i].path.as_ref().map_or(null_mut(), |p| ready_icon(p, (ICON * self.scale).round() as i32))
    }

    fn icons(&self, y: f32) -> Vec<Placed> {
        let size = (ICON * self.scale).round();
        let place = |i| (self.icon(i), (14.0 * self.scale).round() as i32, (y + self.line(i) + (ROW * self.scale - size) / 2.0) as i32, size as i32);
        (0..self.shown).map(place).filter(|p| !p.0.is_null()).collect()
    }

    fn draw(&self, canvas: &Canvas, y: f32, width: f32) {
        let s = |size: f32| size * self.scale;
        let (thing, plain, bold, quiet) = (self.thing, text_font(false), text_font(true), solid(theme().quiet));
        // The same light as in the strip, so the eye finds which one this is about.
        let tile = [s(10.0), y + s(11.0), s(28.0), s(28.0)];
        canvas.fill(solid(theme().panel), tile, s(PRESS));
        light(canvas, thing, s(18.0), tile);
        let right = |text: &str, y: f32, high: f32| {
            let w = self.wide(text, false, 12.0);
            canvas.words(text, plain, s(12.0), quiet, [width - s(12.0) - w, y, w, high], false);
        };
        let (top, high) = if self.under.is_empty() { (s(1.0), s(HEAD - 2.0)) } else { (s(7.0), s(19.0)) };
        canvas.words(&thing.title, bold, s(14.0), solid(theme().text), [s(45.0), y + top, width - s(55.0), high], false);
        if !self.under.is_empty() {
            canvas.words(&self.under, plain, s(12.0), quiet, [s(45.0), y + s(25.0), width - s(51.0), s(18.0)], false);
        }
        if !self.count.is_empty() {
            right(&self.count, y + s(1.0), s(HEAD - 2.0));
        }
        for (i, holder) in self.who[..self.shown].iter().enumerate() {
            let line = y + self.line(i);
            if self.icon(i).is_null() {
                canvas.words("\u{ECAA}", ICON_FONT, s(18.0), quiet, [s(14.0), line, s(ICON), s(ROW)], true);
            }
            right(&holder.detail, line, s(ROW));
            let detail = if holder.detail.is_empty() { 0.0 } else { self.wide(&holder.detail, false, 12.0) + s(10.0) };
            canvas.words(&holder.name, plain, s(14.0), solid(theme().text), [s(45.0), line, width - s(57.0) - detail, s(ROW)], false);
        }
        if !self.more.is_empty() {
            canvas.words(&self.more, plain, s(12.0), quiet, [s(45.0), y + self.line(self.shown), width - s(57.0), s(ROW)], false);
        }
    }
}

impl Widget {
    fn s(&self, size: f32) -> i32 {
        (size * scale_of(self.window)).round() as i32
    }

    fn update(&self, things: Vec<Thing>) {
        let before = self.things.replace(things);
        if self.in_tray {
            return self.tell_tray();
        }
        let started = {
            let things = self.things.borrow();
            // Speak up when a camera, microphone, location or screen recording goes on.
            things.iter().position(|t| t.wire == Wire::Privacy && !t.holders.is_empty() && !before.iter().any(|b| b.query == t.query && !b.holders.is_empty())).filter(|_| !before.is_empty())
        };
        if started.is_some() {
            self.tell(started);
            unsafe { SetTimer(self.window, QUIET_AGAIN, 5000, None) };
        } else {
            self.tell(self.told.get().filter(|&t| t < self.things.borrow().len()));
        }
    }

    fn tell(&self, which: Option<usize>) {
        self.told.set(which);
        self.draw();
        let things = self.things.borrow();
        let Some(thing) = which.and_then(|i| things.get(i)) else {
            unsafe { ShowWindow(self.note, SW_HIDE) };
            return;
        };
        let mut strip = RECT::default();
        unsafe { GetWindowRect(self.window, &mut strip) };
        self.show_cards(&[thing], strip.left + self.s(self.middle(which.unwrap_or(0))), strip, "");
        unsafe { ShowWindow(self.note, SW_SHOWNOACTIVATE) };
    }

    /// Everything at once, above the icon in the taskbar.
    fn panel(&self) {
        let things = self.things.borrow();
        let mut all: Vec<&Thing> = things.iter().collect();
        all.sort_by_key(|t| !is_live(t));
        let mut mouse = POINT::default();
        unsafe { GetCursorPos(&mut mouse) };
        let icon = tray::place().unwrap_or(RECT { left: mouse.x, top: mouse.y, right: mouse.x, bottom: mouse.y });
        self.show_cards(&all, (icon.left + icon.right) / 2, icon, t("Open the app"));
        let said: Vec<String> = all.iter().map(|t| said(t)).collect(); // the words are only drawn, so this is what a screen reader gets
        unsafe {
            SetWindowTextW(self.note, wide(&said.join(" ")).as_ptr());
            ShowWindow(self.note, SW_SHOW);
            SetForegroundWindow(self.note);
        }
    }

    fn close_panel(&self) {
        self.closed.set(Instant::now());
        unsafe { ShowWindow(self.note, SW_HIDE) };
    }

    /// The icon in the taskbar says what matters; an open panel follows.
    fn tell_tray(&self) {
        let things = self.things.borrow();
        let live: Vec<&Thing> = things.iter().filter(|t| !t.holders.is_empty()).collect();
        let words: Vec<String> = live.iter().filter(|t| t.wire != Wire::Ports).map(|t| said(t)).collect();
        tray::tell(live.iter().any(|t| t.wire == Wire::Privacy), words.join("\n"));
        drop(things);
        if unsafe { IsWindowVisible(self.note) } != 0 {
            self.panel();
        }
    }

    /// Draws things under each other, near a place on the screen: above it, or below when there is no room, and never off the screen.
    fn show_cards(&self, things: &[&Thing], middle: i32, near: RECT, button: &str) {
        let scale = scale_of(self.window);
        let s = |size: f32| size * scale;
        let cards: Vec<Card> = things.iter().map(|t| Card::new(t, scale)).collect();
        let foot = if button.is_empty() { 0.0 } else { s(44.0) };
        let width = cards.iter().map(|c| c.width).fold(0.0, f32::max).clamp(s(if button.is_empty() { 190.0 } else { 300.0 }), s(360.0)).floor();
        let height = (cards.iter().map(|c| c.height).sum::<f32>() + foot).floor();
        let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { GetMonitorInfoW(MonitorFromRect(&near, MONITOR_DEFAULTTONEAREST), &mut screen) };
        let (area, gap) = (screen.rcWork, self.s(8.0));
        let left = (middle - width as i32 / 2).min(area.right - width as i32 - gap).max(area.left + gap);
        let above = near.top.min(area.bottom) - height as i32 - gap;
        let top = if above < area.top { near.bottom.max(area.top) + gap } else { above };
        let mut icons: Vec<Placed> = vec![];
        let mut y = 0.0;
        for card in &cards {
            icons.extend(card.icons(y));
            y += card.height;
        }
        show_layered(self.note, Some(POINT { x: left, y: top }), width as i32, height as i32, &icons, |canvas| {
            let shape = [0.5, 0.5, width - 1.0, height - 1.0];
            canvas.slab(shape, s(PANE));
            let mut y: f32 = 0.0;
            for card in &cards {
                if y > 0.0 {
                    canvas.fill(solid(theme().line), [1.0, y.floor(), width - 2.0, 1.0], 0.0);
                }
                card.draw(canvas, y, width);
                y += card.height;
            }
            if !button.is_empty() {
                canvas.fill(solid(Tone::Go.solid()), [s(8.0), y + s(4.0), width - s(16.0), s(32.0)], s(PRESS));
                canvas.words(button, text_font(true), s(14.0), solid(0xFFFFFF), [s(8.0), y + s(4.0), width - s(16.0), s(32.0)], true);
            }
        });
    }

    /// Where a light stands in the strip.
    fn middle(&self, light: usize) -> f32 {
        GRIP + TALL / 2.0 + light as f32 * EACH
    }

    fn on_grip(&self, x: i32) -> bool {
        x < self.s(GRIP)
    }

    fn message(&self, message: u32, w: WPARAM, l: LPARAM) {
        let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
        unsafe {
            match message {
                WM_TIMER if w == QUIET_AGAIN => {
                    KillTimer(self.window, QUIET_AGAIN);
                    self.tell(None);
                }
                WM_MOUSEMOVE => {
                    if let Some((left, top)) = self.grabbed.get() {
                        if self.moved.get() || (x - left).abs() + (y - top).abs() >= self.s(5.0) {
                            if !self.moved.replace(true) {
                                self.tell(None);
                            }
                            let mut mouse = POINT::default();
                            GetCursorPos(&mut mouse);
                            SetWindowPos(self.window, null_mut(), mouse.x - left, mouse.y - top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                        }
                        return;
                    }
                    TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 });
                    let over = Some(((x - self.s(GRIP + (TALL - EACH) / 2.0)).max(0) / self.s(EACH)) as usize).filter(|&i| i < self.things.borrow().len() && !self.on_grip(x));
                    if (over.is_some() || self.on_grip(x)) && over != self.told.get() {
                        KillTimer(self.window, QUIET_AGAIN);
                        self.tell(over);
                    }
                }
                WM_MOUSELEAVE => self.tell(None),
                WM_LBUTTONDOWN => {
                    self.moved.set(false);
                    self.grabbed.set(Some((x, y)));
                    SetCapture(self.window);
                }
                WM_LBUTTONUP => {
                    let held = self.grabbed.take().is_some();
                    ReleaseCapture();
                    if self.moved.get() {
                        let mut place = RECT::default();
                        GetWindowRect(self.window, &mut place);
                        settings::remember("WidgetX", place.left);
                        settings::remember("WidgetY", place.top);
                    } else if held && !self.on_grip(x) {
                        tray::open("");
                    }
                }
                WM_CAPTURECHANGED => self.grabbed.set(None),
                WM_RBUTTONUP => tray::menu(),
                WM_DPICHANGED => self.draw(),
                _ => {}
            }
        }
    }

    fn draw(&self) {
        let scale = scale_of(self.window);
        let s = |size: f32| size * scale;
        let things = self.things.borrow();
        let width = s(GRIP + TALL + (things.len().max(4) - 1) as f32 * EACH);
        show_layered(self.window, None, width as i32, s(TALL) as i32, &[], |canvas| {
            let shape = [0.5, 0.5, width.floor() - 1.0, s(TALL).floor() - 1.0];
            canvas.slab(shape, s(PANE));
            for dot in 0..6 {
                let (x, y) = (8.0 + (dot % 2) as f32 * 5.0, TALL / 2.0 - 6.0 + (dot / 2) as f32 * 5.0);
                canvas.fill(solid(theme().quiet), [s(x), s(y), s(2.0), s(2.0)], s(1.0));
            }
            for (i, thing) in things.iter().enumerate() {
                let place = [s(self.middle(i) - 14.0), s(TALL / 2.0 - 14.0), s(28.0), s(28.0)];
                if self.told.get() == Some(i) {
                    canvas.fill(solid(theme().panel), place, s(PRESS));
                }
                light(canvas, thing, s(20.0), place);
            }
        });
    }
}

pub unsafe extern "system" fn proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(widget) = current().filter(|c| c.in_tray && c.note == window) {
        match message {
            WM_ACTIVATE if w & 0xFFFF == 0 => widget.close_panel(),
            WM_KEYDOWN if w == VK_ESCAPE as usize => widget.close_panel(),
            WM_LBUTTONUP => {
                widget.close_panel();
                tray::open("");
            }
            WM_KEYDOWN if w == VK_RETURN as usize => {
                widget.close_panel();
                tray::open("");
            }
            _ => {}
        }
    }
    if let Some(widget) = current().filter(|c| c.window == window) {
        widget.message(message, w, l);
        let mut mouse = POINT::default();
        GetCursorPos(&mut mouse);
        ScreenToClient(window, &mut mouse);
        if message == WM_SETCURSOR && widget.on_grip(mouse.x) {
            SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
            return 1;
        }
    }
    DefWindowProcW(window, message, w, l)
}
