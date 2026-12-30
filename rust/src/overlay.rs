//! See-through windows on top of others: the cable of the plug while it is dragged, and what fades away.
use crate::lang::t;
use crate::main_window::{create, register};
use crate::paint::*;
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, AC_SRC_OVER, BLENDFUNCTION};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "WhatsUsingIt-rust.Overlay";

pub struct Overlay(HWND);
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}
impl Overlay {
    pub fn new() -> Overlay {
        // Clicks and "which window is here?" pass straight through.
        let extended = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        register(CLASS, DefWindowProcW);
        let window = create(CLASS, "", WS_POPUP, extended, null_mut());
        unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        Overlay(window)
    }

    /// All in screen pixels. Only the part of the screen that is drawn on gets a picture.
    pub fn point(&self, from: POINT, to: POINT, around: Option<RECT>, name: Option<&str>, scale: f32) {
        let font = text_font(true);
        let words = name.unwrap_or(t("Drop me on a window"));
        let s = |size: f32| size * scale;
        let (x0, y0, x1, y1) = (from.x as f32, from.y as f32, to.x as f32, to.y as f32);
        let hang = s(50.0) + (x1 - x0).hypot(y1 - y0) * 0.22; // a longer cable hangs lower
        let chip_width = Canvas::width_of(words, font, s(15.0)).min(s(360.0)) + s(20.0);
        let right = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) } as f32;
        let chip_left = if x1 + s(22.0) + chip_width > right { x1 - s(22.0) - chip_width } else { x1 + s(22.0) };

        let room = s(14.0);
        let mut area = [x0.min(chip_left).min(x1 - s(20.0)) - room, y0.min(y1) - room, x0.max(chip_left + chip_width).max(x1 + s(20.0)) + room, y0.max(y1) + hang + room];
        if let Some(r) = around {
            area = [area[0].min(r.left as f32 - room), area[1].min(r.top as f32 - room), area[2].max(r.right as f32 + room), area[3].max(r.bottom as f32 + room)];
        }
        let (left, top) = (area[0].floor(), area[1].floor());
        show_layered(self.0, Some(POINT { x: left as i32, y: top as i32 }), (area[2] - left).ceil() as i32, (area[3] - top).ceil() as i32, &[], |canvas| {
            // Dark with a white edge, so it shows on any window.
            let (ink, rim) = (solid(0x1D1F21), solid(0xFFFFFF));
            if let Some(r) = around {
                let place = [r.left as f32 - left, r.top as f32 - top, (r.right - r.left) as f32, (r.bottom - r.top) as f32];
                canvas.frame(rim, s(8.0), place, s(9.0));
                canvas.frame(ink, s(4.0), place, s(9.0));
            }
            let (x0, y0, x1, y1) = (x0 - left, y0 - top, x1 - left, y1 - top);
            let cable = [(x0, y0), (x0 + (x1 - x0) * 0.25, y0 + hang), (x1 - (x1 - x0) * 0.1, y1 + hang), (x1, y1 + s(26.0))];
            canvas.curve(rim, s(9.0), cable);
            canvas.curve(ink, s(5.0), cable);
            canvas.plug(rim, x1, y1 + s(12.0), scale * 1.12);
            canvas.plug(ink, x1, y1 + s(12.0), scale * 0.9);
            let chip = [chip_left - left, y1 - s(2.0), chip_width, s(30.0)];
            canvas.fill(ink, chip, s(5.0));
            canvas.frame(rim, s(1.5), chip, s(5.0));
            canvas.words(words, font, s(15.0), rim, [chip[0] + s(6.0), chip[1], chip[2] - s(12.0), chip[3]], true);
        });
    }
}

/// What the window looked like a moment ago, lying on top of it while it fades. Windows does the blending,
/// so what is underneath is drawn only once.
pub struct Curtain {
    window: HWND,
    /// Set once what is underneath is ready.
    pub since: Option<Instant>,
}
impl Drop for Curtain {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}
impl Curtain {
    /// Covers the part of `owner` below `top` with that part of the picture.
    pub fn new(owner: HWND, picture: &Picture, top: i32, bottom: i32) -> Curtain {
        let extended = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        register(CLASS, DefWindowProcW);
        let window = create(CLASS, "", WS_POPUP, extended, owner);
        let mut corner = POINT { x: 0, y: top };
        unsafe {
            ClientToScreen(owner, &mut corner);
            let size = SIZE { cx: picture.size.0, cy: (bottom - top).max(1) };
            UpdateLayeredWindow(window, null_mut(), &corner, &size, picture.dc, &POINT { x: 0, y: top }, 0, &blend(255), ULW_ALPHA);
            ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        Curtain { window, since: None }
    }

    /// Returns false when it is gone.
    pub fn fade(&self) -> bool {
        let Some(since) = self.since else { return true };
        let left = (1.0 - since.elapsed().as_secs_f32() / 0.18).max(0.0);
        unsafe { UpdateLayeredWindow(self.window, null_mut(), null(), null(), null_mut(), null(), 0, &blend((left * left * 255.0) as u8), ULW_ALPHA) };
        left > 0.0
    }
}

fn blend(share: u8) -> BLENDFUNCTION {
    BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: share, AlphaFormat: 0 }
}
