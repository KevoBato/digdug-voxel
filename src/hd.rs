//! The widescreen 2D view drawn from high-resolution art.
//!
//! The frame is composed at a whole-number multiple of the arcade picture, then scaled to
//! the window. Rows are split between threads so 4K stays playable.
use std::sync::Arc;

use crate::display::{axis, blend, scale_for, Sample};
use crate::hardware::DigDugMachine;
use crate::png::Image;
use crate::texture_pack::{big_code, char_color, Art, TexturePack, BIG_LAYOUT};
use crate::video::{ARCADE_HEIGHT, ARCADE_WIDTH, TILEADDR};

const HUD_ROWS: usize = 16;

/// A picture placed on the layer, in layer pixels.
struct Draw {
    image: Arc<Image>,
    x: i32,
    y: i32,
    flip_x: bool,
    flip_y: bool,
    /// Rows this may touch.
    rows: (i32, i32),
}

pub struct HdRenderer {
    pack: TexturePack,
    size: (usize, usize),
    /// Layer pixels per arcade pixel.
    k: usize,
    width: usize,
    columns: Vec<Sample>,
    rows: Vec<Sample>,
    /// Background and side scenery, rebuilt only when the game changes it.
    base: Vec<u32>,
    base_state: Option<(u8, bool)>,
    layer: Vec<u32>,
    stretched: Vec<u32>,
    output: Vec<u32>,
}

/// Runs `work(first_line, lines)` on bands of whole lines in parallel.
fn in_bands(buffer: &mut [u32], width: usize, work: impl Fn(usize, &mut [u32]) + Sync) {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let lines = (buffer.len() / width).div_ceil(threads);
    std::thread::scope(|scope| {
        for (i, band) in buffer.chunks_mut(lines * width).enumerate() {
            let work = &work;
            scope.spawn(move || work(i * lines, band));
        }
    });
}

impl HdRenderer {
    pub fn new(pack: TexturePack) -> Self {
        Self {
            pack,
            size: (0, 0),
            k: 0,
            width: 0,
            columns: Vec::new(),
            rows: Vec::new(),
            base: Vec::new(),
            base_state: None,
            layer: Vec::new(),
            stretched: Vec::new(),
            output: Vec::new(),
        }
    }

    pub fn present(&mut self, machine: &DigDugMachine, integer_scale: bool, w: usize, h: usize) -> &[u32] {
        self.resize(machine, integer_scale, w, h);
        self.draw_base(machine);
        let draws = self.collect(machine);
        let (width, k) = (self.width, self.k);
        let margin = (width - ARCADE_WIDTH * k) / 2;
        let base = &self.base;
        in_bands(&mut self.layer, width, |first, band| {
            band.copy_from_slice(&base[first * width..first * width + band.len()]);
            let last = first + band.len() / width;
            for draw in &draws {
                draw_picture(draw, first, last, band, width, margin, k);
            }
        });

        let (layer, columns) = (&self.layer, &self.columns);
        in_bands(&mut self.stretched, w, |first, band| {
            for (i, line) in band.chunks_exact_mut(w).enumerate() {
                let source = &layer[(first + i) * width..][..width];
                for (pixel, sample) in line.iter_mut().zip(columns) {
                    *pixel = sample.map_or(0, |(a, b, weight)| blend(source[a], source[b], weight));
                }
            }
        });
        let (stretched, rows) = (&self.stretched, &self.rows);
        in_bands(&mut self.output, w, |first, band| {
            for (i, line) in band.chunks_exact_mut(w).enumerate() {
                match rows[first + i] {
                    None => line.fill(0),
                    Some((a, b, weight)) => {
                        let (above, below) = (&stretched[a * w..][..w], &stretched[b * w..][..w]);
                        for ((pixel, &p), &q) in line.iter_mut().zip(above).zip(below) {
                            *pixel = blend(p, q, weight);
                        }
                    }
                }
            }
        });
        &self.output
    }

    fn resize(&mut self, machine: &DigDugMachine, integer_scale: bool, w: usize, h: usize) {
        if self.size == (w, h) {
            return;
        }
        self.size = (w, h);
        let scale = scale_for(w, h, integer_scale);
        // More detail than the window can show would only cost time.
        self.k = self.pack.scale.min(scale.ceil() as usize).max(1);
        self.pack.set_working_scale(self.k);
        self.pack.preload(&machine.bus.roms);
        let needed = (w as f64 / scale - 1e-6).ceil() as usize;
        self.width = needed.max(ARCADE_WIDTH).next_multiple_of(2) * self.k;
        let height = ARCADE_HEIGHT * self.k;
        self.columns = axis(w, self.width, scale / self.k as f64);
        self.rows = axis(h, height, scale / self.k as f64);
        self.base = vec![0; self.width * height];
        self.base_state = None;
        self.layer = vec![0; self.width * height];
        self.stretched = vec![0; w * height];
        self.output = vec![0; w * h];
    }

    fn draw_base(&mut self, machine: &DigDugMachine) {
        let latch = machine.bus.video_latch;
        // As in `WidePresenter`: only the dirt field continues to the sides.
        let scenery = machine.bus.game_started && latch & 0x0B == 0;
        if self.base_state == Some((latch & 0x3B, scenery)) {
            return;
        }
        self.base_state = Some((latch & 0x3B, scenery));
        self.base.fill(0);
        if latch & 0x08 != 0 {
            return;
        }
        let roms = &machine.bus.roms;
        let (map, bank) = (latch & 3, (latch >> 4) & 3);
        let (k, width) = (self.k, self.width);
        let field = ARCADE_WIDTH * k;
        let margin = (width - field) / 2;
        let mut place = |image: &Image, x: usize, y: usize| {
            for (i, line) in image.px.chunks_exact(image.w).enumerate() {
                let at = (y + i) * width + margin + x;
                // Holes in replacement dirt show black.
                for (to, &p) in self.base[at..at + image.w].iter_mut().zip(line) {
                    *to = blend(0, p & 0x00FF_FFFF, alpha_weight(p));
                }
            }
        };
        match self.pack.get(Art::Background { map, bank }, roms) {
            Some((image, true)) => place(&image, 0, 0),
            _ => {
                for (row, cells) in TILEADDR.iter().enumerate() {
                    for (col, &cell) in cells.iter().enumerate() {
                        let tile = roms.gfx4_playfield[usize::from(cell) + usize::from(map) * 0x400];
                        let art = Art::Dirt { tile, color: (bank << 4) + (tile >> 4) };
                        if let Some((image, _)) = self.pack.get(art, roms) {
                            place(&image, col * 8 * k, row * 8 * k);
                        }
                    }
                }
            }
        }
        if scenery {
            for line in self.base.chunks_exact_mut(width).take((ARCADE_HEIGHT - HUD_ROWS) * k) {
                for x in (0..margin).chain(margin + field..width) {
                    let from = (x as isize - margin as isize).rem_euclid(field as isize) as usize;
                    line[x] = blend(0, line[margin + from], 128);
                }
            }
        }
    }

    /// Lists characters and sprites in the order the hardware draws them.
    fn collect(&mut self, machine: &DigDugMachine) -> Vec<Draw> {
        let (ram, roms) = (&machine.bus.shared_ram, &machine.bus.roms);
        let k = self.k as i32;
        let full = (0, ARCADE_HEIGHT as i32 * k);
        let field = (HUD_ROWS as i32 * k, (ARCADE_HEIGHT - HUD_ROWS) as i32 * k);
        let mut draws = Vec::with_capacity(1100);
        for (row, cells) in TILEADDR.iter().enumerate() {
            for (col, &cell) in cells.iter().enumerate() {
                let byte = ram[usize::from(cell)];
                let color = char_color(byte, machine.bus.video_latch & 0x04 != 0);
                if let Some((image, _)) = self.pack.get(Art::Char { code: byte & 0x7F, color }, roms) {
                    let (x, y) = (col as i32 * 8 * k, row as i32 * 8 * k);
                    draws.push(Draw { image, x, y, flip_x: false, flip_y: false, rows: full });
                }
            }
        }
        for at in (0..128).step_by(2) {
            if ram[0x1B81 + at] & 2 != 0 {
                continue;
            }
            let raw = ram[0x0B80 + at];
            let color = ram[0x0B81 + at] & 0x3F;
            let set = usize::from(color);
            if roms.sprite_clut_rgb[set][0] != 0 && roms.sprite_clut_pen[set][0] != 0x0F {
                continue;
            }
            let flags = ram[0x1B80 + at];
            let big = raw & 0x80 != 0;
            let code = if big { big_code(raw) } else { raw };
            let (double_x, double_y) = (big || flags & 8 != 0, big || flags & 4 != 0);
            let (flip_x, flip_y) = (flags & 2 != 0, flags & 1 != 0);
            let x = i32::from(ram[0x1380 + at]) - 16;
            let mut y = i32::from(ram[0x1381 + at]) - 39;
            if y < 16 {
                y += 256;
            }
            let mut push = |image, x: i32, y: i32| {
                draws.push(Draw { image, x: x * k, y: y * k, flip_x, flip_y, rows: field });
            };
            if big {
                if let Some((image, true)) = self.pack.get(Art::BigSprite { code, color }, roms) {
                    push(image, x, y);
                    continue;
                }
            }
            for part_y in 0..1 + usize::from(double_y) {
                for part_x in 0..1 + usize::from(double_x) {
                    // The hardware swaps rows only for sprites doubled both ways.
                    let from_x = if flip_x && double_x { 1 - part_x } else { part_x };
                    let from_y = if flip_y && double_x && double_y { 1 - part_y } else { part_y };
                    let offset = if double_x { BIG_LAYOUT[from_y][from_x] } else { [0, 3][from_y] };
                    let art = Art::Sprite { code: code.wrapping_add(offset), color };
                    if let Some((image, _)) = self.pack.get(art, roms) {
                        push(image, x + part_x as i32 * 16, y + part_y as i32 * 16);
                    }
                }
            }
        }
        draws
    }
}

fn alpha_weight(pixel: u32) -> u32 {
    let alpha = pixel >> 24;
    alpha + (alpha >> 7)
}

fn draw_picture(draw: &Draw, first: usize, last: usize, band: &mut [u32], width: usize, margin: usize, k: usize) {
    let image = &draw.image;
    let (w, h) = (image.w as i32, image.h as i32);
    let top = draw.y.max(draw.rows.0).max(first as i32);
    let bottom = (draw.y + h).min(draw.rows.1).min(last as i32);
    let left = draw.x.max(0);
    let right = (draw.x + w).min((ARCADE_WIDTH * k) as i32);
    for y in top..bottom {
        let from_y = if draw.flip_y { h - 1 - (y - draw.y) } else { y - draw.y };
        let source = &image.px[(from_y * w) as usize..][..w as usize];
        let line = &mut band[(y as usize - first) * width + margin..][..ARCADE_WIDTH * k];
        for x in left..right {
            let from_x = if draw.flip_x { w - 1 - (x - draw.x) } else { x - draw.x };
            let pixel = source[from_x as usize];
            let weight = alpha_weight(pixel);
            if weight != 0 {
                let to = &mut line[x as usize];
                *to = if weight == 256 { pixel & 0x00FF_FFFF } else { blend(*to, pixel & 0x00FF_FFFF, weight) };
            }
        }
    }
}
