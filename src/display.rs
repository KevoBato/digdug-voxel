//! Widescreen presentation of the original 2D picture at any window size.
//!
//! The 224x288 picture keeps square pixels and stays centered. During play, the dirt and
//! sky art continues, dimmed, to the left and right so a 16:9 screen has no empty bars.
//! This is scenery only: the playable field is unchanged.
use std::path::PathBuf;

use crate::session::Session;
use crate::hd::HdRenderer;
use crate::texture_pack::TexturePack;
use crate::video::{ARCADE_HEIGHT, ARCADE_WIDTH, TILEADDR};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisplayOptions {
    pub fullscreen: bool,
    pub window_size: Option<(usize, usize)>,
    pub integer_scale: bool,
    pub texture_pack: Option<PathBuf>,
}

impl DisplayOptions {
    /// Reads `--fullscreen`, `--window-size WxH`, `--integer-scale` and
    /// `--texture-pack FOLDER`, ignoring other flags.
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.iter();
        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--fullscreen" => options.fullscreen = true,
                "--integer-scale" => options.integer_scale = true,
                "--window-size" => {
                    let size = args.next().and_then(|v| v.split_once('x')).and_then(|(w, h)| {
                        let (w, h) = (w.parse().ok()?, h.parse().ok()?);
                        ((ARCADE_WIDTH..=7680).contains(&w) && (ARCADE_HEIGHT..=4320).contains(&h)).then_some((w, h))
                    });
                    options.window_size =
                        Some(size.ok_or("--window-size needs WIDTHxHEIGHT, from 224x288 to 7680x4320")?);
                }
                "--texture-pack" => {
                    options.texture_pack = Some(args.next().ok_or("--texture-pack needs a folder")?.into());
                }
                _ => {}
            }
        }
        Ok(options)
    }

    pub fn widescreen(&self) -> bool {
        self.fullscreen || self.window_size.is_some() || self.texture_pack.is_some()
    }
}

/// Where one output pixel samples: two source pixels and the blend toward the second
/// (0..=256). `None` is outside the picture.
pub(crate) type Sample = Option<(usize, usize, u32)>;

pub(crate) fn axis(output: usize, source: usize, scale: f64) -> Vec<Sample> {
    (0..output)
        .map(|i| {
            let position = (i as f64 + 0.5 - output as f64 / 2.0) / scale + source as f64 / 2.0;
            if position < 0.0 || position >= source as f64 {
                return None;
            }
            // Blend only the output pixels that straddle two source pixels. Whole-number
            // scales never straddle, so they stay exact.
            let texel = position - 0.5;
            let blend = ((texel - texel.floor() - 0.5) * scale + 0.5).clamp(0.0, 1.0);
            let clamp = |v: f64| v.clamp(0.0, source as f64 - 1.0) as usize;
            Some((clamp(texel.floor()), clamp(texel.floor() + 1.0), (blend * 256.0).round() as u32))
        })
        .collect()
}

pub(crate) fn blend(a: u32, b: u32, weight: u32) -> u32 {
    if weight == 0 || a == b {
        return a;
    }
    let mix = |shift: u32| {
        let channel = |c: u32| (c >> shift) & 0xFF;
        ((channel(a) * (256 - weight) + channel(b) * weight) >> 8) << shift
    };
    mix(16) | mix(8) | mix(0)
}

pub(crate) fn scale_for(width: usize, height: usize, integer: bool) -> f64 {
    let fit = (width as f64 / ARCADE_WIDTH as f64).min(height as f64 / ARCADE_HEIGHT as f64);
    if integer { fit.floor().max(1.0) } else { fit }
}

pub struct WidePresenter {
    integer_scale: bool,
    size: (usize, usize),
    source_width: usize,
    columns: Vec<Sample>,
    rows: Vec<Sample>,
    wide: Vec<u32>,
    stretched: Vec<u32>,
    output: Vec<u32>,
    hd: Option<HdRenderer>,
}

impl WidePresenter {
    /// Also opens the texture pack, if one was chosen.
    pub fn from_options(options: &DisplayOptions) -> Result<Self, String> {
        let mut presenter = Self::new(options.integer_scale);
        if let Some(folder) = &options.texture_pack {
            let pack = TexturePack::open(folder)?;
            eprintln!("Texture pack: {} pictures, up to {}x", pack.count, pack.scale);
            presenter.hd = Some(HdRenderer::new(pack));
        }
        Ok(presenter)
    }

    pub fn new(integer_scale: bool) -> Self {
        Self {
            integer_scale,
            size: (0, 0),
            source_width: 0,
            columns: Vec::new(),
            rows: Vec::new(),
            wide: Vec::new(),
            stretched: Vec::new(),
            output: Vec::new(),
            hd: None,
        }
    }

    pub fn has_pack(&self) -> bool {
        self.hd.is_some()
    }

    fn resize(&mut self, width: usize, height: usize) {
        if self.size == (width, height) {
            return;
        }
        self.size = (width, height);
        let scale = scale_for(width, height, self.integer_scale);
        // Even, so the 224-pixel picture is centered on whole pixels.
        let needed = (width as f64 / scale - 1e-6).ceil() as usize;
        self.source_width = needed.max(ARCADE_WIDTH).next_multiple_of(2);
        self.columns = axis(width, self.source_width, scale);
        self.rows = axis(height, ARCADE_HEIGHT, scale);
        self.wide = vec![0; self.source_width * ARCADE_HEIGHT];
        self.stretched = vec![0; width * ARCADE_HEIGHT];
        self.output = vec![0; width * height];
    }

    /// Returns a `width * height` picture ready to show without further scaling.
    pub fn present(
        &mut self,
        session: &Session,
        arcade: &[u32; ARCADE_WIDTH * ARCADE_HEIGHT],
        width: usize,
        height: usize,
    ) -> &[u32] {
        if self.hd.is_some() {
            let hd = self.hd.as_mut().unwrap();
            return hd.present(session, self.integer_scale, width, height);
        }
        self.resize(width, height);
        self.compose(session, arcade);
        for (source, line) in self.wide.chunks_exact(self.source_width).zip(self.stretched.chunks_exact_mut(width)) {
            for (pixel, sample) in line.iter_mut().zip(&self.columns) {
                *pixel = sample.map_or(0, |(a, b, weight)| blend(source[a], source[b], weight));
            }
        }
        for (line, sample) in self.output.chunks_exact_mut(width).zip(&self.rows) {
            let row = |r: usize| &self.stretched[r * width..(r + 1) * width];
            match *sample {
                None => line.fill(0),
                Some((a, _, 0)) => line.copy_from_slice(row(a)),
                Some((a, b, weight)) => {
                    for ((pixel, &above), &below) in line.iter_mut().zip(row(a)).zip(row(b)) {
                        *pixel = blend(above, below, weight);
                    }
                }
            }
        }
        &self.output
    }

    fn compose(&mut self, session: &Session, arcade: &[u32; ARCADE_WIDTH * ARCADE_HEIGHT]) {
        let margin = (self.source_width - ARCADE_WIDTH) / 2;
        let backdrop = session.world.backdrop;
        // Backdrop 0 is the dirt field; the others are for the title.
        let scenery = backdrop.map == 0 && !backdrop.black;
        let roms = &session.roms;
        for (y, line) in self.wide.chunks_exact_mut(self.source_width).enumerate() {
            line.fill(0);
            let (row, py) = (y / 8, y % 8);
            // The sky reaches the top edge; the status rows at the bottom stay black.
            if scenery && row < 34 {
                for (x, pixel) in line.iter_mut().enumerate() {
                    if (margin..margin + ARCADE_WIDTH).contains(&x) {
                        continue;
                    }
                    let field_x = (x as isize - margin as isize).rem_euclid(ARCADE_WIDTH as isize) as usize;
                    let tile = usize::from(roms.gfx4_playfield[usize::from(TILEADDR[row][field_x / 8])]);
                    let pen = usize::from(roms.bgtiles_decoded[tile][py][field_x % 8] & 3);
                    let color = roms.tile_clut_rgb[(16 * usize::from(backdrop.colours) + (tile >> 4)) & 0x3F][pen];
                    *pixel = blend(0, color, 128);
                }
            }
            line[margin..margin + ARCADE_WIDTH].copy_from_slice(&arcade[y * ARCADE_WIDTH..(y + 1) * ARCADE_WIDTH]);
        }
    }
}

/// Shows a finished picture in the window without the graphics card, as large
/// as fits with its shape kept.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn show_scaled(window: &mut minifb::Window, pixels: &[u32], w: usize, h: usize) -> minifb::Result<()> {
    // On Linux minifb 0.27 writes outside its picture when it scales one to
    // fit, so give it one of the window's own size.
    #[cfg(target_os = "linux")]
    {
        let (ww, wh) = window.get_size();
        if (ww, wh) != (w, h) {
            return window.update_with_buffer(&fit(pixels, (w, h), (ww, wh)), ww, wh);
        }
    }
    window.update_with_buffer(&pixels[..w * h], w, h)
}

/// How minifb should scale what `show_scaled` gives it.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub const SCALE_MODE: minifb::ScaleMode =
    if cfg!(target_os = "linux") { minifb::ScaleMode::Stretch } else { minifb::ScaleMode::AspectRatioStretch };

/// Scales a picture to fit in `size`, in the middle, with black around it.
#[cfg(any(test, target_os = "linux"))]
fn fit(pixels: &[u32], (w, h): (usize, usize), (ww, wh): (usize, usize)) -> Vec<u32> {
    let k = (ww as f64 / w as f64).min(wh as f64 / h as f64);
    let place = |window: usize, size: usize| -> Vec<Option<usize>> {
        let shown = ((size as f64 * k).round() as usize).clamp(1, window.max(1));
        let start = (window - shown.min(window)) / 2;
        (0..window).map(|i| i.checked_sub(start).filter(|i| *i < shown).map(|i| i * size / shown)).collect()
    };
    let (columns, rows) = (place(ww, w), place(wh, h));
    let mut out = vec![0; ww * wh];
    for (line, row) in out.chunks_exact_mut(ww.max(1)).zip(&rows) {
        let Some(row) = row else { continue };
        for (pixel, column) in line.iter_mut().zip(&columns) {
            *pixel = column.map_or(0, |x| pixels[row * w + x]);
        }
    }
    out
}

/// Primary monitor size in physical pixels. Call before creating any window: it also
/// stops Windows from rescaling this process on displays set above 100%.
#[cfg(windows)]
pub fn monitor_size() -> (usize, usize) {
    use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        (GetSystemMetrics(SM_CXSCREEN).max(224) as usize, GetSystemMetrics(SM_CYSCREEN).max(288) as usize)
    }
}

#[cfg(target_os = "linux")]
pub fn monitor_size() -> (usize, usize) {
    let [_, _, w, h] = crate::linux::monitor().unwrap_or([0, 0, 1920, 1080]);
    (w.max(224) as usize, h.max(288) as usize)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn monitor_size() -> (usize, usize) {
    (1920, 1080)
}

/// A window's look and place before it filled the screen.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Windowed {
    style: isize,
    rect: [i32; 4],
}

/// Makes the window fill its monitor, or puts it back in a frame where it
/// was before (`saved`), or in the middle if it never had one.
#[cfg(windows)]
pub fn set_fullscreen(window: *mut std::ffi::c_void, on: bool, saved: &mut Option<Windowed>) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, SetWindowPos, GWL_STYLE, SWP_FRAMECHANGED, SWP_NOZORDER,
        SWP_SHOWWINDOW, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
    };
    if window.is_null() {
        return;
    }
    // SAFETY: `window` is this program's own open window, on this thread.
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
            return;
        }
        let m = info.rcMonitor;
        let screen = [m.left, m.top, m.right, m.bottom];
        let (style, [x0, y0, x1, y1]) = if on {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(window, &mut r);
            let rect = [r.left, r.top, r.right, r.bottom];
            *saved = Some(Windowed { style: GetWindowLongPtrW(window, GWL_STYLE), rect });
            ((WS_POPUP | WS_VISIBLE) as isize, screen)
        } else {
            let (w, h) = ((screen[2] - screen[0]) * 2 / 3, (screen[3] - screen[1]) * 2 / 3);
            let (x, y) = (screen[0] + w / 4, screen[1] + h / 4);
            let middle = Windowed { style: (WS_OVERLAPPEDWINDOW | WS_VISIBLE) as isize, rect: [x, y, x + w, y + h] };
            let back = saved.take().unwrap_or(middle);
            (back.style, back.rect)
        };
        SetWindowLongPtrW(window, GWL_STYLE, style);
        let flags = SWP_NOZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW;
        SetWindowPos(window, std::ptr::null_mut(), x0, y0, x1 - x0, y1 - y0, flags);
    }
}

#[cfg(target_os = "linux")]
pub fn set_fullscreen(window: *mut std::ffi::c_void, on: bool, saved: &mut Option<Windowed>) {
    let mut place = saved.take().map(|w| w.rect);
    crate::linux::set_fullscreen(window as std::ffi::c_ulong, on, &mut place);
    *saved = place.map(|rect| Windowed { style: 0, rect });
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn set_fullscreen(_: *mut std::ffi::c_void, _: bool, _: &mut Option<Windowed>) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<DisplayOptions, String> {
        DisplayOptions::parse(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn options_validate_window_sizes() {
        assert!(!parse(&["--headless-test"]).unwrap().widescreen());
        assert!(parse(&["--fullscreen"]).unwrap().widescreen());
        assert_eq!(parse(&["--window-size", "1280x720"]).unwrap().window_size, Some((1280, 720)));
        for bad in ["", "1280", "0x0", "99999x720", "-5x300"] {
            assert!(parse(&["--window-size", bad]).is_err(), "{bad}");
        }
        assert!(parse(&["--window-size"]).is_err());
    }

    #[test]
    fn a_picture_fits_any_window_with_its_shape_kept() {
        let picture = [1, 2, 3, 4];
        assert_eq!(fit(&picture, (2, 2), (2, 2)), picture);
        assert_eq!(fit(&picture, (2, 2), (4, 2)), [0, 1, 2, 0, 0, 3, 4, 0]);
        assert_eq!(fit(&picture, (2, 2), (2, 4)), [0, 0, 1, 2, 3, 4, 0, 0]);
        assert_eq!(fit(&picture, (2, 2), (4, 4)), [1, 1, 2, 2, 1, 1, 2, 2, 3, 3, 4, 4, 3, 3, 4, 4]);
        for size in [(1, 1), (1, 500), (333, 7), (0, 0)] {
            assert_eq!(fit(&picture, (2, 2), size).len(), size.0 * size.1);
        }
    }

    #[test]
    fn whole_number_scales_are_exact_and_centered() {
        // 1440p is exactly five times the arcade height.
        assert_eq!(scale_for(2560, 1440, false), 5.0);
        let rows = axis(1440, 288, 5.0);
        for (i, sample) in rows.iter().enumerate() {
            let (a, b, weight) = sample.unwrap();
            assert_eq!(if weight == 256 { b } else { assert_eq!(weight, 0); a }, i / 5);
        }
        // Integer scaling at 1080p is 3x with equal bars above and below.
        assert_eq!(scale_for(1920, 1080, true), 3.0);
        let rows = axis(1080, 288, 3.0);
        assert_eq!(rows.iter().take_while(|r| r.is_none()).count(), 108);
        assert_eq!(rows.iter().rev().take_while(|r| r.is_none()).count(), 108);
    }

    #[test]
    fn smooth_scaling_fills_1080p_without_leaving_the_picture() {
        assert_eq!(scale_for(1920, 1080, false), 3.75);
        for (output, source) in [(1080, 288), (1920, 512)] {
            let samples = axis(output, source, 3.75);
            assert!(samples.iter().all(|s| matches!(s, Some((a, b, w)) if *a < source && *b < source && *w <= 256)));
        }
    }
}
