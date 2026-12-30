//! A picture in the window before the graphics card is ready to draw one.
//!
//! Getting hold of the card and filling it takes nearly all the time the game needs to start. A new window is white
//! until somebody draws in it, so this draws without the card and hands Windows the finished picture. It stays until
//! the first frame replaces it.

use super::canvas::Canvas;
use super::gfx::{GLYPH, SCREEN, SOLID, area_in, scale_in};
use super::text::Type;
use winit::window::Window;

pub struct Still {
    size: (u32, u32),
    /// Red, green and blue in the lowest three bytes, row by row from the top.
    pixels: Vec<u32>,
}

/// Lays a colour over a pixel, `cover` of it from 0 to 1.
fn blend(under: &mut u32, [r, g, b, _]: [u8; 4], cover: f32) {
    let mix = |shift: u32, c: u8| {
        let old = (*under >> shift & 0xff) as f32;
        ((old + (c as f32 - old) * cover + 0.5) as u32) << shift
    };
    *under = mix(16, r) | mix(8, g) | mix(0, b);
}

impl Still {
    /// Draws a page as big as the window, with the bars it will have. Only boxes and text come out.
    pub fn new(size: (u32, u32), page: impl FnOnce(&mut Canvas, &mut Type)) -> Self {
        let (mut canvas, mut text) = (Canvas::default(), Type::default());
        text.set_scale(scale_in(size));
        page(&mut canvas, &mut text);
        let letters = text.take_new();
        let (x, y, w, h) = area_in(size);
        let (across, down) = (w / SCREEN.0, h / SCREEN.1);
        let wide = size.0 as usize;
        let mut pixels = vec![0; wide * size.1 as usize];
        for q in &canvas.quads {
            // A pixel is in if its middle is, as on the graphics card.
            let column = |v: f32| (x + v * across).round().clamp(0.0, size.0 as f32) as usize;
            let line = |v: f32| (y + v * down).round().clamp(0.0, size.1 as f32) as usize;
            let (left, right) = (column(q.centre[0] - q.right[0]), column(q.centre[0] + q.right[0]));
            let (top, bottom) = (line(q.centre[1] - q.down[1]), line(q.centre[1] + q.down[1]));
            let rows = pixels.chunks_exact_mut(wide).take(bottom).skip(top).map(|row| &mut row[left..right]);
            let solid = q.colour[3] as f32 / 255.0;
            match q.kind & 0xff {
                // Nearly all of the picture is sky, and nothing is on the screen until this is done.
                SOLID if q.colour[3] == 255 => {
                    let [r, g, b, _] = q.colour;
                    rows.for_each(|row| row.fill(u32::from_be_bytes([0, r, g, b])));
                }
                SOLID => rows.flatten().for_each(|p| blend(p, q.colour, solid)),
                GLYPH => {
                    let corner = (q.uv[0] as u32, q.uv[1] as u32);
                    let Some((place, cover)) = letters.iter().find(|l| (l.0.0, l.0.1) == corner) else { continue };
                    for (row, cover) in rows.zip(cover.chunks_exact(place.2 as usize)) {
                        row.iter_mut().zip(cover).for_each(|(p, c)| blend(p, q.colour, solid * *c as f32 / 255.0));
                    }
                }
                other => log::warn!("a still picture cannot show quads of kind {other}"),
            }
        }
        Self { size, pixels }
    }

    /// The picture as RGBA rows.
    pub fn rgba(&self) -> Vec<u8> {
        self.pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect()
    }

    /// Shows a window that is still hidden, with this in it from the first moment.
    pub fn show(&self, window: &Window) {
        #[cfg(windows)]
        if let Some(cloak) = system::Cloak::over(window) {
            window.set_visible(true);
            cloak.paint_under(self);
            return;
        }
        window.set_visible(true);
    }
}

#[cfg(windows)]
mod system {
    use super::Still;
    use core::ffi::c_void;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::window::Window;

    const DWMWA_CLOAK: u32 = 13;
    const DIB_RGB_COLORS: u32 = 0;

    /// BITMAPINFOHEADER. The colour table that may follow it is not for pixels of 32 bits.
    #[repr(C)]
    #[derive(Default)]
    struct Header {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bits: u16,
        /// None, and then the rest may be nought.
        compression: u32,
        bytes: u32,
        per_metre: [i32; 2],
        colours: [u32; 2],
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDC(window: *mut c_void) -> *mut c_void;
        fn ReleaseDC(window: *mut c_void, dc: *mut c_void) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        #[rustfmt::skip]
        fn SetDIBitsToDevice(
            dc: *mut c_void, x: i32, y: i32, w: u32, h: u32, from_x: i32, from_y: i32, first: u32, lines: u32,
            bits: *const c_void, header: *const Header, usage: u32,
        ) -> i32;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(window: *mut c_void, attribute: u32, value: *const c_void, bytes: u32) -> i32;
    }

    /// Keeps a window from being seen while Windows takes it to be there, which it has to be to be painted. Otherwise it
    /// can be seen white for a moment. It comes off when dropped.
    pub struct Cloak<'a>(*mut c_void, core::marker::PhantomData<&'a Window>);

    impl<'a> Cloak<'a> {
        pub fn over(window: &'a Window) -> Option<Self> {
            let RawWindowHandle::Win32(h) = window.window_handle().ok()?.as_raw() else { return None };
            let cloak = Self(h.hwnd.get() as *mut c_void, core::marker::PhantomData);
            cloak.set(true);
            Some(cloak)
        }

        fn set(&self, on: bool) {
            let on = on as i32;
            // SAFETY: the value is a BOOL, which is four bytes, and is only read during the call. The window stays open
            // as long as it is borrowed. If this fails the window is only seen a little too soon.
            unsafe { DwmSetWindowAttribute(self.0, DWMWA_CLOAK, (&raw const on).cast(), size_of::<i32>() as u32) };
        }

        pub fn paint_under(&self, still: &Still) {
            let (w, h) = still.size;
            // A height below nought says that the first row is the top one.
            let header = Header { size: size_of::<Header>() as u32, width: w as i32, height: -(h as i32), planes: 1, bits: 32, ..Default::default() };
            // SAFETY: the window stays open as long as it is borrowed.
            let dc = unsafe { GetDC(self.0) };
            if dc.is_null() {
                return;
            }
            // SAFETY: there are `w` times `h` pixels of four bytes, as the header says. They and the header are only read,
            // and only during the call. `dc` is given back once and not used after.
            unsafe {
                SetDIBitsToDevice(dc, 0, 0, w, h, 0, 0, 0, h, still.pixels.as_ptr().cast(), &header, DIB_RGB_COLORS);
                ReleaseDC(self.0, dc);
            }
        }
    }

    impl Drop for Cloak<'_> {
        fn drop(&mut self) {
            self.set(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::canvas::{Area, Colour};
    use crate::engine::text::{Align, Style};

    const RED: Colour = Colour::hex(0xFF0000);

    #[test]
    fn boxes_land_where_the_graphics_card_would_put_them() {
        // Twice as wide as the game's shape, so there are bars at the sides.
        let still = Still::new((384, 108), |c, _| {
            c.fill(Area::new(0.0, 0.0, SCREEN.0, SCREEN.1), Colour::WHITE);
            c.fill(Area::new(100.0, 200.0, 50.0, 30.0), RED);
            c.fill(Area::new(1900.0, 1070.0, 20.0, 500.0), RED.fade(0.5));
        });
        let at = |x: usize, y: usize| still.pixels[y * 384 + x];
        assert_eq!((at(95, 50), at(96, 50), at(287, 50), at(288, 50)), (0, 0xFFFFFF, 0xFFFFFF, 0));
        assert_eq!((at(105, 20), at(106, 20), at(110, 22), at(111, 22), at(110, 23)), (0xFFFFFF, 0xFF0000, 0xFF0000, 0xFFFFFF, 0xFFFFFF));
        assert_eq!(at(287, 107), 0xFF7F7F, "half of it shows through");
        assert_eq!(still.rgba()[(20 * 384 + 106) * 4..][..4], [255, 0, 0, 255]);
    }

    #[test]
    fn letters_come_out_and_a_tiny_window_does_no_harm() {
        let page = |c: &mut Canvas, t: &mut Type| {
            t.line(c, "UNICORN", SCREEN.0 / 2.0, 500.0, Align::Centre, Style::new(72.0, Colour::WHITE).outlined(3.5));
        };
        let still = Still::new((1280, 720), page);
        let white = still.pixels.iter().filter(|p| **p == 0xFFFFFF).count();
        assert!((1000..20_000).contains(&white), "{white} white pixels");
        for size in [(1, 1), (3, 900), (900, 3)] {
            assert_eq!(Still::new(size, page).pixels.len(), (size.0 * size.1) as usize);
        }
    }
}
