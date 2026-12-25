//! New ways to view the game: widescreen 2D, a voxel 3D diorama and a
//! first-person view from inside the tunnels. All of them draw from a
//! [`Scene`], so gameplay is still the original translated game logic.
//!
//! The 3D views use a CPU "voxel space" height-field renderer: every arcade
//! pixel of the playfield becomes one column whose height says whether it is
//! dirt, tunnel floor, sky band or a sprite. It needs no GPU libraries.

use crate::hardware::{INPUT_DOWN, INPUT_LEFT, INPUT_RIGHT, INPUT_UP};
use crate::scene::{
    Cell, Scene, SpriteImage, ENEMY_SLOTS, FIELD_ROWS, FIELD_TOP, H, PLAYER_SPRITE, ROCK_SLOTS,
    SKY_BOTTOM, W,
};

pub const WIDE_W: usize = 512;
pub const WIDE_H: usize = 288;
pub const VIEW3D_W: usize = 960;
pub const VIEW3D_H: usize = 540;

/// Dirt wall height in first-person (taller than Dig Dug's eye).
pub const DIRT_HEIGHT: f32 = 14.0;
/// Dirt height in the voxel view: lower, so characters standing in a
/// tunnel aren't hidden behind its near wall when seen from above.
pub const VOXEL_DIRT_HEIGHT: f32 = 6.0;
pub const SPRITE_HEIGHT: f32 = 9.0;
pub const EYE_HEIGHT: f32 = 7.0;
/// Height of the dirt you are about to dig, in first-person.
pub const DIG_AHEAD_HEIGHT: f32 = 2.5;
/// World units per sprite pixel for first-person billboards.
pub const BILLBOARD_SCALE: f32 = 0.75;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Classic,
    Widescreen,
    Voxel,
    FirstPerson,
}

impl ViewMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "classic" | "arcade" => Some(Self::Classic),
            "wide" | "widescreen" => Some(Self::Widescreen),
            "voxel" | "3d" => Some(Self::Voxel),
            "fp" | "first-person" | "firstperson" => Some(Self::FirstPerson),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Widescreen => "Widescreen",
            Self::Voxel => "Voxel 3D",
            Self::FirstPerson => "First-person",
        }
    }

    pub fn frame_size(self) -> (usize, usize) {
        match self {
            Self::Classic => (W, H),
            Self::Widescreen => (WIDE_W, WIDE_H),
            Self::Voxel | Self::FirstPerson => (VIEW3D_W, VIEW3D_H),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoxelCamera {
    /// The whole field, tilted back like a tabletop diorama.
    Overview,
    /// Closer, tracking Dig Dug.
    Follow,
}

// ---------------------------------------------------------------- colours

fn scale_rgb(c: u32, f: f32) -> u32 {
    let f = f.max(0.0);
    let r = (((c >> 16) & 0xFF) as f32 * f).min(255.0) as u32;
    let g = (((c >> 8) & 0xFF) as f32 * f).min(255.0) as u32;
    let b = ((c & 0xFF) as f32 * f).min(255.0) as u32;
    (r << 16) | (g << 8) | b
}

fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |s: u32| -> u32 {
        let x = ((a >> s) & 0xFF) as f32;
        let y = ((b >> s) & 0xFF) as f32;
        ((x + (y - x) * t) as u32).min(255)
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

// ------------------------------------------------------------ widescreen 2D

/// Draws the untouched 224x288 arcade frame in the middle of a 16:9 frame and
/// continues the dirt layers out to both edges.
pub fn render_widescreen(scene: &Scene, arcade: &[u32], out: &mut [u32]) {
    let x0 = ((WIDE_W - W) / 2) as i32;
    for y in 0..WIDE_H {
        let in_field = (FIELD_TOP..FIELD_TOP + FIELD_ROWS).contains(&y);
        for x in 0..WIDE_W {
            let lx = x as i32 - x0;
            let o = y * WIDE_W + x;
            if (0..W as i32).contains(&lx) {
                out[o] = arcade[y * W + lx as usize] & 0xFFFFFF;
                continue;
            }
            if !in_field || !scene.bg_enabled {
                out[o] = 0;
                continue;
            }
            // Mirror the background so strata and specks line up at the seam.
            let m = lx.rem_euclid(2 * W as i32);
            let src = if m < W as i32 {
                m
            } else {
                2 * W as i32 - 1 - m
            } as usize;
            let edge_dist = if lx < 0 { -lx } else { lx - W as i32 + 1 } as f32;
            let fade = 1.0 - (edge_dist / x0 as f32) * 0.45;
            let base = if y < SKY_BOTTOM { 0.95 } else { 0.72 };
            let seam_shadow = if edge_dist <= 4.0 {
                0.55 + edge_dist * 0.04
            } else {
                1.0
            };
            out[o] = scale_rgb(scene.bg[y * W + src], base * fade * seam_shadow);
        }
    }
}

// ------------------------------------------------------------- height field

/// One column per playfield pixel: rows `FIELD_TOP..FIELD_BOTTOM`, 224 wide.
pub struct Heightfield {
    pub height: Vec<f32>,
    pub color: Vec<u32>,
    /// Background colour without tunnels or sprites, for the world outside the field.
    pub outside: Vec<u32>,
    pub outside_height: Vec<f32>,
    /// Height of undug dirt for this view.
    pub dirt: f32,
}

impl Default for Heightfield {
    fn default() -> Self {
        Self::new()
    }
}

impl Heightfield {
    pub fn new() -> Self {
        Self {
            height: vec![0.0; W * FIELD_ROWS],
            color: vec![0; W * FIELD_ROWS],
            outside: vec![0; W * FIELD_ROWS],
            outside_height: vec![0.0; W * FIELD_ROWS],
            dirt: DIRT_HEIGHT,
        }
    }

    /// `extrude_rocks` raises rock sprites as blocks (voxel view); other
    /// sprites are drawn separately as upright cut-outs.
    pub fn build(&mut self, scene: &Scene, extrude_rocks: bool, dirt: f32) {
        self.dirt = dirt;
        let dirt_height = dirt;
        for fy in 0..FIELD_ROWS {
            let sy = fy + FIELD_TOP;
            for x in 0..W {
                let si = sy * W + x;
                let i = fy * W + x;
                let bg = scene.bg[si];
                let (mut h, mut c) = match scene.cells[si] {
                    Cell::Dirt => (dirt_height, bg),
                    Cell::Tunnel => (0.0, scale_rgb(mix_rgb(bg, 0x201810, 0.5), 0.45)),
                    Cell::Sky => (0.0, bg),
                    // Message letters lie flat on the remembered ground.
                    Cell::Text if scene.bg_enabled => {
                        let under = if scene.ground[si] == Cell::Dirt {
                            dirt_height
                        } else {
                            0.0
                        };
                        (under, scene.fg[si] & 0xFFFFFF)
                    }
                    Cell::Text => (3.0, scene.fg[si] & 0xFFFFFF),
                    Cell::Blank => (0.0, 0x101014),
                };
                let owner = scene.sprite_owner[si] as usize;
                if extrude_rocks && scene.sprite_layer[si] != 0 && ROCK_SLOTS.contains(&owner) {
                    h = if h >= dirt_height * 0.5 {
                        dirt_height + 2.0
                    } else {
                        SPRITE_HEIGHT
                    };
                    c = scene.sprite_layer[si] & 0xFFFFFF;
                }
                self.height[i] = h;
                self.color[i] = c;
                let dirt_row = sy >= SKY_BOTTOM;
                self.outside[i] = if scene.bg_enabled { bg } else { 0x101014 };
                self.outside_height[i] = if scene.bg_enabled && dirt_row {
                    dirt_height
                } else {
                    0.0
                };
            }
        }
    }

    /// Flattens the square Dig Dug stands in. He always stands in dug
    /// space, but his body hides the tunnel tiles under him, so the
    /// first-person eye must never end up inside a wall.
    pub fn clear_around(&mut self, cx: f32, cy: f32, half: f32) {
        let x0 = (cx - half).floor().max(0.0) as usize;
        let x1 = ((cx + half).ceil() as usize).min(W);
        let y0 = (cy - half).floor().max(0.0) as usize;
        let y1 = ((cy + half).ceil() as usize).min(FIELD_ROWS);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y * W + x;
                if self.height[i] > 0.0 {
                    self.height[i] = 0.0;
                    self.color[i] = scale_rgb(self.outside[i], 0.3);
                }
            }
        }
    }

    /// Terrain height under a world point (no sprites).
    pub fn terrain_height(&self, x: f32, y: f32) -> f32 {
        self.sample(x, y).0
    }

    /// While digging, the dirt straight ahead fills the view. This lowers
    /// the strip Dig Dug is about to dig (his own width, a few tiles long)
    /// to knee height and lightens it, so you can see what lies beyond.
    pub fn cut_ahead(&mut self, cx: f32, cy: f32, yaw: f32) {
        const REACH: i32 = 44;
        const HALF_WIDTH: i32 = 7;
        let (s, c) = yaw.sin_cos();
        let (fx, fy) = (s.round() as i32, (-c).round() as i32);
        let (rx, ry) = (-fy, fx);
        let (ox, oy) = (cx.floor() as i32, cy.floor() as i32);
        for d in 0..REACH {
            for l in -HALF_WIDTH..=HALF_WIDTH {
                let x = ox + fx * d + rx * l;
                let y = oy + fy * d + ry * l;
                if x < 0 || y < 0 || x >= W as i32 || y >= FIELD_ROWS as i32 {
                    continue;
                }
                let i = y as usize * W + x as usize;
                if self.height[i] >= self.dirt {
                    self.height[i] = DIG_AHEAD_HEIGHT;
                    self.color[i] = mix_rgb(self.color[i], 0xE8C890, 0.3);
                }
            }
        }
    }

    /// Dirt colour `down` units below the top of a wall at cell (cx, cy).
    #[inline]
    fn wall_texel(&self, cx: i32, cy: i32, down: f32) -> u32 {
        let m = cx.rem_euclid(2 * W as i32);
        let x = if m < W as i32 {
            m
        } else {
            2 * W as i32 - 1 - m
        } as usize;
        let y = (cy + down.max(0.0) as i32).clamp(0, FIELD_ROWS as i32 - 1) as usize;
        self.outside[y * W + x]
    }

    /// Height and colour at a world point. Outside the field the earth
    /// carries on (mirrored, darker) so a wide view never shows a void.
    #[inline]
    fn sample(&self, x: f32, y: f32) -> (f32, u32, i32, i32) {
        let cx = x.floor() as i32;
        let cy = y.floor() as i32;
        if cx >= 0 && cx < W as i32 && cy >= 0 && cy < FIELD_ROWS as i32 {
            let i = cy as usize * W + cx as usize;
            return (self.height[i], self.color[i], cx, cy);
        }
        let m = cx.rem_euclid(2 * W as i32);
        let mx = if m < W as i32 {
            m
        } else {
            2 * W as i32 - 1 - m
        } as usize;
        let my = cy.clamp(0, FIELD_ROWS as i32 - 1) as usize;
        let i = my * W + mx;
        let h = if cy < 0 { 0.0 } else { self.outside_height[i] };
        (h, scale_rgb(self.outside[i], 0.6), cx, cy)
    }
}

// ------------------------------------------------------------------ camera

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// World position: x = screen pixel column, y = playfield row, z = up.
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// 0 looks toward the top of the arcade screen; positive turns right.
    pub yaw: f32,
    /// Screen row of the horizon (shears the view to look up or down).
    pub horizon: f32,
    pub fov: f32,
    pub far: f32,
    /// Distance where haze starts.
    pub fog_start: f32,
}

impl Camera {
    fn basis(&self) -> ((f32, f32), (f32, f32)) {
        let (s, c) = self.yaw.sin_cos();
        ((s, -c), (c, s))
    }

    fn focal(&self, w: usize) -> f32 {
        (w as f32 / 2.0) / (self.fov / 2.0).tan()
    }

    /// A camera `dist` units behind `target` (on the floor) and `height` up,
    /// with the horizon placed so the target lands at screen centre.
    pub fn looking_at(
        target: (f32, f32),
        yaw: f32,
        dist: f32,
        height: f32,
        fov: f32,
        w: usize,
        h: usize,
    ) -> Self {
        let mut cam = Camera {
            x: 0.0,
            y: 0.0,
            z: height,
            yaw,
            horizon: 0.0,
            fov,
            far: 900.0,
            fog_start: dist * 1.6,
        };
        let (f, _) = cam.basis();
        cam.x = target.0 - f.0 * dist;
        cam.y = target.1 - f.1 * dist;
        cam.horizon = h as f32 / 2.0 - height / dist * cam.focal(w);
        cam
    }
}

/// Facing latch (0 up, 2 right, 4 down, 6 left) to a camera yaw.
pub fn yaw_for_facing(facing: u8) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    match facing & 0x07 {
        2 => FRAC_PI_2,
        4 => PI,
        6 => -FRAC_PI_2,
        _ => 0.0,
    }
}

fn approach_angle(current: f32, target: f32, rate: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let mut d = (target - current) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    current + d * rate
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    Sky,
    Cave,
}

// --------------------------------------------------------------- rendering

/// Lets worker threads write disjoint screen columns of one frame.
#[derive(Clone, Copy)]
struct Shared<T>(*mut T);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

/// Front-to-back "voxel space" column renderer with face shading and fog.
/// Columns are independent, so they are split across CPU threads.
#[allow(clippy::too_many_arguments)]
pub fn render_heightfield(
    hf: &Heightfield,
    cam: &Camera,
    out: &mut [u32],
    depth: &mut [f32],
    w: usize,
    h: usize,
    backdrop: Backdrop,
    fog: u32,
) {
    assert!(out.len() >= w * h && depth.len() >= w * h);
    for y in 0..h {
        let t = y as f32 / h as f32;
        let c = match backdrop {
            Backdrop::Sky => mix_rgb(0x1838A0, 0x90B8F0, t),
            Backdrop::Cave => mix_rgb(0x0A0604, 0x241810, t),
        };
        out[y * w..(y + 1) * w].fill(c);
    }
    depth[..w * h].fill(f32::INFINITY);

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8);
    let out_ptr = Shared(out.as_mut_ptr());
    let depth_ptr = Shared(depth.as_mut_ptr());
    let chunk = w.div_ceil(threads);
    std::thread::scope(|scope| {
        for t in 0..threads {
            let cols = (t * chunk)..((t + 1) * chunk).min(w);
            scope.spawn(move || {
                for col in cols {
                    // SAFETY: each thread writes only its own columns, inside w*h.
                    unsafe { render_column(hf, cam, out_ptr, depth_ptr, w, h, fog, col) };
                }
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
unsafe fn render_column(
    hf: &Heightfield,
    cam: &Camera,
    out: Shared<u32>,
    depth: Shared<f32>,
    w: usize,
    h: usize,
    fog: u32,
    col: usize,
) {
    let (f, r) = cam.basis();
    let tan_half = (cam.fov / 2.0).tan();
    let focal = cam.focal(w);
    let u = (2.0 * (col as f32 + 0.5) / w as f32 - 1.0) * tan_half;
    let dx = f.0 + r.0 * u;
    let dy = f.1 + r.1 * u;
    let mut ybuf = h as i32;
    let mut z = 0.3f32;
    let mut prev: Option<(f32, i32, i32)> = None;
    // Finer steps on bigger screens keep thin tunnel walls from flickering.
    let step_scale = (540.0 / h as f32).clamp(0.4, 1.0);
    while z < cam.far && ybuf > 0 {
        let (hgt, color, cx, cy) = hf.sample(cam.x + dx * z, cam.y + dy * z);
        let sy = (cam.horizon + (cam.z - hgt) / z * focal) as i32;
        if sy < ybuf {
            let shade = match prev {
                Some((ph, pcx, _)) if hgt > ph + 0.01 => {
                    if pcx != cx {
                        0.74
                    } else {
                        0.58
                    }
                }
                _ => 1.0,
            };
            let fog_t = ((z - cam.fog_start) / (cam.far - cam.fog_start))
                .max(0.0)
                .powf(1.4);
            let c = mix_rgb(scale_rgb(color, shade), fog, fog_t);
            // Dirt wall faces carry the dirt's own speckle pattern down
            // their height, so tunnel walls aren't flat bands of colour.
            let textured = shade < 1.0 && (hgt - hf.dirt).abs() < 0.01;
            let top = sy.max(0);
            for y in top..ybuf {
                let o = y as usize * w + col;
                let px = if textured {
                    let hz = cam.z - (y as f32 + 0.5 - cam.horizon) * z / focal;
                    let t = hf.wall_texel(cx, cy, (hf.dirt - hz) * DIRT_HEIGHT / hf.dirt);
                    mix_rgb(scale_rgb(t, shade), fog, fog_t)
                } else {
                    c
                };
                *out.0.add(o) = px;
                *depth.0.add(o) = z;
            }
            ybuf = top;
        }
        prev = Some((hgt, cx, cy));
        z += (0.2 + z * 0.006) * step_scale;
    }
}

/// How sprites are drawn as upright cut-outs.
pub struct BillboardStyle {
    /// World units per sprite pixel.
    pub scale: f32,
    /// Tallest a cut-out may be, in world units (inflated enemies are big).
    pub max_height: f32,
}

/// Draws sprites as upright cut-outs facing the camera, depth-tested against
/// the terrain. They stand on the tunnel floor, or on top of the dirt when
/// they are inside it (ghosting eyes). `skip` leaves sprites out.
#[allow(clippy::too_many_arguments)]
pub fn draw_billboards(
    scene: &Scene,
    hf: &Heightfield,
    cam: &Camera,
    out: &mut [u32],
    depth: &mut [f32],
    w: usize,
    h: usize,
    style: &BillboardStyle,
    skip: &dyn Fn(&SpriteImage) -> bool,
    fog: u32,
) {
    let (f, r) = cam.basis();
    let focal = cam.focal(w);
    for spr in &scene.sprites {
        if skip(spr) {
            continue;
        }
        let (cx, cy) = spr.center();
        if cy < FIELD_TOP as f32 || cy >= (FIELD_TOP + FIELD_ROWS) as f32 {
            continue;
        }
        let wy = cy - FIELD_TOP as f32;
        let rel = (cx - cam.x, wy - cam.y);
        let zf = rel.0 * f.0 + rel.1 * f.1;
        if zf < 1.5 || zf > cam.far {
            continue;
        }
        let lat = rel.0 * r.0 + rel.1 * r.1;
        let scale = style.scale.min(style.max_height / spr.h.max(1) as f32);
        let bw = spr.w as f32 * scale;
        let bh = spr.h as f32 * scale;
        let base = if hf.terrain_height(cx, wy) >= hf.dirt * 0.5 {
            hf.dirt
        } else {
            0.0
        };
        let px_per_unit = focal / zf;
        let left = w as f32 / 2.0 + (lat - bw / 2.0) * px_per_unit;
        let right = left + bw * px_per_unit;
        let top = cam.horizon + (cam.z - base - bh) * px_per_unit;
        let bottom = cam.horizon + (cam.z - base) * px_per_unit;
        let fog_t = ((zf - cam.fog_start) / (cam.far - cam.fog_start))
            .max(0.0)
            .powf(1.4);
        let x_start = left.max(0.0) as usize;
        let x_end = (right.min(w as f32)).max(0.0) as usize;
        let y_start = top.max(0.0) as usize;
        let y_end = (bottom.min(h as f32)).max(0.0) as usize;
        for y in y_start..y_end {
            let v = ((y as f32 + 0.5 - top) / (bottom - top) * spr.h as f32) as usize;
            if v >= spr.h {
                continue;
            }
            for x in x_start..x_end {
                let o = y * w + x;
                if zf >= depth[o] {
                    continue;
                }
                let u = ((x as f32 + 0.5 - left) / (right - left) * spr.w as f32) as usize;
                if u >= spr.w {
                    continue;
                }
                let p = spr.pixels[v * spr.w + u];
                if p == 0 {
                    continue;
                }
                out[o] = mix_rgb(p & 0xFFFFFF, fog, fog_t);
                depth[o] = zf;
            }
        }
    }
}

/// Copies the arcade frame into a corner box as a map, with a thin border.
#[allow(clippy::too_many_arguments)]
pub fn draw_inset(
    out: &mut [u32],
    w: usize,
    h: usize,
    arcade: &[u32],
    x0: usize,
    y0: usize,
    iw: usize,
    ih: usize,
) {
    for y in 0..ih + 2 {
        for x in 0..iw + 2 {
            let (ox, oy) = (x0 + x, y0 + y);
            if ox >= w || oy >= h {
                continue;
            }
            let o = oy * w + ox;
            if x == 0 || y == 0 || x == iw + 1 || y == ih + 1 {
                out[o] = 0x606070;
            } else {
                let sx = (x - 1) * W / iw;
                let sy = (y - 1) * H / ih;
                out[o] = arcade[sy * W + sx] & 0xFFFFFF;
            }
        }
    }
}

/// Copies arcade rows `rows` (score or lives/round text) to the screen at
/// a whole-number `scale`, over a darkened band so it reads on any scene.
#[allow(clippy::too_many_arguments)]
pub fn draw_hud_strip(
    out: &mut [u32],
    w: usize,
    h: usize,
    arcade: &[u32],
    rows: std::ops::Range<usize>,
    x0: usize,
    y0: usize,
    scale: usize,
) {
    let sw = W * scale;
    let sh = rows.len() * scale;
    for y in 0..sh {
        for x in 0..sw {
            let (ox, oy) = (x0 + x, y0 + y);
            if ox >= w || oy >= h {
                continue;
            }
            let o = oy * w + ox;
            let src = arcade[(rows.start + y / scale) * W + x / scale] & 0xFFFFFF;
            // Arcade text sits on black (or the sky's blue): show only the letters.
            let r = (src >> 16) & 0xFF;
            let g = (src >> 8) & 0xFF;
            let b = src & 0xFF;
            let is_letter = r.max(g) > 0x60 || (b > 0xC0 && r > 0x40);
            out[o] = if is_letter {
                src
            } else {
                scale_rgb(out[o], 0.45)
            };
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_rect(out: &mut [u32], w: usize, h: usize, x0: i32, y0: i32, rw: i32, rh: i32, c: u32) {
    for y in y0.max(0)..(y0 + rh).min(h as i32) {
        for x in x0.max(0)..(x0 + rw).min(w as i32) {
            out[y as usize * w + x as usize] = c;
        }
    }
}

/// A simple pump held at the bottom of the first-person view.
fn draw_pump_hud(out: &mut [u32], w: usize, h: usize, firing: bool, frame: u32) {
    let k = h as f32 / 540.0;
    let s = |v: f32| (v * k) as i32;
    let cx = w as i32 / 2;
    let bob = if firing {
        ((frame / 3) % 2) as i32 * s(4.0)
    } else {
        0
    };
    let base_y = h as i32 - s(90.0) + bob;
    fill_rect(
        out,
        w,
        h,
        cx - s(46.0),
        base_y + s(30.0),
        s(92.0),
        s(70.0),
        0x3060D0,
    ); // sleeve
    fill_rect(out, w, h, cx - s(30.0), base_y, s(60.0), s(46.0), 0xC8C8D0); // pump body
    fill_rect(out, w, h, cx - s(30.0), base_y, s(60.0), s(6.0), 0xF0F0F8);
    let nozzle_top = base_y - s(26.0);
    fill_rect(
        out,
        w,
        h,
        cx - s(6.0),
        nozzle_top,
        s(12.0),
        s(28.0),
        0x909098,
    );
    if firing {
        let line_top = h as i32 / 2 + s(10.0);
        fill_rect(
            out,
            w,
            h,
            cx - s(2.0),
            line_top,
            s(4.0).max(2),
            nozzle_top - line_top,
            0xF8F0A0,
        );
    }
    // Aim mark.
    let t = s(2.0).max(2);
    fill_rect(
        out,
        w,
        h,
        cx - t / 2,
        h as i32 / 2 - s(6.0),
        t,
        s(12.0),
        0xFFFFFF,
    );
    fill_rect(
        out,
        w,
        h,
        cx - s(6.0),
        h as i32 / 2 - t / 2,
        s(12.0),
        t,
        0xFFFFFF,
    );
}

// ------------------------------------------------------------- view state

/// Largest 3D frame drawn; bigger windows stretch it.
pub const MAX_3D_W: usize = 1920;
pub const MAX_3D_H: usize = 1080;

/// Everything the new modes keep between frames.
pub struct ModeRenderer {
    pub mode: ViewMode,
    pub voxel_camera: VoxelCamera,
    pub orbit_yaw: f32,
    pub show_map: bool,
    pub relative_controls: bool,
    hf: Heightfield,
    depth: Vec<f32>,
    size: (usize, usize),
    smooth_pos: Option<(f32, f32)>,
    smooth_yaw: f32,
    frame: u32,
}

impl ModeRenderer {
    pub fn new(mode: ViewMode) -> Self {
        Self {
            mode,
            voxel_camera: VoxelCamera::Overview,
            orbit_yaw: 0.0,
            show_map: true,
            relative_controls: true,
            hf: Heightfield::new(),
            depth: Vec::new(),
            size: (VIEW3D_W, VIEW3D_H),
            smooth_pos: None,
            smooth_yaw: 0.0,
            frame: 0,
        }
    }

    /// Draw the 3D views at the window's size (capped at 1920x1080, 16:9 kept).
    pub fn set_output_size(&mut self, width: usize, height: usize) {
        let (mut w, mut h) = (width.max(320), height.max(180));
        if w > MAX_3D_W || h > MAX_3D_H {
            let k = (MAX_3D_W as f32 / w as f32).min(MAX_3D_H as f32 / h as f32);
            w = (w as f32 * k) as usize;
            h = (h as f32 * k) as usize;
        }
        self.size = (w, h);
    }

    /// Size of the frame `render` draws for the current mode.
    pub fn frame_size(&self) -> (usize, usize) {
        match self.mode {
            ViewMode::Classic => (W, H),
            ViewMode::Widescreen => (WIDE_W, WIDE_H),
            ViewMode::Voxel | ViewMode::FirstPerson => self.size,
        }
    }

    /// Smoothed player position; the flag is true when the camera jumped
    /// (first frame, new round, or a teleport) instead of easing.
    fn track_player(&mut self, scene: &Scene, rate: f32) -> ((f32, f32), bool) {
        let target = match (scene.player, self.smooth_pos) {
            (Some(p), _) => (p.cx, p.cy - FIELD_TOP as f32),
            // Between lives there is no player: hold the camera where it was.
            (None, Some(pos)) => return (pos, false),
            (None, None) => (W as f32 / 2.0, FIELD_ROWS as f32 / 2.0),
        };
        let (pos, jumped) = match self.smooth_pos {
            Some((x, y)) if (x - target.0).abs() + (y - target.1).abs() < 48.0 => (
                (x + (target.0 - x) * rate, y + (target.1 - y) * rate),
                false,
            ),
            _ => (target, true),
        };
        self.smooth_pos = Some(pos);
        (pos, jumped)
    }

    fn draw_overlays(&self, out: &mut [u32], w: usize, h: usize, arcade: &[u32]) {
        let k = (h / 360).max(1);
        // Score along the top, lives and round along the bottom-left.
        draw_hud_strip(out, w, h, arcade, 0..FIELD_TOP, 8, 8, k);
        let bottom_y = h.saturating_sub(FIELD_TOP * k + 8);
        draw_hud_strip(out, w, h, arcade, (H - FIELD_TOP)..H, 8, bottom_y, k);
        if self.show_map {
            let ih = h * 193 / 540;
            let iw = ih * W / H;
            draw_inset(out, w, h, arcade, w.saturating_sub(iw + 10), 8, iw, ih);
        }
    }

    /// Draws the current mode into `out`, which must hold `frame_size()`
    /// pixels. Returns the frame's width and height. `arcade` is the
    /// composited classic frame (used as-is, for the map and the HUD).
    pub fn render(&mut self, scene: &Scene, arcade: &[u32], out: &mut [u32]) -> (usize, usize) {
        self.frame = self.frame.wrapping_add(1);
        let (w, h) = self.frame_size();
        if self.depth.len() < w * h {
            self.depth.resize(w * h, f32::INFINITY);
        }
        match self.mode {
            ViewMode::Classic => {
                for (o, a) in out[..W * H].iter_mut().zip(arcade) {
                    *o = a & 0xFFFFFF;
                }
            }
            ViewMode::Widescreen => render_widescreen(scene, arcade, out),
            ViewMode::Voxel => {
                self.hf.build(scene, true, VOXEL_DIRT_HEIGHT);
                let cam = match self.voxel_camera {
                    VoxelCamera::Overview => {
                        self.smooth_pos = None;
                        let target = (W as f32 / 2.0, FIELD_ROWS as f32 * 0.62);
                        Camera::looking_at(target, self.orbit_yaw, 520.0, 420.0, 0.72, w, h)
                    }
                    VoxelCamera::Follow => {
                        let (p, _) = self.track_player(scene, 0.25);
                        Camera::looking_at(p, self.orbit_yaw, 120.0, 95.0, 1.0, w, h)
                    }
                };
                let fog = 0x90B0D8;
                render_heightfield(
                    &self.hf,
                    &cam,
                    out,
                    &mut self.depth,
                    w,
                    h,
                    Backdrop::Sky,
                    fog,
                );
                // Characters stand up as cut-outs; rocks stay as raised blocks.
                let style = BillboardStyle {
                    scale: 1.0,
                    max_height: 22.0,
                };
                let skip = |s: &SpriteImage| ROCK_SLOTS.contains(&s.slot);
                draw_billboards(
                    scene,
                    &self.hf,
                    &cam,
                    out,
                    &mut self.depth,
                    w,
                    h,
                    &style,
                    &skip,
                    fog,
                );
                self.draw_overlays(out, w, h, arcade);
            }
            ViewMode::FirstPerson => {
                self.hf.build(scene, false, DIRT_HEIGHT);
                let (p, jumped) = self.track_player(scene, 0.4);
                let facing_yaw = scene.player.map(|pl| yaw_for_facing(pl.facing));
                if let Some(pl) = scene.player {
                    let wy = pl.cy - FIELD_TOP as f32;
                    self.hf.clear_around(pl.cx, wy, 7.0);
                    self.hf.cut_ahead(pl.cx, wy, yaw_for_facing(pl.facing));
                }
                let target_yaw = facing_yaw.unwrap_or(self.smooth_yaw);
                self.smooth_yaw = if jumped {
                    target_yaw
                } else {
                    approach_angle(self.smooth_yaw, target_yaw, 0.22)
                };
                let cam = Camera {
                    x: p.0,
                    y: p.1,
                    z: EYE_HEIGHT,
                    yaw: self.smooth_yaw,
                    horizon: h as f32 / 2.0,
                    fov: 1.35,
                    far: 170.0,
                    fog_start: 10.0,
                };
                let on_surface = p.1 + (FIELD_TOP as f32) < SKY_BOTTOM as f32;
                let (backdrop, fog) = if on_surface || !scene.bg_enabled {
                    (Backdrop::Sky, 0x5070A0)
                } else {
                    (Backdrop::Cave, 0x0C0806)
                };
                render_heightfield(&self.hf, &cam, out, &mut self.depth, w, h, backdrop, fog);
                let firing = scene.player.map(|pl| pl.harpoon).unwrap_or(false);
                let player = scene.player;
                // The arcade's flat hose and arrow are replaced by the pump
                // line, so hide non-enemy sprites lying ahead while firing.
                let skip = |s: &SpriteImage| {
                    if s.slot == PLAYER_SPRITE {
                        return true;
                    }
                    if !firing || ENEMY_SLOTS.contains(&s.slot) || ROCK_SLOTS.contains(&s.slot) {
                        return false;
                    }
                    let Some(pl) = player else { return false };
                    let (sx, sy) = s.center();
                    let (dx, dy) = (sx - pl.cx, sy - pl.cy);
                    let (fwd, side) = match pl.facing & 0x06 {
                        2 => (dx, dy),
                        4 => (dy, -dx),
                        6 => (-dx, -dy),
                        _ => (-dy, dx),
                    };
                    fwd > -4.0 && fwd < 80.0 && side.abs() < 12.0
                };
                let style = BillboardStyle {
                    scale: BILLBOARD_SCALE,
                    max_height: 13.0,
                };
                draw_billboards(
                    scene,
                    &self.hf,
                    &cam,
                    out,
                    &mut self.depth,
                    w,
                    h,
                    &style,
                    &skip,
                    fog,
                );
                draw_pump_hud(out, w, h, firing, self.frame);
                self.draw_overlays(out, w, h, arcade);
            }
        }
        (w, h)
    }
}

// ------------------------------------------------------- relative controls

/// Turns "forward / back / turn left / turn right" into the arcade's four
/// screen directions, based on the way Dig Dug is facing.
///
/// A turn or reverse is fixed when its key goes down and held while the key
/// stays down, so the game can finish walking to the next grid line and turn
/// there exactly as it does with a joystick.
#[derive(Default)]
pub struct RelativeControls {
    latched: Option<u8>,
    prev: (bool, bool, bool),
}

pub fn input_for_facing(facing: u8) -> u8 {
    match facing & 0x07 {
        2 => INPUT_RIGHT,
        4 => INPUT_DOWN,
        6 => INPUT_LEFT,
        _ => INPUT_UP,
    }
}

impl RelativeControls {
    pub fn map(&mut self, facing: u8, forward: bool, back: bool, left: bool, right: bool) -> u8 {
        let facing = facing & 0x06;
        let rotate = |steps: u8| (facing + steps * 2) & 0x06;
        let (pl, pr, pb) = self.prev;
        if left && !pl {
            self.latched = Some(rotate(3));
        } else if right && !pr {
            self.latched = Some(rotate(1));
        } else if back && !pb {
            self.latched = Some(rotate(2));
        }
        if !left && !right && !back {
            self.latched = None;
        }
        self.prev = (left, right, back);
        match self.latched {
            Some(dir) => input_for_facing(dir),
            None if forward => input_for_facing(facing),
            None => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::synthetic_scene;

    #[test]
    fn turning_left_while_facing_down_moves_right_on_screen() {
        let mut rc = RelativeControls::default();
        assert_eq!(rc.map(4, false, false, true, false), INPUT_RIGHT);
        // Still held after the game has turned: keeps the same screen direction.
        assert_eq!(rc.map(2, false, false, true, false), INPUT_RIGHT);
        assert_eq!(rc.map(2, true, false, false, false), INPUT_RIGHT);
        assert_eq!(rc.map(2, false, false, false, false), 0);
        assert_eq!(rc.map(0, false, true, false, false), INPUT_DOWN);
        assert_eq!(rc.map(0, false, false, false, false), 0);
        assert_eq!(rc.map(6, false, false, false, true), INPUT_UP);
    }

    #[test]
    fn every_mode_renders_a_lit_frame_from_a_synthetic_scene() {
        let scene = synthetic_scene();
        let arcade = vec![0x404040u32; W * H];
        let mut out = vec![0u32; VIEW3D_W * VIEW3D_H];
        for mode in [
            ViewMode::Classic,
            ViewMode::Widescreen,
            ViewMode::Voxel,
            ViewMode::FirstPerson,
        ] {
            let mut r = ModeRenderer::new(mode);
            r.voxel_camera = VoxelCamera::Follow;
            out.fill(0);
            let (w, h) = r.render(&scene, &arcade, &mut out);
            assert_eq!((w, h), r.frame_size());
            let lit = out[..w * h].iter().filter(|&&p| p != 0).count();
            assert!(lit > w * h / 2, "{mode:?} lit only {lit} pixels");
        }
    }

    #[test]
    fn digging_lowers_only_the_strip_ahead_of_dig_dug() {
        let scene = synthetic_scene();
        let mut hf = Heightfield::new();
        hf.build(&scene, false, DIRT_HEIGHT);
        // Facing right from the start shaft, at playfield row 100.
        hf.cut_ahead(104.0, 100.0, yaw_for_facing(2));
        let at = |x: usize, y: usize| hf.height[y * W + x];
        assert_eq!(at(130, 100), DIG_AHEAD_HEIGHT);
        assert_eq!(at(130, 120), DIRT_HEIGHT);
        assert_eq!(at(80, 100), DIRT_HEIGHT);
    }

    #[test]
    fn output_size_follows_the_window_up_to_1080p() {
        let mut r = ModeRenderer::new(ViewMode::Voxel);
        r.set_output_size(1280, 720);
        assert_eq!(r.frame_size(), (1280, 720));
        r.set_output_size(3840, 2160);
        assert_eq!(r.frame_size(), (1920, 1080));
        r.mode = ViewMode::Classic;
        assert_eq!(r.frame_size(), (W, H));
    }

    #[test]
    fn camera_holds_still_while_no_player_is_on_the_field() {
        let mut scene = synthetic_scene();
        let mut r = ModeRenderer::new(ViewMode::FirstPerson);
        let first = r.track_player(&scene, 0.4).0;
        scene.player = None;
        assert_eq!(r.track_player(&scene, 0.4), (first, false));
    }

    #[test]
    fn first_person_camera_sees_tunnel_walls_rise_above_eye_level() {
        let scene = synthetic_scene();
        let mut hf = Heightfield::new();
        hf.build(&scene, false, DIRT_HEIGHT);
        // Standing in the vertical start shaft looking down it.
        let cam = Camera {
            x: 104.0,
            y: 100.0,
            z: EYE_HEIGHT,
            yaw: std::f32::consts::PI,
            horizon: 270.0,
            fov: 1.35,
            far: 170.0,
            fog_start: 10.0,
        };
        let mut out = vec![0u32; VIEW3D_W * VIEW3D_H];
        let mut depth = vec![0f32; VIEW3D_W * VIEW3D_H];
        render_heightfield(
            &hf,
            &cam,
            &mut out,
            &mut depth,
            VIEW3D_W,
            VIEW3D_H,
            Backdrop::Cave,
            0,
        );
        // Screen edges above the horizon are close walls, not far away.
        assert!(depth[200 * VIEW3D_W + 5] < 30.0);
        assert!(depth[200 * VIEW3D_W + VIEW3D_W - 5] < 30.0);
    }
}
