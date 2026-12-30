//! Colours, fonts and smooth shapes. Shapes use GDI+; words use GDI, except on see-through windows.
use crate::checks::Wire;
use crate::programs::{narrow, wide};
use crate::settings;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// How round things are: a pane, what can be pressed, and what lies in those.
pub const PANE: f32 = 9.0;
pub const PRESS: f32 = 6.0;
pub const CHIP: f32 = 5.0;

/// Solid colours are 0xRRGGBB, see-through ones 0xAARRGGBB.
///
/// Everything is frosted glass over a soft light: panes and buttons are a thin white film with a lit upper edge.
/// Glass has no colour of its own. There is one accent, blue: what is in use, and what goes on. Red is only for what
/// watches you (camera, microphone, location, screen) and for what cuts something off.
pub struct Theme {
    pub dark: i32,
    /// The room behind the glass on the left and on the right, and the light that falls in from above.
    pub ground: u32,
    far: u32,
    light: u32,
    pane: u32,
    /// A row under the mouse, and the line between two rows.
    pub over: u32,
    pub hair: u32,
    /// Buttons of glass, and the same under the mouse.
    pub glass: u32,
    pub glass_hot: u32,
    /// A few choices side by side, and the chosen one on it.
    pub groove: u32,
    pub lift: u32,
    /// The upper and lower edge of glass.
    lit: u32,
    dim: u32,
    shadow: u32,
    /// Sunk into the glass: what you type in, and details. Solid, because Windows itself writes there.
    pub well: u32,
    /// The same material for windows that float on their own, where nothing of ours lies behind.
    pub sheet: u32,
    pub panel: u32,
    pub line: u32,
    pub edge: u32,
    pub text: u32,
    pub quiet: u32,
    wires: [u32; 4],
    /// Words and icons on one of those colours.
    pub on_wire: u32,
    inks: [u32; 2],
}

const DARK: Theme = Theme {
    dark: 1,
    ground: 0x15181D,
    far: 0x1B1D21,
    light: 0x35435A,
    pane: 0x12FFFFFF,
    over: 0x0EFFFFFF,
    hair: 0x10FFFFFF,
    glass: 0x16FFFFFF,
    glass_hot: 0x29FFFFFF,
    groove: 0x66000000,
    lift: 0x29FFFFFF,
    lit: 0x30FFFFFF,
    dim: 0x0CFFFFFF,
    shadow: 0x14000000,
    well: 0x111317,
    sheet: 0x24272D,
    panel: 0x363A42,
    line: 0x343840,
    edge: 0x4C525C,
    text: 0xF3F5F7,
    quiet: 0xA9B0BA,
    wires: [0x6EA8FF, 0x6EA8FF, 0xF4756A, 0x6EA8FF],
    on_wire: 0x15171B,
    inks: [0x8FBBFF, 0xFF9C92],
};
const LIGHT: Theme = Theme {
    dark: 0,
    ground: 0xE6EAF0,
    far: 0xEFF1F4,
    light: 0xC6D5EC,
    pane: 0xB4FFFFFF,
    over: 0x0D1A2B45,
    hair: 0x141A2B45,
    glass: 0x0D1A2B45,
    glass_hot: 0x1C1A2B45,
    groove: 0x1A1A2B45,
    lift: 0xFFFFFFFF,
    lit: 0x1C1A2B45,
    dim: 0x331A2B45,
    shadow: 0x0A1A2B45,
    well: 0xF1F3F7,
    sheet: 0xFAFBFD,
    panel: 0xE9EDF2,
    line: 0xDFE3E9,
    edge: 0xB9C1CC,
    text: 0x16191E,
    quiet: 0x515A66,
    wires: [0x1B55BD, 0x1B55BD, 0xC4392D, 0x1B55BD],
    on_wire: 0xFFFFFF,
    inks: [0x1B55BD, 0xB42B20],
};

/// What a button does, as a colour that stays the same from the list to the last question.
#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    /// Goes on, and nothing is lost.
    Go,
    /// Cuts something off.
    Stop,
}
impl Tone {
    /// For words and icons on glass.
    pub fn ink(self) -> u32 {
        theme().inks[self as usize]
    }
    /// For a button filled with it; white words lie on it.
    pub fn solid(self) -> u32 {
        [0x2C69DC, 0xCC382E][self as usize]
    }
}
static IS_DARK: AtomicBool = AtomicBool::new(true);

pub fn theme() -> &'static Theme {
    if IS_DARK.load(Relaxed) {
        &DARK
    } else {
        &LIGHT
    }
}

/// Light or dark as chosen in our settings, or else in Windows. Returns whether it changed.
pub fn read_theme() -> bool {
    let windows = settings::number(settings::USER, "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", "AppsUseLightTheme") == Some(0);
    let dark = match settings::get("Theme") {
        Some(1) => false,
        Some(2) => true,
        _ => windows,
    };
    IS_DARK.swap(dark, Relaxed) != dark
}

/// Inside the port of the app's mark.
pub const PORT: u32 = 0x10255E;

/// The rim of the app's mark: the text colour, or blue where that is too dark to stand out from the inside.
pub fn port_rim() -> u32 {
    if theme().dark == 1 {
        theme().text
    } else {
        wire(Wire::Ports)
    }
}

pub fn wire(wire: Wire) -> u32 {
    theme().wires[wire as usize]
}

/// GDI wants its colours the other way round.
pub fn bgr(colour: u32) -> u32 {
    colour.swap_bytes() >> 8
}

pub fn solid(colour: u32) -> u32 {
    0xFF000000 | colour
}

pub fn mix(colour: u32, with: u32, share: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |all, shift| {
        let (a, b) = ((colour >> shift & 255) as f32, (with >> shift & 255) as f32);
        all | ((a * share + b * (1.0 - share)) as u32) << shift
    })
}

pub fn clear(colour: u32, alpha: u8) -> u32 {
    (alpha as u32) << 24 | colour
}

/// GDI+ is loaded only while something needs drawing.
pub struct Drawing(usize);
impl Drawing {
    pub fn start() -> Drawing {
        let mut token = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
        Drawing(token)
    }
}
impl Drop for Drawing {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.0) };
    }
}

pub struct Canvas(*mut GpGraphics);
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe { GdipDeleteGraphics(self.0) };
    }
}
impl Canvas {
    pub fn on(dc: HDC) -> Canvas {
        let mut graphics = null_mut();
        unsafe {
            GdipCreateFromHDC(dc, &mut graphics);
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
        }
        Canvas(graphics)
    }

    fn brush(colour: u32, draw: impl FnOnce(*mut GpBrush)) {
        let mut brush = null_mut();
        unsafe {
            GdipCreateSolidFill(colour, &mut brush);
            draw(brush.cast());
            GdipDeleteBrush(brush.cast());
        }
    }

    fn pen(colour: u32, width: f32, draw: impl FnOnce(*mut GpPen)) {
        let mut pen = null_mut();
        unsafe {
            GdipCreatePen1(colour, width, UnitPixel, &mut pen);
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            draw(pen);
            GdipDeletePen(pen);
        }
    }

    fn rounded(place: [f32; 4], radius: f32, draw: impl FnOnce(*mut GpPath)) {
        let [x, y, w, h] = place;
        let d = (radius * 2.0).min(w).min(h);
        let mut path = null_mut();
        unsafe {
            GdipCreatePath(FillModeAlternate, &mut path);
            if d <= 0.0 {
                GdipAddPathRectangle(path, x, y, w, h); // an arc without a size draws nothing at all
            } else {
                for (left, top, angle) in [(x, y, 180.0), (x + w - d, y, 270.0), (x + w - d, y + h - d, 0.0), (x, y + h - d, 90.0)] {
                    GdipAddPathArc(path, left, top, d, d, angle, 90.0);
                }
            }
            GdipClosePathFigure(path);
            draw(path);
            GdipDeletePath(path);
        }
    }

    /// Places are x, y, width, height.
    pub fn fill(&self, colour: u32, place: [f32; 4], radius: f32) {
        Self::rounded(place, radius, |path| Self::brush(colour, |b| unsafe { _ = GdipFillPath(self.0, b, path) }));
    }

    pub fn frame(&self, colour: u32, width: f32, place: [f32; 4], radius: f32) {
        Self::rounded(place, radius, |path| Self::pen(colour, width, |p| unsafe { _ = GdipDrawPath(self.0, p, path) }));
    }

    /// The edge of glass: lit from above, fading towards the bottom.
    pub fn rim(&self, place: [f32; 4], radius: f32) {
        let [x, y, w, h] = [place[0] + 0.5, place[1] + 0.5, place[2] - 1.0, place[3] - 1.0];
        let (top, bottom) = (PointF { X: x, Y: y - 1.0 }, PointF { X: x, Y: y + h + 1.0 });
        let (mut brush, mut pen) = (null_mut(), null_mut());
        unsafe {
            GdipCreateLineBrush(&top, &bottom, theme().lit, theme().dim, WrapModeTileFlipXY, &mut brush);
            GdipCreatePen2(brush.cast(), 1.0, UnitPixel, &mut pen);
            Self::rounded([x, y, w, h], radius, |path| _ = GdipDrawPath(self.0, pen, path));
            GdipDeletePen(pen);
            GdipDeleteBrush(brush.cast());
        }
    }

    /// A pane of glass with a soft shadow under it.
    pub fn pane(&self, place: [f32; 4], radius: f32) {
        let [x, y, w, h] = place;
        // Only the ring that shows around it, because filling large shapes takes long.
        for (far, width) in [(2.0, 4.0), (1.0, 2.0)] {
            self.frame(theme().shadow, width, [x - 0.5, y + far, w + 1.0, h], radius);
        }
        self.fill(theme().pane, place, radius);
        self.rim(place, radius);
    }

    /// The same for a window of its own: solid, and lighter towards the top.
    pub fn slab(&self, place: [f32; 4], radius: f32) {
        let (top, bottom) = (PointF { X: place[0], Y: place[1] - 1.0 }, PointF { X: place[0], Y: place[1] + place[3] + 1.0 });
        let mut brush = null_mut();
        unsafe {
            GdipCreateLineBrush(&top, &bottom, solid(mix(theme().light, theme().sheet, 0.4)), solid(theme().sheet), WrapModeTileFlipXY, &mut brush);
            Self::rounded(place, radius, |path| _ = GdipFillPath(self.0, brush.cast(), path));
            GdipDeleteBrush(brush.cast());
        }
        self.frame(solid(theme().edge), 1.0, place, radius);
    }

    pub fn line(&self, colour: u32, width: f32, a: (f32, f32), b: (f32, f32)) {
        Self::pen(colour, width, |p| unsafe { _ = GdipDrawLine(self.0, p, a.0, a.1, b.0, b.1) });
    }

    pub fn curve(&self, colour: u32, width: f32, [a, b, c, d]: [(f32, f32); 4]) {
        Self::pen(colour, width, |p| unsafe { _ = GdipDrawBezier(self.0, p, a.0, a.1, b.0, b.1, c.0, c.1, d.0, d.1) });
    }

    /// Everything after this is turned around a point.
    pub fn turn(&self, x: f32, y: f32, angle: f32) {
        unsafe {
            GdipTranslateWorldTransform(self.0, -x, -y, MatrixOrderAppend);
            GdipRotateWorldTransform(self.0, angle, MatrixOrderAppend);
            GdipTranslateWorldTransform(self.0, x, y, MatrixOrderAppend);
        }
    }

    /// The app's mark: a network port from the front, its narrow side down, its middle at x and y, 20 by 18 at scale 1.
    /// With a cable at the narrow side it is a plug. The same shape as in store/icons.py.
    pub fn port(&self, frame: u32, inside: u32, x: f32, y: f32, scale: f32) {
        let part = |colour: u32, left: f32, top: f32, w: f32, h: f32, r: f32| self.fill(solid(colour), [x + left * scale, y + top * scale, w * scale, h * scale], r * scale);
        part(frame, -10.0, -9.0, 20.0, 13.5, 2.0);
        part(frame, -5.5, 2.0, 11.0, 7.0, 1.6);
        part(inside, -8.0, -7.0, 16.0, 9.5, 0.6);
        part(inside, -3.6, 2.0, 7.2, 5.0, 0.6);
        for left in [-7.1, -3.1, 0.9, 4.9] {
            part(0xFFC933, left, -7.0, 2.2, 6.0, 0.4);
        }
    }

    /// Words on a see-through window, on one line, cut off with dots.
    pub fn words(&self, text: &str, font: &str, size: f32, colour: u32, place: [f32; 4], centred: bool) {
        with_font(font, size, |font| unsafe {
            let mut format = null_mut();
            GdipCreateStringFormat(0x1000, 0, &mut format); // no wrapping
            GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            if centred {
                GdipSetStringFormatAlign(format, StringAlignmentCenter);
            }
            GdipSetTextRenderingHint(self.0, TextRenderingHintAntiAliasGridFit);
            let place = RectF { X: place[0], Y: place[1], Width: place[2], Height: place[3] };
            Self::brush(colour, |b| _ = GdipDrawString(self.0, wide(text).as_ptr(), -1, font, &place, format, b));
            GdipDeleteStringFormat(format);
        });
    }

    /// One of our icons around a point, as a shape. For icons that turn: as words, Windows would keep a picture of every angle in memory.
    pub fn icon_shape(&self, icon: char, size: f32, colour: u32, x: f32, y: f32) {
        let (mut path, mut format) = (null_mut(), null_mut());
        unsafe {
            GdipCreatePath(FillModeWinding, &mut path);
            GdipCreateStringFormat(0x1000, 0, &mut format);
            GdipSetStringFormatAlign(format, StringAlignmentCenter);
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            let place = RectF { X: x - size, Y: y - size, Width: size * 2.0, Height: size * 2.0 };
            with_family(ICON_FONT, |family| _ = GdipAddPathString(path, wide(&icon.to_string()).as_ptr(), -1, family, 0, size, &place, format));
            Self::brush(colour, |b| _ = GdipFillPath(self.0, b, path));
            GdipDeleteStringFormat(format);
            GdipDeletePath(path);
        }
    }

    pub fn width_of(text: &str, font: &str, size: f32) -> f32 {
        unsafe {
            let dc = GetDC(null_mut());
            let mut width = 0.0;
            with_font(font, size, |font| {
                let (place, mut measured) = (RectF { X: 0.0, Y: 0.0, Width: 9999.0, Height: 999.0 }, std::mem::zeroed::<RectF>());
                GdipMeasureString(Canvas::on(dc).0, wide(text).as_ptr(), -1, font, &place, null(), &mut measured, null_mut(), null_mut());
                width = measured.Width;
            });
            ReleaseDC(null_mut(), dc);
            width
        }
    }
}

fn with_family(name: &str, draw: impl FnOnce(*mut GpFontFamily)) {
    unsafe {
        let (mut ours, mut family) = (null_mut(), null_mut());
        if name == ICON_FONT {
            // GDI+ doesn't see the fonts that GDI has loaded.
            GdipNewPrivateFontCollection(&mut ours);
            GdipPrivateAddMemoryFont(ours, ICON_FILE.as_ptr().cast(), ICON_FILE.len() as i32);
        }
        if GdipCreateFontFamilyFromName(wide(name).as_ptr(), ours, &mut family) != 0 {
            GdipCreateFontFamilyFromName(wide("Segoe UI").as_ptr(), null_mut(), &mut family);
        }
        draw(family);
        GdipDeleteFontFamily(family);
        if !ours.is_null() {
            GdipDeletePrivateFontCollection(&mut ours);
        }
    }
}

fn with_font(name: &str, size: f32, draw: impl FnOnce(*const GpFont)) {
    with_family(name, |family| unsafe {
        let mut font = null_mut();
        GdipCreateFont(family, size, 0, UnitPixel, &mut font);
        draw(font);
        GdipDeleteFont(font);
    });
}

/// A picture in memory to draw on.
pub struct Picture {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub size: (i32, i32),
}
impl Picture {
    pub fn new(width: i32, height: i32) -> Picture {
        let (width, height) = (width.max(1), height.max(1));
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut info: BITMAPINFO = std::mem::zeroed();
            // A negative height puts the first row at the top.
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            Picture { dc, bitmap, old: SelectObject(dc, bitmap), bits: bits.cast(), size: (width, height) }
        }
    }

    /// Fills it with the room behind the glass. The picture shows the part of the window that starts at `x` and `y`.
    /// `wide` is the window's width, `deep` how far down the light reaches. Below that every line is the same,
    /// so what scrolls there can simply be moved.
    pub fn light(&self, x: i32, y: i32, wide: i32, deep: i32) {
        // Steps between dark greys would show as stripes, so a fixed pattern spreads the rounding.
        const GRAIN: [[i32; 4]; 4] = [[8, 136, 40, 168], [200, 72, 232, 104], [56, 184, 24, 152], [248, 120, 216, 88]];
        if self.bits.is_null() {
            return;
        }
        let channels = |c: u32| [16, 8, 0].map(|shift| (c >> shift & 255) as i32);
        let (near, far, light) = (channels(theme().ground), channels(theme().far), channels(theme().light));
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let across: Vec<([i32; 3], [i32; 3])> = (0..w as i32)
            .map(|i| {
                let at = (i + x) as f32 / wide.max(1) as f32;
                let near_light = (-(at - 0.24).powi(2) * 5.0).exp();
                let base: [i32; 3] = std::array::from_fn(|c| ((near[c] as f32 + (far[c] - near[c]) as f32 * at.clamp(0.0, 1.0)) * 256.0) as i32);
                (base, std::array::from_fn(|c| ((light[c] * 256 - base[c]) as f32 * near_light) as i32))
            })
            .collect();
        let bits = unsafe { std::slice::from_raw_parts_mut(self.bits, w * h) };
        let lit = ((deep - y).max(0) as usize + 4).min(h); // from here on, every fourth line is the same
        for (row, line) in bits[..lit * w].chunks_exact_mut(w).enumerate() {
            let down = (1.0 - (row as i32 + y) as f32 / deep.max(1) as f32).clamp(0.0, 1.0);
            let share = (down * down * 256.0) as i32;
            let grain = GRAIN[(row as i32 + y) as usize & 3];
            for (i, (pixel, (base, add))) in line.iter_mut().zip(&across).enumerate() {
                let one = |c: usize| ((base[c] + ((add[c] * share) >> 8) + grain[(i as i32 + x) as usize & 3]) >> 8) as u32;
                *pixel = one(0) << 16 | one(1) << 8 | one(2);
            }
        }
        for row in lit..h {
            bits.copy_within((row - 4) * w..(row - 3) * w, row * w);
        }
    }

    /// A blurred, darker copy: what lies behind a question.
    pub fn frosted(&self) -> Picture {
        const SMALLER: i32 = 10;
        let small = Picture::new(self.size.0 / SMALLER, self.size.1 / SMALLER);
        unsafe {
            SetStretchBltMode(small.dc, HALFTONE);
            StretchBlt(small.dc, 0, 0, small.size.0, small.size.1, self.dc, 0, 0, self.size.0, self.size.1, SRCCOPY);
        }
        small
    }

    /// Draws it stretched and smooth.
    pub fn stretch_to(&self, dc: HDC, width: i32, height: i32) {
        let canvas = Canvas::on(dc);
        let mut bitmap = null_mut();
        unsafe {
            GdipCreateBitmapFromHBITMAP(self.bitmap, null_mut(), &mut bitmap);
            GdipSetInterpolationMode(canvas.0, InterpolationModeHighQualityBilinear);
            // A bit larger, because the outermost pixels fade out.
            let more = width / self.size.0 + 1;
            GdipDrawImageRectI(canvas.0, bitmap.cast(), -more, -more, width + more * 2, height + more * 2);
            GdipDisposeImage(bitmap.cast());
        }
    }
}
impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// An icon with its x, y and size.
pub type Placed = (HICON, i32, i32, i32);

/// GDI+ keeps transparency only when it draws on a bitmap of its own, so it gets one that shares the picture's memory.
/// Returns that memory.
unsafe fn draw_over(picture: &Picture, draw: impl FnOnce(&Canvas)) -> BITMAP {
    let mut info: BITMAP = std::mem::zeroed();
    GetObjectW(picture.bitmap, size_of::<BITMAP>() as i32, &mut info as *mut _ as _);
    const PREMULTIPLIED: i32 = 0xE200B;
    let (mut bitmap, mut graphics) = (null_mut(), null_mut());
    GdipCreateBitmapFromScan0(info.bmWidth, info.bmHeight, info.bmWidth * 4, PREMULTIPLIED, info.bmBits.cast(), &mut bitmap);
    GdipGetImageGraphicsContext(bitmap.cast(), &mut graphics);
    GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
    draw(&Canvas(graphics));
    GdipDisposeImage(bitmap.cast());
    info
}

/// Draws a see-through window: what `draw` paints becomes its whole look, with icons on top.
pub fn show_layered(window: HWND, place: Option<POINT>, width: i32, height: i32, icons: &[Placed], draw: impl FnOnce(&Canvas)) {
    unsafe {
        let picture = Picture::new(width, height);
        let info = draw_over(&picture, draw);
        for &(icon, x, y, size) in icons {
            DrawIconEx(picture.dc, x, y, icon, size, size, 0, null_mut(), DI_NORMAL);
            // Old icons leave holes in the transparency, and what lies under an icon is always solid.
            let _ = GdiFlush();
            for y in y.max(0)..(y + size).min(height) {
                for x in x.max(0)..(x + size).min(width) {
                    *info.bmBits.cast::<u32>().add((y * info.bmWidth + x) as usize) |= 0xFF000000;
                }
            }
        }
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let place = place.as_ref().map_or(null(), |p| p as *const POINT);
        UpdateLayeredWindow(window, null_mut(), place, &SIZE { cx: width, cy: height }, picture.dc, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA);
    }
}

/// A copy of an icon with a dot in its corner. The caller destroys it.
pub fn with_dot(icon: HICON, size: i32, colour: u32) -> HICON {
    unsafe {
        let _drawing = Drawing::start();
        let picture = Picture::new(size, size);
        DrawIconEx(picture.dc, 0, 0, icon, size, size, 0, null_mut(), DI_NORMAL);
        let _ = GdiFlush();
        let side = size as f32 * 0.5;
        draw_over(&picture, |canvas| {
            canvas.fill(solid(theme().ground), [size as f32 - side, size as f32 - side, side, side], side / 2.0);
            let rim = size as f32 / 16.0;
            canvas.fill(solid(colour), [size as f32 - side + rim, size as f32 - side + rim, side - rim * 2.0, side - rim * 2.0], side / 2.0 - rim);
        });
        let mask = CreateBitmap(size, size, 1, 1, vec![0u8; (size * (size + 15) / 8 + size) as usize].as_ptr().cast());
        let made = CreateIconIndirect(&ICONINFO { fIcon: 1, hbmMask: mask, hbmColor: picture.bitmap, ..Default::default() });
        DeleteObject(mask);
        made
    }
}

/// One of our icons as a see-through picture for a menu. The caller deletes it.
pub fn menu_icon(icon: char, size: i32) -> HBITMAP {
    let _drawing = Drawing::start();
    let picture = Picture::new(size, size);
    let side = size as f32;
    unsafe {
        draw_over(&picture, |canvas| canvas.words(&icon.to_string(), ICON_FONT, side, solid(theme().quiet), [-side, -side, side * 3.0, side * 3.0], true));
        CopyImage(picture.bitmap, IMAGE_BITMAP, 0, 0, LR_CREATEDIBSECTION)
    }
}

// ---- Words ----

#[derive(Clone, Copy, PartialEq)]
pub enum Font {
    Title,
    /// What is typed in the big box.
    Ask,
    /// The answer, above the list.
    Head,
    Body,
    Strong,
    Name,
    Small,
    Icon,
    /// Next to a line of the details.
    Glyph,
    SmallIcon,
}

pub struct Fonts([HFONT; 10]);
impl Fonts {
    pub fn new(scale: f32) -> Fonts {
        let make = |name: &str, size: f32, weight: i32| unsafe {
            CreateFontW(-(size * scale).round() as i32, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, if name == ICON_FONT { ANTIALIASED_QUALITY } else { CLEARTYPE_QUALITY } as u32, 0, wide(name).as_ptr())
        }; // thin icons get coloured edges from ClearType
        let (plain, bold) = (text_font(false), text_font(true));
        // The same letters, drawn for big and for small sizes.
        let new = plain.contains("Variable");
        let (big, small) = if new { ("Segoe UI Variable Display Semib", "Segoe UI Variable Small") } else { (bold, plain) };
        Fonts([
            make(big, 28.0, 600),
            make(plain, 16.0, 400),
            make(big, 20.0, 600),
            make(plain, 14.0, 400),
            make(bold, 14.0, 600),
            make(bold, 16.0, 600),
            make(small, 12.0, 400),
            make(ICON_FONT, 20.0, 400),
            make(ICON_FONT, 16.0, 400),
            make(ICON_FONT, 13.0, 400),
        ])
    }
    pub fn get(&self, font: Font) -> HFONT {
        self.0[font as usize]
    }
}
impl Drop for Fonts {
    fn drop(&mut self) {
        for font in self.0 {
            unsafe { DeleteObject(font) };
        }
    }
}

/// Phosphor (phosphoricons.com, MIT), only the icons this app uses. They have the numbers of Windows' own icons with the same meaning.
pub const ICON_FONT: &str = "Phosphor for this app";
static ICON_FILE: &[u8] = include_bytes!("../icons/icons.ttf");

/// Once, before anything is drawn. Windows forgets them when the app ends.
pub fn load_icons() {
    let mut count = 0u32; // Windows writes here, although its type says otherwise
    unsafe { AddFontMemResourceEx(ICON_FILE.as_ptr().cast(), ICON_FILE.len() as u32, null(), &raw mut count) };
}

/// The filled one of an icon, for what is in use or chosen.
pub fn filled(icon: char) -> char {
    char::from_u32(icon as u32 - 0x700).unwrap_or(icon)
}

/// The letters of Windows 11 where they exist, otherwise those of Windows 10.
pub fn text_font(bold: bool) -> &'static str {
    static NEW: OnceLock<bool> = OnceLock::new();
    match (*NEW.get_or_init(|| is_installed("Segoe UI Variable Text")), bold) {
        (true, false) => "Segoe UI Variable Text",
        (true, true) => "Segoe UI Variable Text Semibold",
        (false, false) => "Segoe UI",
        (false, true) => "Segoe UI Semibold",
    }
}

fn is_installed(name: &str) -> bool {
    unsafe {
        let font = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, wide(name).as_ptr());
        let dc = GetDC(null_mut());
        let old = SelectObject(dc, font);
        let mut chosen = [0u16; 64];
        GetTextFaceW(dc, 64, chosen.as_mut_ptr()); // the font Windows really chose
        SelectObject(dc, old);
        ReleaseDC(null_mut(), dc);
        DeleteObject(font);
        narrow(&chosen) == name
    }
}

pub fn draw_text(dc: HDC, fonts: &Fonts, font: Font, colour: u32, text: &str, mut place: RECT, flags: u32) {
    let text = wide(text);
    unsafe {
        let old = SelectObject(dc, fonts.get(font));
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, bgr(colour));
        DrawTextW(dc, text.as_ptr(), -1, &mut place, flags | DT_NOPREFIX);
        SelectObject(dc, old);
    }
}

/// How much room words need when wrapped at a width.
pub fn text_size(fonts: &Fonts, font: Font, text: &str, width: i32) -> SIZE {
    let mut place = RECT { right: width, ..Default::default() };
    let text = wide(text);
    unsafe {
        let dc = GetDC(null_mut());
        let old = SelectObject(dc, fonts.get(font));
        DrawTextW(dc, text.as_ptr(), -1, &mut place, DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX);
        SelectObject(dc, old);
        ReleaseDC(null_mut(), dc);
    }
    SIZE { cx: place.right, cy: place.bottom }
}

pub fn scale_of(window: HWND) -> f32 {
    unsafe { GetDpiForWindow(window) as f32 / 96.0 }
}

pub fn moves() -> bool {
    let mut on = 1;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut _ as _, 0) };
    on != 0
}
