//! Finer dirt for the 3D views: every arcade pixel of the field becomes
//! `D` by `D` small cubes with pebbles, cracks, rough tunnel walls, loose
//! crumbs and soft shade.
//!
//! Only looks are added. `Heightfield` still says where dirt and tunnels are,
//! and nothing here is ever read by the game. Both renderers draw from the
//! same heights and colours, so they show the same picture. After digging,
//! only the blocks around the change are worked out again.
use std::sync::{Arc, OnceLock};

use crate::figures::{Face, Model};
use crate::modes::{fog_amount, mix_rgb, scale_rgb, Camera, Heightfield, Surface};
use crate::scene::{FIELD_ROWS, W};

/// Small cubes along one arcade pixel.
pub const D: usize = 4;
pub const FINE_W: usize = W * D;
pub const FINE_ROWS: usize = FIELD_ROWS * D;
/// Each level after the first is half the size, for dirt far away.
pub const LEVELS: usize = 4;
/// Side of the square of cells whose shape goes to the graphics card at once.
pub const CHUNK: usize = 32;
pub const CHUNKS_X: usize = W / CHUNK;
pub const CHUNKS_Y: usize = FIELD_ROWS / CHUNK;
/// Side of the square of cells worked out again at once. No light or edge
/// reaches further than this.
const BLOCK: usize = 8;
const BLOCKS_X: usize = W / BLOCK;
const BLOCKS_Y: usize = FIELD_ROWS / BLOCK;
pub const SIDE: usize = BLOCK * D;
/// Height of one small cube.
const CUBE: f32 = 1.0 / D as f32;
/// The pattern of stones on tunnel walls: small cubes along and down.
pub const WALL_W: usize = 256;
pub const WALL_H: usize = 64;
/// Brightness of walls that face left, right, up and down the arcade screen.
pub const SIDES: [f32; 4] = [0.94, 0.64, 0.86, 0.70];
/// Walls taller than this show the stony pattern; lower ones (the sides of
/// pebbles) carry the colour of their top down.
pub const TALL: f32 = 0.9;

fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    h ^ h >> 15
}

/// 0 to 1, the same every time for the same place.
pub(crate) fn chance(x: i32, y: i32, seed: u32) -> f32 {
    (hash(x, y, seed) >> 8) as f32 / 16_777_216.0
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Smoothly changing noise, 0 to 1, with bumps `size` apart.
fn noise(x: f32, y: f32, size: f32, seed: u32) -> f32 {
    let (x, y) = (x / size, y / size);
    let (x0, y0) = (x.floor(), y.floor());
    let (tx, ty) = (smooth(x - x0), smooth(y - y0));
    let at = |dx: i32, dy: i32| chance(x0 as i32 + dx, y0 as i32 + dy, seed);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * tx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * tx;
    top + (bottom - top) * ty
}

/// What never changes: where pebbles and cracks lie, and how rough edges are.
struct Patterns {
    /// Brightness of undug dirt (128 is unchanged), and its height in cubes.
    shade: Vec<u8>,
    lift: Vec<i8>,
    /// The same for tunnel floors.
    floor_shade: Vec<u8>,
    floor_lift: Vec<i8>,
    /// How far edges are bitten away, 0 to 255.
    rough: Vec<u8>,
    /// Stones and cracks on walls, in three sizes. Alpha is how much of the
    /// dirt's own colour to keep (128 is all of it); the rest is added.
    wall: [Vec<u32>; 3],
}

fn patterns() -> &'static Patterns {
    static ONCE: OnceLock<Patterns> = OnceLock::new();
    ONCE.get_or_init(Patterns::new)
}

/// Makes what never changes, rocks included: a moment's work, best done
/// before a picture waits for it.
pub fn prepare() {
    patterns();
    crate::boulder::model(0, false, 0);
}

/// The wall pattern at one of three sizes, for the graphics card.
pub fn wall_pattern(level: usize) -> &'static [u32] {
    &patterns().wall[level]
}

impl Patterns {
    fn new() -> Self {
        let size = FINE_W * FINE_ROWS;
        let mut p = Self {
            shade: vec![128; size],
            lift: vec![0; size],
            floor_shade: vec![128; size],
            floor_lift: vec![0; size],
            rough: vec![0; size],
            wall: Self::walls(),
        };
        for y in 0..FINE_ROWS {
            for x in 0..FINE_W {
                let i = y * FINE_W + x;
                let (fx, fy) = (x as f32, y as f32);
                let (ix, iy) = (x as i32, y as i32);
                let fine = chance(ix, iy, 1) - 0.5;
                let lumps = noise(fx, fy, 3.5, 2) - 0.5;
                let broad = noise(fx, fy, 26.0, 3) - 0.5;
                p.shade[i] = (128.0 * (1.0 + 0.06 * fine + 0.10 * lumps + 0.10 * broad)) as u8;
                p.floor_shade[i] = (128.0 * (1.0 + 0.16 * fine + 0.30 * lumps + 0.18 * broad)) as u8;
                let rough = 0.78 * noise(fx, fy, 6.5, 4) + 0.22 * chance(ix / 2, iy / 2, 5);
                p.rough[i] = (rough * 255.0) as u8;
            }
        }
        // Pebbles, a few in every patch, and thin cracks.
        let patch = 28;
        for py in 0..(FINE_ROWS / patch + 1) as i32 {
            for px in 0..(FINE_W / patch + 1) as i32 {
                let count = (chance(px, py, 10) * 3.4) as u32;
                for n in 0..count {
                    let c = |k| chance(px, py, 11 + n * 8 + k);
                    let at = ((px as f32 + c(0)) * patch as f32, (py as f32 + c(1)) * patch as f32);
                    let r = 0.8 + 2.1 * c(2) * c(2);
                    let light = if c(3) < 0.62 { 0.74 + 0.12 * c(4) } else { 1.16 + 0.1 * c(4) };
                    pebble(&mut p.shade, &mut p.lift, at, r, light);
                }
                for n in 0..2 + (chance(px, py, 40) * 4.0) as u32 {
                    let c = |k| chance(px, py, 41 + n * 8 + k);
                    let at = ((px as f32 + c(0)) * patch as f32, (py as f32 + c(1)) * patch as f32);
                    pebble(&mut p.floor_shade, &mut p.floor_lift, at, 0.75 + 1.7 * c(2) * c(2), 1.2 + 0.45 * c(3));
                }
                if chance(px, py, 80) < 0.14 {
                    let mut at = (px as f32 * patch as f32 + 14.0, py as f32 * patch as f32 + 14.0);
                    let mut way = chance(px, py, 81) * std::f32::consts::TAU;
                    for step in 0..14 + (chance(px, py, 82) * 26.0) as i32 {
                        way += (chance(px + step, py, 83) - 0.5) * 0.5;
                        way += if step % 9 == 8 { (chance(px, py + step, 84) - 0.5) * 1.8 } else { 0.0 };
                        at = (at.0 + way.cos() * 0.8, at.1 + way.sin() * 0.8);
                        if at.0 >= 0.0 && at.1 >= 0.0 && at.0 < FINE_W as f32 && at.1 < FINE_ROWS as f32 {
                            let i = at.1 as usize * FINE_W + at.0 as usize;
                            (p.shade[i], p.lift[i]) = (98, -1);
                        }
                    }
                }
            }
        }
        p
    }

    fn walls() -> [Vec<u32>; 3] {
        // Kept as (share of the dirt's colour, added red, green, blue).
        let mut t = vec![[1.0f32, 0.0, 0.0, 0.0]; WALL_W * WALL_H];
        let around = |x: i32| x.rem_euclid(WALL_W as i32) as usize;
        for y in 0..WALL_H {
            for x in 0..WALL_W {
                let (fx, fy) = (x as f32, y as f32);
                // Settled in layers: long across, thin down.
                let layers = noise(fx / 9.0, fy, 2.6, 90) - 0.5;
                let lumps = noise(fx, fy, 3.2, 91) - 0.5;
                let fine = chance(x as i32, y as i32, 92) - 0.5;
                t[y * WALL_W + x][0] = 1.0 + 0.26 * layers + 0.14 * lumps + 0.07 * fine;
            }
        }
        // Set-in stones, largest first, lit from above.
        for n in 0..120 {
            let c = |k| chance(n, k, 93);
            let (cx, cy) = (c(0) * WALL_W as f32, c(1) * WALL_H as f32);
            let big = 1.0 - n as f32 / 120.0;
            let (rx, ry) = (0.9 + 3.4 * big * c(2) + big, 0.8 + 2.2 * big * c(3) + 0.6 * big);
            let tone = 0.80 + 0.45 * c(4);
            let warm = c(5);
            for dy in -6..=6i32 {
                for dx in -7..=7i32 {
                    let y = cy as i32 + dy;
                    if !(0..WALL_H as i32).contains(&y) {
                        continue;
                    }
                    let (ex, ey) = (dx as f32 / rx, dy as f32 / ry);
                    let far = ex.abs().powf(2.4) + ey.abs().powf(2.4);
                    let texel = &mut t[y as usize * WALL_W + around(cx as i32 + dx)];
                    if far <= 1.0 {
                        let lit = tone * (1.0 - 0.42 * ey - 0.14 * ex + 0.12 * (chance(dx, dy, n as u32) - 0.5));
                        let stone = [0.60 + 0.10 * warm, 0.44, 0.30 - 0.06 * warm];
                        *texel = [0.36 * lit, 0.62 * stone[0] * lit, 0.62 * stone[1] * lit, 0.62 * stone[2] * lit];
                    } else if far < 2.1 && ey > -0.2 {
                        // The gap under and beside a stone.
                        texel.iter_mut().for_each(|v| *v *= 0.80);
                    }
                }
            }
        }
        // Cracks running down.
        for n in 0..9 {
            let mut x = chance(n, 0, 94) * WALL_W as f32;
            let top = (chance(n, 1, 94) * 34.0) as i32;
            for y in top..(top + 10 + (chance(n, 2, 94) * 26.0) as i32).min(WALL_H as i32) {
                x += (chance(n, y, 95) - 0.5) * 2.2;
                t[y as usize * WALL_W + around(x as i32)].iter_mut().for_each(|v| *v *= 0.66);
            }
        }
        let pack = |t: &[[f32; 4]]| -> Vec<u32> {
            let part = |v: f32, full: f32| (v * full).clamp(0.0, 255.0) as u32;
            t.iter().map(|v| part(v[0], 128.0) << 24 | part(v[1], 255.0) << 16 | part(v[2], 255.0) << 8 | part(v[3], 255.0)).collect()
        };
        let first = pack(&t);
        let second = halved(&first, WALL_W, WALL_H);
        let third = halved(&second, WALL_W / 2, WALL_H / 2);
        [first, second, third]
    }
}

/// Lays a round pebble, lit from the upper left.
fn pebble(shade: &mut [u8], lift: &mut [i8], (cx, cy): (f32, f32), r: f32, light: f32) {
    let n = r.ceil() as i32 + 1;
    for dy in -n..=n {
        for dx in -n..=n {
            let (x, y) = (cx as i32 + dx, cy as i32 + dy);
            if x < 0 || y < 0 || x >= FINE_W as i32 || y >= FINE_ROWS as i32 {
                continue;
            }
            // Around a corner between cubes, so small ones come out square.
            let far = (dx as f32 + 0.5).hypot(dy as f32 + 0.5) / r;
            if far <= 1.0 {
                let i = y as usize * FINE_W + x as usize;
                shade[i] = (128.0 * light * (1.0 - 0.06 * (dx + dy) as f32 / r.max(1.0))) as u8;
                lift[i] = 1 + i8::from(r > 2.2 && far < 0.62);
            }
        }
    }
}

/// A picture at half the size, each pixel the average of four.
fn halved(from: &[u32], w: usize, h: usize) -> Vec<u32> {
    let mut out = vec![0; w * h / 4];
    halve_part(from, &mut out, w, [0, 0, w, h]);
    out
}

/// Averages the part `[x0, y0, x1, y1]` of a `w` wide picture into `to`.
fn halve_part(from: &[u32], to: &mut [u32], w: usize, [x0, y0, x1, y1]: [usize; 4]) {
    for y in (y0..y1).step_by(2) {
        for x in (x0..x1).step_by(2) {
            let i = y * w + x;
            let four = [from[i], from[i + 1], from[i + w], from[i + w + 1]];
            let part = |s: u32| (four.iter().map(|p| p >> s & 0xFF).sum::<u32>() + 2) / 4 << s;
            to[y / 2 * (w / 2) + x / 2] = part(24) | part(16) | part(8) | part(0);
        }
    }
}

fn channels(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| (c >> s & 0xFF) as f32)
}

fn packed(c: [f32; 3]) -> u32 {
    let part = |v: f32| v.clamp(0.0, 255.0) as u32;
    part(c[0]) << 16 | part(c[1]) << 8 | part(c[2])
}

/// The detailed dirt, kept in step with a `Heightfield`.
pub struct Detail {
    /// Tells one from another that took its place.
    pub id: u64,
    /// Height of every small cube's top.
    pub height: Vec<f32>,
    /// Colour of every top, soft shade included, at `LEVELS` sizes.
    pub ground: [Vec<u32>; LEVELS],
    /// Undug dirt all over, for the earth beyond the field.
    pub plain: [Vec<u32>; LEVELS],
    /// The dirt's colour at each cell without its specks, for walls.
    pub layer: Vec<u32>,
    /// Goes up whenever anything changes, and when the earth itself does.
    pub version: u64,
    pub earth_version: u64,
    /// The version each chunk's shape last changed in.
    pub chunks: Vec<u64>,
    /// The version each block row (`SIDE` small cubes) last changed colour in.
    pub rows: Vec<u64>,
    /// Roots sticking out of tunnel walls.
    pub roots: Arc<Model>,
    /// The cells this was made from.
    from: (Vec<f32>, Vec<u32>, Vec<Surface>),
    /// The earth beyond, the pack picture and the dirt's height it was made
    /// from. Keeping the picture keeps another from getting its address.
    earth: (Vec<u32>, Option<Arc<Vec<u32>>>, f32),
    /// How closed in each cell is, and how much its light is blocked.
    closed: Vec<f32>,
    blocked: Vec<f32>,
}

impl Default for Detail {
    fn default() -> Self {
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let levels = || std::array::from_fn(|l| vec![0; (FINE_W >> l) * (FINE_ROWS >> l)]);
        Self {
            id: COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            height: vec![0.0; FINE_W * FINE_ROWS],
            ground: levels(),
            plain: levels(),
            layer: vec![0; W * FIELD_ROWS],
            version: 0,
            earth_version: 0,
            chunks: vec![0; CHUNKS_X * CHUNKS_Y],
            rows: vec![0; BLOCKS_Y],
            roots: Arc::new(Model { faces: Vec::new() }),
            from: Default::default(),
            earth: Default::default(),
            closed: vec![0.0; W * FIELD_ROWS],
            blocked: vec![0.0; W * FIELD_ROWS],
        }
    }
}

/// One block's results: heights and colours of its small cubes.
struct Baked {
    height: [f32; SIDE * SIDE],
    colour: [u32; SIDE * SIDE],
}

impl Detail {
    /// Brings the detail up to date with the terrain.
    pub fn update(&mut self, hf: &Heightfield) {
        let pack = hf.hd_bg.as_ref().map(|(bg, _)| bg.clone());
        let same_pack = match (&self.earth.1, &pack) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        let new_earth = self.earth.0 != hf.outside || !same_pack || self.earth.2 != hf.dirt;
        let mut stale = vec![new_earth; BLOCKS_X * BLOCKS_Y];
        if new_earth {
            self.earth = (hf.outside.clone(), pack, hf.dirt);
            self.find_layers(hf);
        } else {
            let mut any = false;
            for i in 0..W * FIELD_ROWS {
                if self.from.0[i] != hf.height[i] || self.from.1[i] != hf.color[i] || self.from.2[i] != hf.kind[i] {
                    any = true;
                    let (bx, by) = (i % W / BLOCK, i / W / BLOCK);
                    for y in by.saturating_sub(1)..(by + 2).min(BLOCKS_Y) {
                        for x in bx.saturating_sub(1)..(bx + 2).min(BLOCKS_X) {
                            stale[y * BLOCKS_X + x] = true;
                        }
                    }
                }
            }
            if !any {
                return;
            }
        }
        self.from.0.clone_from(&hf.height);
        self.from.1.clone_from(&hf.color);
        self.from.2.clone_from(&hf.kind);
        self.version += 1;
        let blocks: Vec<usize> = (0..stale.len()).filter(|b| stale[*b]).collect();
        for &b in &blocks {
            self.find_light(hf, b % BLOCKS_X, b / BLOCKS_X);
        }
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
        let share = if blocks.len() < 64 { blocks.len() } else { blocks.len().div_ceil(threads) };
        let this = &*self;
        let bake = |part: &[usize]| -> Vec<(usize, Box<Baked>, Option<Box<Baked>>)> {
            let one = |b: usize, earth| this.bake(hf, b % BLOCKS_X, b / BLOCKS_X, earth);
            part.iter().map(|&b| (b, one(b, false), new_earth.then(|| one(b, true)))).collect()
        };
        let done: Vec<_> = if share == blocks.len() {
            vec![bake(&blocks)]
        } else {
            let bake = &bake;
            std::thread::scope(|scope| {
                let jobs: Vec<_> = blocks.chunks(share).map(|part| scope.spawn(move || bake(part))).collect();
                jobs.into_iter().map(|j| j.join().expect("baking dirt")).collect()
            })
        };
        for (b, baked, earth) in done.into_iter().flatten() {
            let (bx, by) = (b % BLOCKS_X, b / BLOCKS_X);
            if let Some(earth) = earth {
                store(&mut self.plain, None, bx, by, &earth);
            }
            if store(&mut self.ground, Some(&mut self.height), bx, by, &baked) {
                // Walls belong to the chunk to their right or below.
                let (cx, cy) = (bx * BLOCK / CHUNK, by * BLOCK / CHUNK);
                let (nx, ny) = (((bx + 1) * BLOCK / CHUNK).min(CHUNKS_X - 1), ((by + 1) * BLOCK / CHUNK).min(CHUNKS_Y - 1));
                for (x, y) in [(cx, cy), (nx, cy), (cx, ny)] {
                    self.chunks[y * CHUNKS_X + x] = self.version;
                }
            }
        }
for b in &blocks {
            self.rows[b / BLOCKS_X] = self.version;
        }
        if new_earth {
            self.earth_version = self.version;
        }
        self.roots = Arc::new(Model { faces: roots(hf) });
    }

    /// The commonest colour around each cell is the dirt's; others are specks.
    fn find_layers(&mut self, hf: &Heightfield) {
        for y in 0..FIELD_ROWS as i32 {
            for x in 0..W as i32 {
                let mut counts: Vec<(u32, u32)> = Vec::with_capacity(4);
                for sy in (y - 2).max(0)..(y + 3).min(FIELD_ROWS as i32) {
                    for sx in (x - 4).max(0)..(x + 5).min(W as i32) {
                        let c = hf.outside[sy as usize * W + sx as usize];
                        match counts.iter_mut().find(|k| k.0 == c) {
                            Some(k) => k.1 += 1,
                            None => counts.push((c, 1)),
                        }
                    }
                }
                self.layer[y as usize * W + x as usize] = counts.iter().max_by_key(|k| k.1).map_or(0, |k| k.0);
            }
        }
    }

    /// Works out the soft shade over one block's cells.
    fn find_light(&mut self, hf: &Heightfield, bx: usize, by: usize) {
        let tall = |x: i32, y: i32| {
            if y < 0 || x < 0 || x >= W as i32 {
                return if y < 0 { 0.0 } else { 1.0 };
            }
            let y = (y as usize).min(FIELD_ROWS - 1);
            (hf.height[y * W + x as usize] / hf.dirt).min(1.0)
        };
        for y in (by * BLOCK) as i32..((by + 1) * BLOCK) as i32 {
            for x in (bx * BLOCK) as i32..((bx + 1) * BLOCK) as i32 {
                let mut around = 0.0;
                for dy in -3..=3 {
                    for dx in -3..=3 {
                        around += tall(x + dx, y + dy);
                    }
                }
                // Light comes from the upper left of the arcade screen.
                let mut blocked = 0.0f32;
                for step in 1..=5 {
                    let (dx, dy) = (step as f32 * 0.86, step as f32 * 0.5);
                    let (sx, sy) = (x - dx.round() as i32, y - dy.round() as i32);
                    blocked = blocked.max(tall(sx, sy) * (1.0 - (step - 1) as f32 / 5.5));
                }
                let i = y as usize * W + x as usize;
                (self.closed[i], self.blocked[i]) = (around / 49.0, blocked);
            }
        }
    }

    /// A smooth value between cells, at small cube (x, y).
    fn between(map: &[f32], x: i32, y: i32) -> f32 {
        let at = |v: i32, len: usize| {
            let v = (v as f32 + 0.5) * CUBE - 0.5;
            let low = v.floor();
            ((low as i32).clamp(0, len as i32 - 1) as usize, (low as i32 + 1).clamp(0, len as i32 - 1) as usize, v - low)
        };
        let ((x0, x1, tx), (y0, y1, ty)) = (at(x, W), at(y, FIELD_ROWS));
        let top = map[y0 * W + x0] * (1.0 - tx) + map[y0 * W + x1] * tx;
        let bottom = map[y1 * W + x0] * (1.0 - tx) + map[y1 * W + x1] * tx;
        top * (1.0 - ty) + bottom * ty
    }

    /// Height and colour of one small cube before light. `earth` leaves the
    /// tunnels out.
    fn cube(&self, hf: &Heightfield, x: i32, y: i32, earth: bool) -> (f32, [f32; 3]) {
        let (h, colour) = self.cube_inside(hf, x, y, earth);
        // Chunks meet without bumps, so near and far ones fit together.
        let last = (CHUNK * D) as i32 - 1;
        let border = [x, y].iter().any(|v| matches!(v.rem_euclid(last + 1), r if r == 0 || r == last));
        (if border { smoothed(h, hf.dirt) } else { h }, colour)
    }

    fn cube_inside(&self, hf: &Heightfield, x: i32, y: i32, earth: bool) -> (f32, [f32; 3]) {
        let p = patterns();
        let x = x.clamp(0, FINE_W as i32 - 1);
        let y = y.clamp(0, FINE_ROWS as i32 - 1);
        let (cx, cy) = (x / D as i32, y / D as i32);
        let cell = cy as usize * W + cx as usize;
        let i = y as usize * FINE_W + x as usize;
        let high = if earth { hf.outside_height[cell] } else { hf.height[cell] };
        let kind = match hf.kind[cell] {
            _ if earth && high > 0.0 => Surface::Dirt,
            _ if earth => Surface::Sky,
            k => k,
        };
        let own = if earth { hf.outside[cell] } else { hf.color[cell] };
        let colour = channels(match &hf.hd_bg {
            Some((bg, k)) if kind != Surface::Other => {
                let at = |v: i32| ((v as f32 + 0.5) * CUBE * *k as f32) as usize;
                let c = bg.get((at(y) + crate::scene::FIELD_TOP * k) * W * k + at(x)).copied().unwrap_or(own);
                if kind == Surface::Tunnel { crate::modes::tunnel_floor(c) } else { c }
            }
            _ => own,
        });
        let times = |c: [f32; 3], f: f32| c.map(|v| v * f);
        // Where within its cell the cube is, and how far from a cell beside it.
        let (ix, iy) = (x - cx * D as i32, y - cy * D as i32);
        let near_edge = |other: &dyn Fn(f32) -> bool| -> f32 {
            let mut near = 9.0f32;
            if earth {
                return near;
            }
            for dy in -1..=1i32 {
                for dx in -1..=1i32 {
                    let (nx, ny) = (cx + dx, cy + dy);
                    if (dx, dy) == (0, 0) || nx < 0 || ny < 0 || nx >= W as i32 || ny >= FIELD_ROWS as i32 {
                        continue;
                    }
                    if other(hf.height[ny as usize * W + nx as usize]) {
                        let gap = |d: i32, v: i32| match d {
                            -1 => v as f32,
                            1 => (D as i32 - 1 - v) as f32,
                            _ => 0.0,
                        };
                        near = near.min(gap(dx, ix).hypot(gap(dy, iy)));
                    }
                }
            }
            near
        };
        let rough = f32::from(p.rough[i]) / 255.0;
        let snapped = |h: f32| (h * D as f32).round() * CUBE;
        match kind {
            Surface::Dirt => {
                let edge = near_edge(&|h| h < high - 1.0);
                // Bite pieces out of the edge, leaving broken ledges.
                if edge < 5.4 * rough - 1.5 {
                    // Ledges a few cubes wide, higher further in.
                    let left = 0.18 + 0.62 * noise(x as f32, y as f32, 5.0, 21) + 0.13 * edge;
                    let step = if high > 10.0 { 1.0 } else { 0.75 };
                    let h = snapped((high * left.min(0.95) / step).round() * step).min(high - CUBE);
                    let soil = channels(self.layer[cell]);
                    return (h, times(soil, (0.66 + 0.30 * h / high) * f32::from(p.shade[i]) / 128.0));
                }
                let grain = f32::from(p.shade[i]) / 128.0;
                // The arcade's specks become small set-in stones.
                if self.speck(cx, cy, hf) {
                    let (l, r) = (self.speck(cx - 1, cy, hf), self.speck(cx + 1, cy, hf));
                    let (u, d) = (self.speck(cx, cy - 1, hf), self.speck(cx, cy + 1, hf));
                    let last = D as i32 - 1;
                    let (at_l, at_r, at_u, at_d) = (ix == 0 && !l, ix == last && !r, iy == 0 && !u, iy == last && !d);
                    if (at_l || at_r) && (at_u || at_d) {
                        return (high, times(channels(self.layer[cell]), grain * if at_d { 0.72 } else { 0.95 }));
                    }
                    let light = if at_u || at_l { 1.10 } else if at_d || at_r { 0.80 } else { 0.97 };
                    let steady = 1.0 + 0.4 * (grain - 1.0);
                    return (high + CUBE, times(colour, light * steady));
                }
                let lift = if edge < 2.5 { 0 } else { p.lift[i] };
                (high + f32::from(lift.min(2)) * CUBE, times(colour, grain))
            }
            Surface::Tunnel => {
                let edge = near_edge(&|h| h > high + 1.0);
                // Crumbs of the wall's own dirt lie at its foot.
                if edge < 3.4 * rough {
                    let h = snapped((0.3 + 1.5 * chance(x / 2, y / 2, 22)) * (1.0 - edge / 5.0));
                    let soil = channels(self.layer[cell]);
                    return (high + h.max(CUBE), times(soil, 0.50 + 0.18 * chance(x, y, 23)));
                }
                (high + f32::from(p.floor_lift[i]) * CUBE, times(colour, 1.12 * f32::from(p.floor_shade[i]) / 128.0))
            }
            _ => (high, colour),
        }
    }

    fn speck(&self, x: i32, y: i32, hf: &Heightfield) -> bool {
        if x < 0 || y < 0 || x >= W as i32 || y >= FIELD_ROWS as i32 {
            return false;
        }
        let i = y as usize * W + x as usize;
        hf.outside[i] != self.layer[i] && hf.outside_height[i] > 0.0
    }

    fn bake(&self, hf: &Heightfield, bx: usize, by: usize, earth: bool) -> Box<Baked> {
        // One cube more on every side, to light edges by their neighbours.
        const AROUND: usize = SIDE + 2;
        let mut near = vec![(0.0f32, [0.0f32; 3]); AROUND * AROUND];
        let (x0, y0) = ((bx * SIDE) as i32, (by * SIDE) as i32);
        for y in 0..AROUND {
            for x in 0..AROUND {
                near[y * AROUND + x] = self.cube(hf, x0 + x as i32 - 1, y0 + y as i32 - 1, earth);
            }
        }
        let mut out = Box::new(Baked { height: [0.0; SIDE * SIDE], colour: [0; SIDE * SIDE] });
        for y in 0..SIDE {
            for x in 0..SIDE {
                let at = |dx: i32, dy: i32| near[((y as i32 + 1 + dy) * AROUND as i32 + x as i32 + 1 + dx) as usize];
                let (h, colour) = at(0, 0);
                let toward = at(-1, 0).0.max(at(0, -1).0);
                let mut light = 1.0;
                if toward > h {
                    // In the shade of the cube next to it.
                    light *= 1.0 - 0.30 * (toward - h).min(1.0);
                } else if at(-1, 0).0.min(at(0, -1).0) < h {
                    light *= 1.09;
                }
                if !earth && h < hf.dirt {
                    let depth = 1.0 - h / hf.dirt;
                    let (fx, fy) = (x0 + x as i32, y0 + y as i32);
                    let closed = smooth(Self::between(&self.closed, fx, fy) / 0.62);
                    let blocked = Self::between(&self.blocked, fx, fy);
                    light *= 1.0 - depth * (0.34 * closed + 0.36 * blocked);
                }
                out.height[y * SIDE + x] = h;
                out.colour[y * SIDE + x] = packed(colour.map(|v| v * light));
            }
        }
        out
    }

    /// Height and colour of the top at a point, taking the colour from the
    /// given size. Beyond the field the earth carries on, mirrored.
    #[inline]
    pub fn sample(&self, hf: &Heightfield, x: i32, y: i32, level: usize) -> (f32, u32) {
        if x >= 0 && y >= 0 && x < FINE_W as i32 && y < FINE_ROWS as i32 {
            let (x, y) = (x as usize, y as usize);
            return (self.height[y * FINE_W + x], self.ground[level][(y >> level) * (FINE_W >> level) + (x >> level)]);
        }
        let m = x.rem_euclid(2 * FINE_W as i32) as usize;
        let mx = if m < FINE_W { m } else { 2 * FINE_W - 1 - m };
        let my = mirrored_row(y) as usize;
        let c = self.plain[level][(my >> level) * (FINE_W >> level) + (mx >> level)];
        let h = if y < 0 { 0.0 } else { hf.outside_height[(y as usize / D).min(FIELD_ROWS - 1) * W + mx / D] };
        (h, scale_rgb(c, 0.6))
    }

    /// Colour of a tall wall that belongs to cell (`cx`, `cy`), at small cube
    /// `along` it and height `z`.
    #[inline]
    pub fn wall(&self, dirt: f32, (cx, cy): (i32, i32), along: i32, z: f32, side: usize, level: usize) -> u32 {
        let m = cx.rem_euclid(2 * W as i32) as usize;
        let mx = if m < W { m } else { 2 * W - 1 - m };
        let soil = channels(self.layer[cy.clamp(0, FIELD_ROWS as i32 - 1) as usize * W + mx]);
        let level = level.min(2);
        let u = (along + side as i32 * 61).rem_euclid(WALL_W as i32) as usize >> level;
        let v = ((((dirt - z) * D as f32).max(0.0)) as usize).min(WALL_H - 1) >> level;
        let t = patterns().wall[level][v * (WALL_W >> level) + u];
        let (keep, add) = ((t >> 24) as f32 / 128.0, channels(t));
        let light = SIDES[side] * wall_light(z, dirt);
        packed([0, 1, 2].map(|k| (soil[k] * keep + add[k]) * light))
    }
}

/// The row of the plain earth to show at row `y`: below the field the lowest
/// layer goes on, back and forth.
fn mirrored_row(y: i32) -> i32 {
    let last = FINE_ROWS as i32 - 1;
    if y <= last {
        return y.max(0);
    }
    let deep = (y - last - 1).rem_euclid(2 * DEEP);
    last - if deep < DEEP { deep } else { 2 * DEEP - 1 - deep }
}

/// How many rows of the lowest layer repeat below the field.
pub const DEEP: i32 = 24 * D as i32;

/// A height without small bumps, for dirt far away.
pub fn smoothed(h: f32, dirt: f32) -> f32 {
    if h <= 0.5 {
        0.0
    } else if (h - dirt).abs() <= 0.5 {
        dirt
    } else {
        h
    }
}

/// Walls get darker toward their foot.
pub fn wall_light(z: f32, dirt: f32) -> f32 {
    0.56 + 0.44 * smooth(z / (0.8 * dirt))
}

/// Puts a block into place, smaller sizes too. True if its shape changed.
fn store(colours: &mut [Vec<u32>; LEVELS], height: Option<&mut Vec<f32>>, bx: usize, by: usize, baked: &Baked) -> bool {
    let (x0, y0) = (bx * SIDE, by * SIDE);
    let mut changed = false;
    if let Some(height) = height {
        for (y, row) in baked.height.chunks_exact(SIDE).enumerate() {
            let at = (y0 + y) * FINE_W + x0;
            if height[at..at + SIDE] != *row {
                changed = true;
                height[at..at + SIDE].copy_from_slice(row);
            }
        }
    }
    for (y, row) in baked.colour.chunks_exact(SIDE).enumerate() {
        let at = (y0 + y) * FINE_W + x0;
        colours[0][at..at + SIDE].copy_from_slice(row);
    }
    for level in 1..LEVELS {
        let (from, to) = colours.split_at_mut(level);
        let s = level - 1;
        let part = [x0 >> s, y0 >> s, (x0 + SIDE) >> s, (y0 + SIDE) >> s];
        halve_part(&from[level - 1], &mut to[0], FINE_W >> s, part);
    }
    changed
}

/// Draws one column of the picture from near to far, cube by cube.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_column(
    detail: &Detail, hf: &Heightfield, cam: &Camera, out: &mut [u32], depth: &mut [f32], w: usize, h: usize, fog: u32, col: usize,
) {
    let (f, r) = cam.basis();
    let focal = cam.focal(w);
    let u = (2.0 * (col as f32 + 0.5) / w as f32 - 1.0) * (cam.fov / 2.0).tan();
    // Steps are in small cubes from here on.
    let (dx, dy) = ((f.0 + r.0 * u) * D as f32, (f.1 + r.1 * u) * D as f32);
    let (ox, oy) = (cam.x * D as f32, cam.y * D as f32);
    let mut ybuf = h as i32;
    let below_bottom = h as f32 - cam.horizon;
    let tallest = hf.dirt + 1.0;
    let mut z = if below_bottom > 0.0 && cam.z > tallest {
        ((cam.z - tallest) * focal / below_bottom).max(0.3) * 0.98
    } else {
        0.3
    };
    // Far away, where cubes are smaller than a pixel, whole pixels at a time.
    let far_step = 0.9 / focal;
    let mut last: Option<(f32, i32)> = None;
    while z < cam.far && ybuf > 0 {
        let (px, py) = (ox + dx * z, oy + dy * z);
        // Rounds down; `floor` itself is slow on older processors.
        let (cx, cy) = ((px + 16384.0) as i32 - 16384, (py + 16384.0) as i32 - 16384);
        let out_at = |p: f32, c: i32, d: f32| {
            if d > 0.0 { ((c + 1) as f32 - p) / d } else if d < 0.0 { (c as f32 - p) / d } else { f32::INFINITY }
        };
        let next = z + (out_at(px, cx, dx).min(out_at(py, cy, dy)) + 1e-4 * z.max(1.0)).max(z * far_step);
        let per_pixel = z / focal * D as f32;
        let level = if per_pixel < 1.0 { 0 } else if per_pixel < 2.0 { 1 } else if per_pixel < 4.0 { 2 } else { 3 };
        let (high, colour) = detail.sample(hf, cx, cy, level);
        let row = |height: f32, z: f32| cam.horizon + (cam.above(z) - height) * focal / z;
        if let Some((_, lx)) = last.filter(|l| high > l.0 + 0.01) {
            let top = (row(high, z) as i32).max(0);
            if top < ybuf {
                let across = lx != cx;
                let side = match (across, dx > 0.0, dy > 0.0) {
                    (true, right, _) => usize::from(!right),
                    (false, _, down) => 2 + usize::from(!down),
                };
                let tall = high - last.map_or(0.0, |l| l.0) > TALL;
                let cell = (cx.div_euclid(D as i32), cy.div_euclid(D as i32));
                let along = if across { cy } else { cx };
                let haze = fog_amount(cam, z).min(1.0);
                for y in top..ybuf {
                    let at = (cam.above(z) - (y as f32 + 0.5 - cam.horizon) * z / focal).min(high);
                    let c = if tall {
                        detail.wall(hf.dirt, cell, along, at, side, level)
                    } else {
                        scale_rgb(colour, SIDES[side])
                    };
                    out[y as usize] = mix_rgb(c, fog, haze);
                    depth[y as usize] = z;
                }
                ybuf = top;
            }
        }
        if cam.above(next) > high {
            let top = (row(high, next) as i32).max(0);
            if top < ybuf {
                let c = mix_rgb(colour, fog, fog_amount(cam, z).min(1.0));
                out[top as usize..ybuf as usize].fill(c);
                depth[top as usize..ybuf as usize].fill(z);
                ybuf = top;
            }
        }
        last = Some((high, cx));
        z = next;
    }
}

/// The six faces of a cube of any size, as `figures` draws them.
pub(crate) fn cube_faces(out: &mut Vec<Face>, at: [f32; 3], size: f32, rgb: u32) {
    for dir in 0..6u8 {
        let axis = usize::from(dir / 2);
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let corner = |da: f32, db: f32| {
            let mut c = at;
            c[axis] += if dir % 2 == 0 { size } else { 0.0 };
            c[a] += da * size;
            c[b] += db * size;
            c
        };
        out.push(Face { corners: [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)], dir, rgb });
    }
}

/// Thin roots hanging out of tunnel walls in the upper half of the field,
/// always at the same places.
fn roots(hf: &Heightfield) -> Vec<Face> {
    let mut out = Vec::new();
    for y in 1..FIELD_ROWS as i32 / 2 {
        for x in 1..W as i32 - 1 {
            let i = y as usize * W + x as usize;
            if hf.kind[i] != Surface::Dirt || chance(x, y, 60) > 0.05 {
                continue;
            }
            let open = |dx: i32, dy: i32| hf.kind[((y + dy) * W as i32 + x + dx) as usize] == Surface::Tunnel;
            let Some(&(ox, oy)) = [(0, 1), (1, 0), (-1, 0), (0, -1)].iter().find(|d| open(d.0, d.1)) else { continue };
            let c = |k| chance(x * 7 + k, y, 61);
            let mut at = [
                x as f32 + 0.5 + ox as f32 * 0.3 + (c(0) - 0.5) * 0.6 * oy.abs() as f32,
                y as f32 + 0.5 + oy as f32 * 0.3 + (c(1) - 0.5) * 0.6 * ox.abs() as f32,
                hf.dirt * (0.62 + 0.3 * c(2)),
            ];
            let mut way = [ox as f32, oy as f32, 0.2];
            let steps = 10 + (c(3) * 12.0) as i32;
            for s in 0..steps {
                let t = s as f32 / steps as f32;
                way[2] -= 0.11 + 0.08 * t;
                way[0] += (chance(x + s, y, 62) - 0.5) * 0.6 - 0.08 * way[0];
                way[1] += (chance(x, y + s, 63) - 0.5) * 0.6 - 0.08 * way[1];
                let long = way.iter().map(|v| v * v).sum::<f32>().sqrt().max(0.1);
                for (a, w) in at.iter_mut().zip(way) {
                    *a += w / long * CUBE;
                }
                if at[2] < 0.3 {
                    break;
                }
                let snap = at.map(|v| (v * D as f32).floor() * CUBE);
                let size = if s < 3 && c(4) < 0.5 { 2.0 * CUBE } else { CUBE };
                let colour = [84.0 + 86.0 * t, 46.0 + 66.0 * t, 14.0 + 40.0 * t];
                cube_faces(&mut out, snap, size, packed(colour));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{synthetic_scene, Cell, Scene, FIELD_TOP};

    fn detailed(scene: &Scene) -> Heightfield {
        let mut hf = Heightfield { detail: Some(Box::default()), ..Heightfield::new() };
        hf.build(scene, false, 6.0);
        hf.refine();
        hf
    }

    #[test]
    fn dirt_dug_bit_by_bit_looks_the_same_as_all_at_once() {
        let mut scene = synthetic_scene();
        let mut hf = detailed(&scene);
        for step in 0..12 {
            for y in 100..114 {
                // Across the edge between two chunks.
                scene.cells[y * W + 118 + step] = Cell::Tunnel;
            }
            hf.build(&scene, false, 6.0);
            hf.refine();
        }
        let (bit, all) = (hf.detail.unwrap(), detailed(&scene).detail.unwrap());
        assert!(bit.height == all.height);
        assert!(bit.ground == all.ground && bit.plain == all.plain);
        // Only some chunks had to change.
        assert!(bit.chunks.iter().filter(|v| **v > 1).count() <= 4);
        assert_eq!(bit.version, 13);
    }

    #[test]
    fn tunnels_stay_open_and_dirt_stays_solid() {
        let hf = detailed(&synthetic_scene());
        let detail = hf.detail.as_ref().unwrap();
        for y in 2..FIELD_ROWS - 2 {
            for x in 2..W - 2 {
                let kind = hf.kind[y * W + x];
                let same = |r: i32| {
                    (-r..=r).all(|dy| (-r..=r).all(|dx| hf.kind[((y as i32 + dy) * W as i32 + x as i32 + dx) as usize] == kind))
                };
                let cubes = (0..D * D).map(|i| detail.height[(y * D + i / D) * FINE_W + x * D + i % D]);
                match kind {
                    Surface::Dirt if same(1) => assert!(cubes.clone().all(|h| (h - 6.0).abs() < 0.6), "{x} {y}"),
                    Surface::Tunnel => assert!(cubes.clone().all(|h| h < 2.5), "{x} {y}"),
                    _ => {}
                }
            }
        }
        assert_eq!(hf.kind[(100 - FIELD_TOP) * W + 104], Surface::Tunnel);
    }

    #[test]
    fn layers_keep_their_arcade_colours() {
        let hf = detailed(&synthetic_scene());
        let detail = hf.detail.as_ref().unwrap();
        for (row, colour) in [(40usize, 0xE8B040u32), (90, 0xD07818), (150, 0xB04810), (210, 0x882808)] {
            assert_eq!(detail.layer[row * W + 20], colour);
            // Averaged over a patch without tunnels, within a tenth of it.
            let mut sum = [0.0f32; 3];
            for y in row * D..row * D + 32 {
                for x in 600..664 {
                    let c = channels(detail.plain[0][y * FINE_W + x]);
                    sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]];
                }
            }
            for (got, want) in sum.map(|v| v / 2048.0).iter().zip(channels(colour)) {
                assert!((got - want).abs() < 26.0, "{row}: {got} for {want}");
            }
        }
    }
}
