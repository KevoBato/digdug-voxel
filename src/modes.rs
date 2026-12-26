//! New ways to view the game: widescreen 2D, a voxel 3D diorama and a
//! first-person view from inside the tunnels. All of them draw from a
//! [`Scene`], so gameplay is still the original translated game logic.
//!
//! The 3D views use a CPU "voxel space" height-field renderer: every arcade
//! pixel of the playfield becomes one column whose height says whether it is
//! dirt, tunnel floor, sky band or a sprite. It needs no GPU libraries.

use std::borrow::Cow;

use crate::crumbs::Crumbs;
use crate::detail::{self, Detail};
use crate::figures::{self, Figure, Figures, Model, Stand};
use crate::hardware::{INPUT_DOWN, INPUT_LEFT, INPUT_RIGHT, INPUT_UP};
use crate::light::{Glow, Lights, Shade};
use crate::scene::{
    Cell, PlayerView, Scene, SpriteImage, ENEMY_SLOTS, EYE_BLACK, FIELD_BOTTOM, FIELD_ROWS, FIELD_TOP, H,
    HOSE_SLOTS, PLAYER_SPRITE, ROCK_SLOTS, SKY_BOTTOM, W,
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
    ThirdPerson,
}

impl ViewMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "classic" | "arcade" => Some(Self::Classic),
            "wide" | "widescreen" => Some(Self::Widescreen),
            "voxel" | "3d" => Some(Self::Voxel),
            "fp" | "first-person" | "firstperson" => Some(Self::FirstPerson),
            "tp" | "third-person" | "thirdperson" | "chase" => Some(Self::ThirdPerson),
            _ => None,
        }
    }

    /// Views drawn from the `Scene`, which must be refreshed for them.
    pub fn is_3d(self) -> bool {
        matches!(self, Self::Voxel | Self::FirstPerson | Self::ThirdPerson)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Widescreen => "Widescreen",
            Self::Voxel => "Voxel 3D",
            Self::FirstPerson => "First-person",
            Self::ThirdPerson => "Third-person",
        }
    }

    pub fn frame_size(self) -> (usize, usize) {
        match self {
            Self::Classic => (W, H),
            Self::Widescreen => (WIDE_W, WIDE_H),
            Self::Voxel | Self::FirstPerson | Self::ThirdPerson => (VIEW3D_W, VIEW3D_H),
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

/// Camera distance chosen by the player, eased so it never jumps. 1.0 is the
/// normal close view; bigger numbers are further away.
#[derive(Clone, Copy, Debug)]
pub struct Zoom {
    target: f32,
    now: f32,
}

impl Zoom {
    pub const MIN: f32 = 0.6;
    pub const MAX: f32 = 3.5;

    fn new() -> Self {
        Self {
            target: 1.0,
            now: 1.0,
        }
    }

    fn set(&mut self, level: f32) {
        self.target = level.clamp(Self::MIN, Self::MAX);
        self.now = self.target;
    }

    /// Eases toward the chosen level over a frame of `dt` seconds.
    fn step(&mut self, dt: f32) -> f32 {
        self.now += (self.target - self.now) * rate_for_frame(0.18, dt);
        self.now
    }
}

// ---------------------------------------------------------------- colours

pub(crate) fn scale_rgb(c: u32, f: f32) -> u32 {
    let f = f.max(0.0);
    let r = (((c >> 16) & 0xFF) as f32 * f).min(255.0) as u32;
    let g = (((c >> 8) & 0xFF) as f32 * f).min(255.0) as u32;
    let b = ((c & 0xFF) as f32 * f).min(255.0) as u32;
    (r << 16) | (g << 8) | b
}

pub(crate) fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |s: u32| -> u32 {
        let x = ((a >> s) & 0xFF) as f32;
        let y = ((b >> s) & 0xFF) as f32;
        ((x + (y - x) * t) as u32).min(255)
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// The dark floor of a tunnel dug through dirt of this colour.
pub(crate) fn tunnel_floor(dirt: u32) -> u32 {
    scale_rgb(mix_rgb(dirt, 0x201810, 0.5), 0.45)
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
    /// What kind of surface each cell is, for texture-pack colouring.
    pub kind: Vec<Surface>,
    /// Texture-pack background and its scale, when a pack is loaded.
    pub hd_bg: Option<(std::sync::Arc<Vec<u32>>, usize)>,
    /// Leave message letters off the ground (they are drawn on screen).
    pub hide_text: bool,
    /// Leave rocks out of the ground because they are drawn as figures.
    pub solid_rocks: bool,
    /// Finer dirt in small cubes, drawn in place of the plain surfaces.
    pub detail: Option<Box<Detail>>,
    /// The view curves, so the card needs its surfaces in small pieces.
    pub curved: bool,
}

/// Surface kinds that take their colour from the background picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Other,
    Dirt,
    Tunnel,
    Sky,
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
            kind: vec![Surface::Other; W * FIELD_ROWS],
            hd_bg: None,
            hide_text: false,
            solid_rocks: false,
            detail: None,
            curved: false,
        }
    }

    /// `extrude_rocks` raises rock sprites as blocks (voxel view); other
    /// sprites are drawn separately as upright cut-outs.
    pub fn build(&mut self, scene: &Scene, extrude_rocks: bool, dirt: f32) {
        self.dirt = dirt;
        self.hd_bg = scene.hd.as_ref().map(|hd| (hd.bg.clone(), hd.k));
        let dirt_height = dirt;
        // Rocks that stand there as figures leave the ground as it is.
        let rocks = scene.sprites.iter().filter(|s| self.solid_rocks && figures::is_rock(s));
        let solid_rocks: Vec<usize> = rocks.map(|s| s.slot).collect();
        for fy in 0..FIELD_ROWS {
            let sy = fy + FIELD_TOP;
            for x in 0..W {
                let si = sy * W + x;
                let i = fy * W + x;
                let bg = scene.bg[si];
                let cell = match scene.cells[si] {
                    Cell::Text if self.hide_text && is_message_tile(scene, x, sy) => {
                        scene.ground[si]
                    }
                    cell => cell,
                };
                let (mut h, mut c) = match cell {
                    Cell::Dirt => (dirt_height, bg),
                    Cell::Tunnel => (0.0, tunnel_floor(bg)),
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
                if extrude_rocks
                    && scene.sprite_layer[si] != 0
                    && ROCK_SLOTS.contains(&owner)
                    && !solid_rocks.contains(&owner)
                {
                    h = if h >= dirt_height * 0.5 {
                        dirt_height + 2.0
                    } else {
                        SPRITE_HEIGHT
                    };
                    c = scene.sprite_layer[si] & 0xFFFFFF;
                }
                self.height[i] = h;
                self.color[i] = c;
                self.kind[i] = match (cell, h == 0.0 || h == dirt_height) {
                    (_, false) => Surface::Other,
                    (Cell::Dirt, _) => Surface::Dirt,
                    (Cell::Tunnel, _) => Surface::Tunnel,
                    (Cell::Sky, _) => Surface::Sky,
                    _ => Surface::Other,
                };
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

    /// Brings the finer dirt, if it is on, in step with the cells.
    pub fn refine(&mut self) {
        if let Some(mut detail) = self.detail.take() {
            detail.update(self);
            self.detail = Some(detail);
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
                    self.kind[i] = Surface::Other;
                }
            }
        }
    }

    /// Texture-pack colour of the flat top at world point (x, y), when the
    /// pack covers it. Tunnel floors get the same darkening as without a pack.
    #[inline]
    fn hd_top(&self, x: f32, y: f32) -> Option<u32> {
        let (bg, k) = self.hd_bg.as_ref()?;
        if x < 0.0 || y < 0.0 || x >= W as f32 || y >= FIELD_ROWS as f32 {
            return None;
        }
        let cell = y as usize * W + x as usize;
        let bx = ((x * *k as f32) as usize).min(W * k - 1);
        let by = (((y + FIELD_TOP as f32) * *k as f32) as usize).min(H * k - 1);
        let c = *bg.get(by * W * k + bx)?;
        match self.kind[cell] {
            Surface::Dirt | Surface::Sky => Some(c),
            Surface::Tunnel => Some(tunnel_floor(c)),
            Surface::Other => None,
        }
    }

    /// A quick hash of the terrain's heights and colours (and which pack
    /// background is in use), to tell when a cached picture of it is stale.
    pub fn fingerprint(&self) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for (hgt, col) in self.height.iter().zip(&self.color) {
            hash = (hash ^ (u64::from(hgt.to_bits()) << 32 | u64::from(*col)))
                .wrapping_mul(0x0100_0000_01b3);
        }
        if let Some((bg, k)) = &self.hd_bg {
            hash ^= (std::sync::Arc::as_ptr(bg) as u64).rotate_left(17) ^ *k as u64;
        }
        hash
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
            // Where a tunnel is already open, leave its walls alone.
            let open = (-3..=3).all(|l| {
                let (x, y) = (ox + fx * d + rx * l, oy + fy * d + ry * l);
                (0..W as i32).contains(&x)
                    && (0..FIELD_ROWS as i32).contains(&y)
                    && self.height[y as usize * W + x as usize] < self.dirt
            });
            if open {
                continue;
            }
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
                    self.kind[i] = Surface::Other;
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

/// The strongest setting of `ModeRenderer::curve`.
pub const MAX_CURVE: u32 = 3;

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
    /// How the ground curves down: from `bend_from` on it drops by `bend`
    /// times the square of the distance past there.
    pub bend: f32,
    pub bend_from: f32,
}

impl Camera {
    /// How high the camera is above level ground `z` away. Things that are
    /// further down a curved world look lower by just this much.
    pub fn above(&self, z: f32) -> f32 {
        let past = (z - self.bend_from).max(0.0);
        self.z + self.bend * past * past
    }

    /// Curves the world by `curve` (0 to `MAX_CURVE`), from `from` on.
    /// `size` is how far away the camera looks: the further, the gentler.
    fn curved(mut self, curve: u32, from: f32, size: f32) -> Self {
        const STRENGTH: [f32; MAX_CURVE as usize + 1] = [0.0, 0.075, 0.15, 0.235];
        self.bend = STRENGTH[curve.min(MAX_CURVE) as usize] / size;
        self.bend_from = from;
        self
    }

    pub fn basis(&self) -> ((f32, f32), (f32, f32)) {
        let (s, c) = self.yaw.sin_cos();
        ((s, -c), (c, s))
    }

    pub fn focal(&self, w: usize) -> f32 {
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
            bend: 0.0,
            bend_from: 0.0,
        };
        let (f, _) = cam.basis();
        cam.x = target.0 - f.0 * dist;
        cam.y = target.1 - f.1 * dist;
        cam.horizon = h as f32 / 2.0 - height / dist * cam.focal(w);
        cam
    }
}

/// Some arcade cabinets run Linux on an upright screen, which has cameras and
/// a layout of its own.
pub fn is_upright(w: usize, h: usize) -> bool {
    cfg!(target_os = "linux") && h > w
}

/// Cameras for an upright screen, `w` by `h`. They look down more steeply, so
/// that the ground ahead fills the height instead of sky.
mod upright {
    use super::{Camera, FIELD_ROWS, FIELD_TOP, W};

    /// Whole-number size of the score's letters, to fit the width.
    pub fn score_scale(w: usize) -> usize {
        (w.saturating_sub(16) / W).max(1)
    }

    /// Fits the whole field between the score and the lives.
    pub fn overview(yaw: f32, w: usize, h: usize) -> Camera {
        // How far the camera is from the field's near edge and far edge.
        // Being this far away keeps the two about as wide as each other.
        let (near, far) = (900.0, 900.0 + FIELD_ROWS as f32);
        let focal = w as f32 * 0.98 * near / W as f32;
        let tall = (h as f32 * 0.76).min(w as f32 * 1.25);
        let height = tall / (focal * (1.0 / near - 1.0 / far));
        let fov = 2.0 * (w as f32 / 2.0 / focal).atan();
        let middle = (W as f32 / 2.0, FIELD_ROWS as f32 / 2.0);
        let mut cam = Camera::looking_at(middle, yaw, (near + far) / 2.0, height, fov, w, h);
        let lives = FIELD_TOP * score_scale(w) + 16;
        cam.horizon = (h - lives) as f32 - height * focal / near;
        (cam.far, cam.fog_start) = (3000.0, 2000.0);
        cam
    }

    /// Follows from behind, with the target below the middle of the screen
    /// so more shows of what is ahead.
    pub fn behind(target: (f32, f32), yaw: f32, (dist, height): (f32, f32), fov: f32, w: usize, h: usize) -> Camera {
        let mut cam = Camera::looking_at(target, yaw, dist, height, fov, w, h);
        cam.horizon += h as f32 * 0.1;
        (cam.far, cam.fog_start) = (1500.0, dist * 3.0);
        cam
    }

    /// The follow camera sees more to begin with, so it zooms out less.
    pub fn follow_zoom(zoom: f32) -> f32 {
        if zoom > 1.0 { 1.0 + (zoom - 1.0) * 0.32 } else { zoom }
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

impl Backdrop {
    /// Colours at the top and bottom of the picture.
    pub fn colours(self) -> (u32, u32) {
        match self {
            Self::Sky => (0x1838A0, 0x90B8F0),
            Self::Cave => (0x0A0604, 0x241810),
        }
    }
}

// --------------------------------------------------------------- rendering

/// Front-to-back "voxel space" column renderer with face shading and fog.
///
/// Columns are drawn into `scratch` and `depth` stored column by column
/// (pixel (x, y) at `x * h + y`), so each CPU thread writes its own
/// contiguous memory; the colours are then copied into the row-major `out`.
/// `depth` stays column-major for `draw_billboards`.
#[allow(clippy::too_many_arguments)]
pub fn render_heightfield(
    hf: &Heightfield,
    cam: &Camera,
    out: &mut [u32],
    scratch: &mut Vec<u32>,
    depth: &mut [f32],
    w: usize,
    h: usize,
    backdrop: Backdrop,
    fog: u32,
) {
    assert!(out.len() >= w * h && depth.len() >= w * h);
    if scratch.len() < w * h {
        scratch.resize(w * h, 0);
    }
    let gradient: Vec<u32> = (0..h)
        .map(|y| {
            let (top, bottom) = backdrop.colours();
            mix_rgb(top, bottom, y as f32 / h as f32)
        })
        .collect();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 16);
    let chunk = w.div_ceil(threads);
    let gradient = &gradient;
    std::thread::scope(|scope| {
        let colours = scratch[..w * h].chunks_mut(chunk * h);
        let depths = depth[..w * h].chunks_mut(chunk * h);
        for (t, (colour, dep)) in colours.zip(depths).enumerate() {
            scope.spawn(move || {
                for (i, (c, d)) in colour.chunks_mut(h).zip(dep.chunks_mut(h)).enumerate() {
                    c.copy_from_slice(gradient);
                    d.fill(f32::INFINITY);
                    let col = t * chunk + i;
                    match &hf.detail {
                        Some(fine) => detail::render_column(fine, hf, cam, c, d, w, h, fog, col),
                        None => render_column(hf, cam, c, d, w, h, fog, col),
                    }
                }
            });
        }
    });
    // Column-major to row-major, in bands of rows and blocks of columns.
    let band = h.div_ceil(threads);
    let scratch = &scratch[..];
    std::thread::scope(|scope| {
        for (b, rows) in out[..w * h].chunks_mut(band * w).enumerate() {
            scope.spawn(move || {
                let y0 = b * band;
                let lines = rows.len() / w;
                for x0 in (0..w).step_by(64) {
                    let x1 = (x0 + 64).min(w);
                    for dy in 0..lines {
                        let line = &mut rows[dy * w..dy * w + w];
                        for x in x0..x1 {
                            line[x] = scratch[x * h + y0 + dy];
                        }
                    }
                }
            });
        }
    });
}

fn render_column(
    hf: &Heightfield,
    cam: &Camera,
    out: &mut [u32],
    depth: &mut [f32],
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
    // Anything nearer than where the bottom screen row meets the tallest
    // terrain is below the screen, so start there (a big saving for the
    // high overview camera).
    let below_bottom = h as f32 - cam.horizon;
    let tallest = hf.dirt + 3.0;
    let mut z = if below_bottom > 0.0 && cam.z > tallest {
        ((cam.z - tallest) * focal / below_bottom).max(0.3) * 0.98
    } else {
        0.3
    };
    let mut prev: Option<(f32, i32, i32)> = None;
    // Steps no longer than a cell nearby, and about one screen pixel's
    // footprint far away, so thin tunnel walls never flicker.
    let near_step = 0.25f32;
    let far_step = 1.2 / focal;
    while z < cam.far && ybuf > 0 {
        let (sx, sy_world) = (cam.x + dx * z, cam.y + dy * z);
        // Fast path inside the field; `sample` handles the world beyond it.
        let (hgt, color, cx, cy) =
            if sx >= 0.0 && sy_world >= 0.0 && sx < W as f32 && sy_world < FIELD_ROWS as f32 {
                let (cx, cy) = (sx as i32, sy_world as i32);
                let i = cy as usize * W + cx as usize;
                (hf.height[i], hf.color[i], cx, cy)
            } else {
                hf.sample(sx, sy_world)
            };
        let sy = (cam.horizon + (cam.above(z) - hgt) * focal / z) as i32;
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
            let c = if fog_t > 0.0 {
                mix_rgb(scale_rgb(color, shade), fog, fog_t)
            } else {
                scale_rgb(color, shade)
            };
            // Dirt wall faces carry the dirt's own speckle pattern down
            // their height, so tunnel walls aren't flat bands of colour.
            let textured = shade < 1.0 && (hgt - hf.dirt).abs() < 0.01;
            let top = sy.max(0);
            let hd_top = shade == 1.0 && hf.hd_bg.is_some() && cam.z > hgt;
            for y in top..ybuf {
                let o = y as usize;
                let below = y as f32 + 0.5 - cam.horizon;
                let hd = if hd_top && below > 0.0 {
                    // Where this pixel's ray meets the flat top, for full detail.
                    let zp = (cam.above(z) - hgt) * focal / below;
                    hf.hd_top(cam.x + dx * zp, cam.y + dy * zp).map(|t| (t, zp))
                } else {
                    None
                };
                let px = if let Some((t, zp)) = hd {
                    let ft = ((zp - cam.fog_start) / (cam.far - cam.fog_start))
                        .max(0.0)
                        .powf(1.4);
                    mix_rgb(t, fog, ft)
                } else if textured {
                    let hz = cam.above(z) - (y as f32 + 0.5 - cam.horizon) * z / focal;
                    let t = hf.wall_texel(cx, cy, (hf.dirt - hz) * DIRT_HEIGHT / hf.dirt);
                    mix_rgb(scale_rgb(t, shade), fog, fog_t)
                } else {
                    c
                };
                out[o] = px;
                depth[o] = z;
            }
            ybuf = top;
        }
        prev = Some((hgt, cx, cy));
        z += near_step.max(z * far_step).min(1.0);
    }
}

/// How sprites are drawn as upright cut-outs.
pub struct BillboardStyle {
    /// World units per sprite pixel.
    pub scale: f32,
    /// Tallest a cut-out may be, in world units (inflated enemies are big).
    pub max_height: f32,
    /// Draw Dig Dug and inflated enemies over the dirt just in front of them.
    /// They would otherwise be cut off by the tunnel's near edge.
    pub over_dirt: bool,
    /// Solid figures stand among the sprites, so both must count as equally
    /// nearer than the terrain.
    pub beside_figures: bool,
    /// Stand Dig Dug's sideways pictures up (views that turn with him).
    pub upright_player: bool,
}

/// A sprite placed on screen: an upright rectangle at one distance.
pub struct Billboard<'a> {
    pub image: Cow<'a, SpriteImage>,
    /// Texture-pack picture of the same sprite, and its scale.
    pub hd: Option<(&'a Vec<u32>, usize)>,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// Distance to compare with the terrain.
    pub near: f32,
    /// True distance, for ordering sprites.
    pub distance: f32,
    pub fog: f32,
}

/// How much haze covers something `z` away, from 0 to 1.
pub(crate) fn fog_amount(cam: &Camera, z: f32) -> f32 {
    ((z - cam.fog_start) / (cam.far - cam.fog_start))
        .max(0.0)
        .powf(1.4)
}

/// Works out where sprites stand as upright cut-outs facing the camera. They
/// stand on the tunnel floor, or on top of the dirt when they are inside it
/// (ghosting eyes). `skip` leaves sprites out; messages are always left to
/// `message_overlays`.
#[allow(clippy::too_many_arguments)]
pub fn place_billboards<'a>(
    scene: &'a Scene,
    hf: &Heightfield,
    cam: &Camera,
    w: usize,
    style: &BillboardStyle,
    skip: &dyn Fn(usize) -> bool,
    offsets: &[(f32, f32)],
) -> Vec<Billboard<'a>> {
    let (f, r) = cam.basis();
    let focal = cam.focal(w);
    let mut placed = Vec::new();
    for (index, spr) in scene.sprites.iter().enumerate() {
        let hd = scene.hd.as_ref().and_then(|art| {
            art.sprites
                .get(index)
                .and_then(|p| p.as_ref())
                .map(|p| (p, art.k))
        });
        if skip(spr.slot) || spr.is_message() {
            continue;
        }
        let (image, hd) = if style.upright_player && spr.slot == PLAYER_SPRITE {
            let stood_up = spr.upright_player();
            // A texture pack's picture still lies on its side, so only use
            // it when nothing was turned.
            let turned = stood_up.pixels != spr.pixels || stood_up.w != spr.w;
            (Cow::Owned(stood_up), if turned { None } else { hd })
        } else {
            (Cow::Borrowed(spr), hd)
        };
        let (cx, cy) = image.center();
        // Between game ticks, ease from where the sprite was last tick.
        let (ox, oy) = offsets.get(index).copied().unwrap_or((0.0, 0.0));
        let (cx, cy) = (cx + ox, cy + oy);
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
        let scale = style.scale.min(style.max_height / image.h.max(1) as f32);
        let bw = image.w as f32 * scale;
        let bh = image.h as f32 * scale;
        let base = if hf.terrain_height(cx, wy) >= hf.dirt * 0.5 {
            hf.dirt
        } else {
            0.0
        };
        let sticks_out = image.slot == PLAYER_SPRITE || image.w > 16;
        let near = if style.beside_figures || (style.over_dirt && sticks_out && base == 0.0) {
            zf - figures::lead(hf, cam, zf)
        } else {
            zf
        };
        let px_per_unit = focal / zf;
        let left = w as f32 / 2.0 + (lat - bw / 2.0) * px_per_unit;
        placed.push(Billboard {
            left,
            right: left + bw * px_per_unit,
            top: cam.horizon + (cam.above(zf) - base - bh) * px_per_unit,
            bottom: cam.horizon + (cam.above(zf) - base) * px_per_unit,
            near,
            distance: zf,
            fog: fog_amount(cam, zf),
            image,
            hd,
        });
    }
    placed
}

/// Draws placed sprites, depth-tested against the terrain.
fn draw_billboards(
    placed: &[Billboard],
    out: &mut [u32],
    depth: &mut [f32],
    w: usize,
    h: usize,
    fog: u32,
) {
    for b in placed {
        let spr = &b.image;
        let (left, right, top, bottom) = (b.left, b.right, b.top, b.bottom);
        let x_start = left.max(0.0) as usize;
        let x_end = (right.min(w as f32)).max(0.0) as usize;
        let y_start = top.max(0.0) as usize;
        let y_end = (bottom.min(h as f32)).max(0.0) as usize;
        for y in y_start..y_end {
            let vf = (y as f32 + 0.5 - top) / (bottom - top);
            let v = (vf * spr.h as f32) as usize;
            if v >= spr.h {
                continue;
            }
            for x in x_start..x_end {
                let o = y * w + x;
                let d = x * h + y;
                if b.near >= depth[d] {
                    continue;
                }
                let uf = (x as f32 + 0.5 - left) / (right - left);
                let u = (uf * spr.w as f32) as usize;
                if u >= spr.w {
                    continue;
                }
                let original = spr.pixels[v * spr.w + u];
                let p = match b.hd {
                    // Packs leave eyes see-through too, so keep the filled ones.
                    Some(_) if original == EYE_BLACK => original,
                    Some((pixels, k)) => {
                        let (hw, hh) = (spr.w * k, spr.h * k);
                        let hu = ((uf * hw as f32) as usize).min(hw - 1);
                        let hv = ((vf * hh as f32) as usize).min(hh - 1);
                        pixels[hv * hw + hu]
                    }
                    None => original,
                };
                if p == 0 {
                    continue;
                }
                out[o] = mix_rgb(p & 0xFFFFFF, fog, b.fog);
                depth[d] = b.distance;
            }
        }
    }
}

/// One square of the pump hose on screen.
pub struct HoseDot {
    pub x: f32,
    pub y: f32,
    pub half: f32,
    pub distance: f32,
    pub rgb: u32,
}

/// Lays the pump hose along the ground from Dig Dug to its tip, for the
/// third-person view (the arcade's hose pictures are flat and point sideways).
fn hose_dots(scene: &Scene, cam: &Camera, w: usize) -> Vec<HoseDot> {
    let mut dots = Vec::new();
    let Some(pl) = scene.player.filter(|p| p.harpoon) else {
        return dots;
    };
    let reach = |s: &SpriteImage| {
        let (x, y) = s.center();
        (x - pl.cx).abs() + (y - pl.cy).abs()
    };
    let Some(tip) = scene
        .sprites
        .iter()
        .filter(|s| HOSE_SLOTS.contains(&s.slot) && reach(s) < 80.0)
        .max_by(|a, b| reach(a).total_cmp(&reach(b)))
    else {
        return dots;
    };
    let (tx, ty) = tip.center();
    let (f, r) = cam.basis();
    let focal = cam.focal(w);
    let steps = (reach(tip) * 6.0) as i32 + 1;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = pl.cx + (tx - pl.cx) * t - cam.x;
        let y = pl.cy + (ty - pl.cy) * t - FIELD_TOP as f32 - cam.y;
        let zf = x * f.0 + y * f.1;
        if zf < 1.5 {
            continue;
        }
        let size = if t > 0.94 { 2.6 } else { 1.3 };
        let px = focal / zf;
        let sx = w as f32 / 2.0 + (x * r.0 + y * r.1) * px;
        let sy = cam.horizon + (cam.above(zf) - 5.0) * px;
        dots.push(HoseDot {
            x: sx,
            y: sy,
            half: (size * px / 2.0).max(1.0),
            distance: zf,
            rgb: if t > 0.94 { 0xFF0000 } else { 0xDEDEDE },
        });
    }
    dots
}

fn draw_hose(dots: &[HoseDot], out: &mut [u32], depth: &[f32], w: usize, h: usize) {
    for d in dots {
        let span = |c: f32, end: usize| {
            (c - d.half).max(0.0) as usize..((c + d.half).max(0.0) as usize).min(end)
        };
        for yy in span(d.y, h) {
            for xx in span(d.x, w) {
                if d.distance < depth[xx * h + yy] {
                    out[yy * w + xx] = d.rgb;
                }
            }
        }
    }
}

/// A letter of a message written with tiles over the dirt. Blue is left out:
/// those are the tiles that draw the sky's edge.
fn is_message_tile(scene: &Scene, x: usize, y: usize) -> bool {
    let i = y * W + x;
    let rgb = scene.fg[i];
    (SKY_BOTTOM..FIELD_BOTTOM).contains(&y)
        && scene.bg_enabled
        && scene.cells[i] == Cell::Text
        && ((rgb >> 16) & 0xFF).max((rgb >> 8) & 0xFF) > 0x60
}

/// Something flat drawn over the finished 3D picture, in screen pixels. Both
/// the processor and the graphics card draw from the same list.
#[derive(Clone, Debug, PartialEq)]
pub enum Overlay {
    Fill { x: i32, y: i32, w: i32, h: i32, rgb: u32 },
    /// Darkens what is behind to `keep` of its brightness.
    Dim { x: i32, y: i32, w: i32, h: i32, keep: f32 },
    /// The whole arcade picture.
    Map { x: i32, y: i32, w: i32, h: i32 },
    /// Letters from arcade rows `row..row + rows`, over a darkened band.
    Strip { x: i32, y: i32, row: usize, rows: usize, scale: usize },
}

/// Lives row and below: plain black behind, so dark blue letters are kept.
pub fn strip_on_black(row: usize) -> bool {
    row >= FIELD_BOTTOM
}

/// Paints overlays on the processor.
pub fn paint_overlays(list: &[Overlay], out: &mut [u32], w: usize, h: usize, arcade: &[u32]) {
    for o in list {
        match *o {
            Overlay::Fill { x, y, w: rw, h: rh, rgb } => fill_rect(out, w, h, x, y, rw, rh, rgb),
            Overlay::Dim { x, y, w: rw, h: rh, keep } => {
                for yy in y.max(0)..(y + rh).min(h as i32) {
                    for xx in x.max(0)..(x + rw).min(w as i32) {
                        let p = &mut out[yy as usize * w + xx as usize];
                        *p = scale_rgb(*p, keep);
                    }
                }
            }
            Overlay::Map { x, y, w: rw, h: rh } => {
                for yy in y.max(0)..(y + rh).min(h as i32) {
                    for xx in x.max(0)..(x + rw).min(w as i32) {
                        let sx = (xx - x) as usize * W / rw as usize;
                        let sy = (yy - y) as usize * H / rh as usize;
                        out[yy as usize * w + xx as usize] = arcade[sy * W + sx] & 0xFFFFFF;
                    }
                }
            }
            Overlay::Strip { x, y, row, rows, scale } => {
                draw_hud_strip(out, w, h, arcade, row..row + rows, x as usize, y as usize, scale)
            }
        }
    }
}

/// Draws PLAYER 1, READY and GAME OVER near the top of the screen, clear of
/// Dig Dug, where they can be read whatever the camera shows. `tiles` adds messages written
/// with tiles.
fn message_overlays(scene: &Scene, tiles: bool, list: &mut Vec<Overlay>, w: usize, h: usize) {
    let mut dots: Vec<(i32, i32, u32)> = Vec::new();
    for s in scene.sprites.iter().filter(|s| s.is_message()) {
        for (i, p) in s.pixels.iter().enumerate().filter(|(_, p)| **p != 0) {
            let (dx, dy) = ((i % s.w) as i32, (i / s.w) as i32);
            dots.push((s.x + dx, s.y + dy, p & 0xFFFFFF));
        }
    }
    if tiles {
        for y in SKY_BOTTOM..FIELD_BOTTOM {
            for x in (0..W).filter(|x| is_message_tile(scene, *x, y)) {
                dots.push((x as i32, y as i32, scene.fg[y * W + x] & 0xFFFFFF));
            }
        }
    }
    let (Some(top), Some(bottom)) = (
        dots.iter().map(|d| d.1).min(),
        dots.iter().map(|d| d.1).max(),
    ) else {
        return;
    };
    let k = (h / 270).max(1) as i32;
    let x0 = (w as i32 - W as i32 * k) / 2;
    let y0 = h as i32 / 5 - (bottom + 1 - top) * k / 2;
    // Shadow first, then letters, so no shadow covers a letter.
    for shadow in [true, false] {
        let shift = if shadow { k } else { 0 };
        for &(x, y, rgb) in &dots {
            let rgb = if shadow { 0 } else { rgb };
            let (px, py) = (x0 + x * k + shift, y0 + (y - top) * k + shift);
            list.push(Overlay::Fill { x: px, y: py, w: k, h: k, rgb });
        }
    }
}

/// Copies arcade rows `rows` (score or lives/round text) to the screen at
/// a whole-number `scale`, over a darkened band so it reads on any scene.
#[allow(clippy::too_many_arguments)]
fn draw_hud_strip(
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
    // The lives row sits on plain black, so its dark blue can be kept.
    let on_black = strip_on_black(rows.start);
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
            let is_letter =
                r.max(g) > 0x60 || (b > 0xC0 && r > 0x40) || (on_black && b > 0x40);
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
fn pump_overlays(list: &mut Vec<Overlay>, w: usize, h: usize, firing: bool, frame: u32) {
    let mut fill = |x, y, w, h, rgb| list.push(Overlay::Fill { x, y, w, h, rgb });
    let k = h as f32 / 540.0;
    let s = |v: f32| (v * k) as i32;
    let cx = w as i32 / 2;
    let bob = if firing {
        ((frame / 3) % 2) as i32 * s(4.0)
    } else {
        0
    };
    let base_y = h as i32 - s(90.0) + bob;
    fill(cx - s(46.0),
        base_y + s(30.0),
        s(92.0),
        s(70.0),
        0x3060D0,
    ); // sleeve
    fill(cx - s(30.0), base_y, s(60.0), s(46.0), 0xC8C8D0); // pump body
    fill(cx - s(30.0), base_y, s(60.0), s(6.0), 0xF0F0F8);
    let nozzle_top = base_y - s(26.0);
    fill(cx - s(6.0),
        nozzle_top,
        s(12.0),
        s(28.0),
        0x909098,
    );
    if firing {
        let line_top = h as i32 / 2 + s(10.0);
        fill(cx - s(2.0),
            line_top,
            s(4.0).max(2),
            nozzle_top - line_top,
            0xF8F0A0,
        );
    }
    // Aim mark.
    let t = s(2.0).max(2);
    fill(cx - t / 2,
        h as i32 / 2 - s(6.0),
        t,
        s(12.0),
        0xFFFFFF,
    );
    fill(cx - s(6.0),
        h as i32 / 2 - t / 2,
        s(12.0),
        t,
        0xFFFFFF,
    );
}

// ------------------------------------------------------------ fps counter

/// 3x5 pixel glyphs for the frame-rate counter.
fn glyph(c: char) -> [u8; 5] {
    match c {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 3, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 1, 2, 2],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        'F' => [7, 4, 6, 4, 4],
        'P' => [7, 5, 7, 4, 4],
        'S' => [7, 4, 7, 1, 7],
        'T' => [7, 2, 2, 2, 2],
        '.' => [0, 0, 0, 0, 2],
        '/' => [1, 1, 2, 4, 4],
        _ => [0; 5],
    }
}

/// Short text such as "240 FPS" with a dark box behind it.
pub fn counter_overlays(
    list: &mut Vec<Overlay>,
    text: &str,
    x0: usize,
    y0: usize,
    scale: usize,
    rgb: u32,
) {
    let (x0, y0, k) = (x0 as i32, y0 as i32, scale.max(1) as i32);
    let cols = text.chars().count() as i32 * 4 + 1;
    list.push(Overlay::Dim { x: x0, y: y0, w: cols * k, h: 7 * k, keep: 0.25 });
    for (i, c) in text.chars().enumerate() {
        for (row, bits) in glyph(c).iter().enumerate() {
            for col in (0..3).filter(|col| bits & (4 >> col) != 0) {
                let x = x0 + (1 + i as i32 * 4 + col) * k;
                let y = y0 + (1 + row as i32) * k;
                list.push(Overlay::Fill { x, y, w: k, h: k, rgb });
            }
        }
    }
}

/// Draws `counter_overlays` straight onto a picture.
#[allow(clippy::too_many_arguments)]
pub fn draw_counter(
    out: &mut [u32],
    w: usize,
    h: usize,
    text: &str,
    x0: usize,
    y0: usize,
    scale: usize,
    color: u32,
) {
    let mut list = Vec::new();
    counter_overlays(&mut list, text, x0, y0, scale, color);
    paint_overlays(&list, out, w, h, &[]);
}

// ----------------------------------------------------------- between ticks

/// Where the player and sprites were on the previous game tick, so the 3D
/// views can draw frames between ticks.
#[derive(Clone, Debug, Default)]
pub struct Motion {
    player: Option<(f32, f32)>,
    sprites: Vec<(usize, f32, f32)>,
}

/// Further than this between two ticks is a jump (new round, a sprite slot
/// reused), not movement, so it is not eased.
const MAX_EASE: f32 = 8.0;

impl Motion {
    pub fn of(scene: &Scene) -> Self {
        Self {
            player: scene.player.map(|p| (p.cx, p.cy)),
            sprites: scene
                .sprites
                .iter()
                .map(|s| {
                    let (x, y) = s.center();
                    (s.slot, x, y)
                })
                .collect(),
        }
    }
}

fn lerp_point(from: (f32, f32), to: (f32, f32), alpha: f32) -> (f32, f32) {
    if (to.0 - from.0).abs() + (to.1 - from.1).abs() > MAX_EASE {
        return to;
    }
    (
        from.0 + (to.0 - from.0) * alpha,
        from.1 + (to.1 - from.1) * alpha,
    )
}

/// Dig Dug's place on the field with his walk evened out. The arcade moves him
/// two pixels every three or four ticks, which shows as a shake when a camera
/// glides along beside him. Eased twice, it becomes a steady walk about two
/// pixels behind. Only for drawing: the game never sees it.
#[derive(Clone, Copy, Debug)]
struct Steady {
    half: (f32, f32),
    at: (f32, f32),
}

impl Steady {
    fn follow(was: Option<Self>, to: (f32, f32), dt: f32) -> Self {
        let near = |s: &Self| (s.at.0 - to.0).abs() + (s.at.1 - to.1).abs() <= MAX_EASE * 2.0;
        let Some(s) = was.filter(near) else {
            return Self { half: to, at: to };
        };
        let rate = rate_for_frame(0.35, dt);
        let ease = |a: (f32, f32), b: (f32, f32)| (a.0 + (b.0 - a.0) * rate, a.1 + (b.1 - a.1) * rate);
        let half = ease(s.half, to);
        Self { half, at: ease(s.at, half) }
    }
}

/// A per-tick easing rate turned into the rate for a frame of `dt` seconds,
/// so smoothing looks the same at any frame rate.
fn rate_for_frame(rate_per_tick: f32, dt: f32) -> f32 {
    1.0 - (1.0 - rate_per_tick).powf((dt * 60.0).max(0.0))
}

/// How a character stands, kept from frame to frame.
struct Stance {
    slot: usize,
    at: (f32, f32),
    yaw: f32,
    /// The way it is turning to.
    heading: f32,
    base: f32,
    /// Seconds since it last moved.
    still: f32,
}

// ------------------------------------------------------------- view state

/// Sprite slots of Fygar's fire.
const FIRE_SLOTS: std::ops::RangeInclusive<usize> = 18..=28;

/// Default largest 3D frame; bigger windows stretch it. `set_max_size`
/// raises it (for example to 3840x2160 with `--3d-4k`).
pub const MAX_3D_W: usize = 1920;
pub const MAX_3D_H: usize = 1080;

/// Everything the new modes keep between frames.
pub struct ModeRenderer {
    pub mode: ViewMode,
    pub voxel_camera: VoxelCamera,
    pub orbit_yaw: f32,
    pub show_map: bool,
    /// Score, lives and map; off where there is no arcade picture.
    pub show_hud: bool,
    /// The game fills the screen, so the classic view needs no frame or keys
    /// on an upright one.
    pub fullscreen: bool,
    pub relative_controls: bool,
    /// See `RelativeControls::view`.
    pub keep_view: Option<u8>,
    hf: Heightfield,
    depth: Vec<f32>,
    scratch: Vec<u32>,
    size: (usize, usize),
    max_size: (usize, usize),
    smooth_pos: Option<(f32, f32)>,
    smooth_yaw: f32,
    follow_zoom: Zoom,
    chase_zoom: Zoom,
    /// Counts game ticks' worth of time, for the pump's bobbing.
    clock: f32,
    /// Seconds since the last drawn frame (for frame-rate independent easing).
    frame_dt: f32,
    /// The player as drawn this frame, eased between ticks.
    eased_player: Option<PlayerView>,
    /// Evens out his walk for the cameras that follow him.
    steady: Option<Steady>,
    /// The overview's terrain only changes on game ticks and while orbiting,
    /// so frames in between reuse it and redraw just the characters.
    terrain_cache: Option<TerrainCache>,
    /// Draw characters and rocks as solid voxel figures (V), or as their
    /// flat pictures.
    pub voxel_figures: bool,
    /// Finer dirt and rocks, soft shadows and glow (N), or the plain cubes.
    pub detailed: bool,
    /// How much the 3D world curves down into the distance: 0 is flat.
    pub curve: u32,
    /// Pixels at the left, top, right and bottom that a phone's notch or
    /// corners may cover; the score and map keep out of them.
    pub insets: [usize; 4],
    figures: Figures,
    /// How each character stands, by sprite slot.
    stances: Vec<Stance>,
    /// The scene update and mode the terrain was last built for.
    built: Option<(u64, ViewMode)>,
    crumbs: Crumbs,
}

/// Everything one 3D frame shows, for either renderer. Overlays go on top.
pub struct Plan<'a> {
    pub width: usize,
    pub height: usize,
    pub cam: Camera,
    pub backdrop: Backdrop,
    pub fog: u32,
    pub hose: Vec<HoseDot>,
    pub sprites: Vec<Billboard<'a>>,
    /// Solid voxel figures.
    pub figures: Vec<Figure>,
    /// Shadows and glows on the ground; does nothing to plain dirt.
    pub lights: Lights,
    pub overlays: Vec<Overlay>,
    /// The terrain was rebuilt since the last frame.
    pub terrain_changed: bool,
}

struct TerrainCache {
    key: (u64, u32, u32, usize, usize),
    colour: Vec<u32>,
    depth: Vec<f32>,
}

impl ModeRenderer {
    pub fn new(mode: ViewMode) -> Self {
        crate::figure_files::prepare();
        Self {
            mode,
            voxel_camera: VoxelCamera::Overview,
            orbit_yaw: 0.0,
            show_map: true,
            show_hud: true,
            fullscreen: false,
            relative_controls: true,
            keep_view: None,
            hf: Heightfield::new(),
            depth: Vec::new(),
            scratch: Vec::new(),
            max_size: (MAX_3D_W, MAX_3D_H),
            size: (VIEW3D_W, VIEW3D_H),
            smooth_pos: None,
            smooth_yaw: 0.0,
            follow_zoom: Zoom::new(),
            chase_zoom: Zoom::new(),
            clock: 0.0,
            frame_dt: 1.0 / 60.0,
            eased_player: None,
            steady: None,
            terrain_cache: None,
            voxel_figures: true,
            insets: [0; 4],
            figures: Figures::default(),
            stances: Vec::new(),
            built: None,
            detailed: false,
            curve: 0,
            crumbs: Crumbs::default(),
        }
    }

    /// Zooms out (`factor` above 1) or in (below 1). Each view keeps its own
    /// level. Zooming in from the whole-field camera changes to the follow
    /// camera, starting far away. Returns true if the camera changed.
    pub fn zoom_by(&mut self, factor: f32) -> bool {
        let zoom = match (self.mode, self.voxel_camera) {
            (ViewMode::ThirdPerson, _) => &mut self.chase_zoom,
            (ViewMode::Voxel, VoxelCamera::Follow) => &mut self.follow_zoom,
            (ViewMode::Voxel, VoxelCamera::Overview) if factor < 1.0 => {
                self.voxel_camera = VoxelCamera::Follow;
                self.follow_zoom.set(Zoom::MAX);
                self.follow_zoom.target *= factor;
                return true;
            }
            _ => return false,
        };
        zoom.target = (zoom.target * factor).clamp(Zoom::MIN, Zoom::MAX);
        false
    }

    /// Sets the follow and third-person zoom at once, without easing.
    pub fn set_zoom(&mut self, level: f32) {
        self.follow_zoom.set(level);
        self.chase_zoom.set(level);
    }

    /// Eases the follow and third-person zoom toward these levels.
    pub fn aim_zoom(&mut self, follow: f32, chase: f32) {
        self.follow_zoom.target = follow.clamp(Zoom::MIN, Zoom::MAX);
        self.chase_zoom.target = chase.clamp(Zoom::MIN, Zoom::MAX);
    }

    /// The follow and third-person zoom levels being eased toward.
    pub fn zoom_aims(&self) -> (f32, f32) {
        (self.follow_zoom.target, self.chase_zoom.target)
    }

    /// Largest frame the 3D views draw; bigger windows are stretched.
    pub fn set_max_size(&mut self, width: usize, height: usize) {
        self.max_size = (width.max(320), height.max(180));
    }

    /// Draw the 3D views at the window's size (capped at the max size).
    pub fn set_output_size(&mut self, width: usize, height: usize) {
        let (mut w, mut h) = (width.max(320), height.max(180));
        let (mw, mh) = self.max_size;
        if w > mw || h > mh {
            let k = (mw as f32 / w as f32).min(mh as f32 / h as f32);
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
            ViewMode::Voxel | ViewMode::FirstPerson | ViewMode::ThirdPerson => self.size,
        }
    }

    /// Smoothed player position; the flag is true when the camera jumped
    /// (first frame, new round, or a teleport) instead of easing.
    fn track_player(&mut self, rate: f32) -> ((f32, f32), bool) {
        let rate = rate_for_frame(rate, self.frame_dt);
        let target = match (self.eased_player, self.smooth_pos) {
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

    /// Score, lives and map.
    fn hud_overlays(&self, list: &mut Vec<Overlay>, w: usize, h: usize) {
        let [left, top, right, bottom] = self.insets;
        // Some arcade cabinets have an upright screen. There the score must
        // fit the width, and the map goes below it.
        let upright = is_upright(w, h);
        let k = if upright { upright::score_scale(w).min((h / 360).max(1)) } else { (h / 360).max(1) };
        // Score along the top, lives and round along the bottom-left.
        let bottom_y = h.saturating_sub(FIELD_TOP * k + 8 + bottom) as i32;
        for (y, row) in [(8 + top as i32, 0), (bottom_y, H - FIELD_TOP)] {
            let mut x = 8 + left as i32;
            if upright {
                // In the middle, with its dark band going right across.
                let strip = (W * k) as i32;
                x = (w as i32 - strip) / 2;
                for (x, w) in [(0, x), (x + strip, w as i32 - x - strip)] {
                    list.push(Overlay::Dim { x, y, w, h: (FIELD_TOP * k) as i32, keep: 0.45 });
                }
            }
            list.push(Overlay::Strip { x, y, row, rows: FIELD_TOP, scale: k });
        }
        // An upright screen shows the whole field large enough without it.
        let whole_field = self.mode == ViewMode::Voxel && self.voxel_camera == VoxelCamera::Overview;
        if self.show_map && !(upright && whole_field) {
            let ih = if upright { w / 4 * H / W } else { h * 193 / 540 };
            let iw = ih * W / H;
            let below = if upright { FIELD_TOP * k + 8 } else { 0 };
            let (x, y) = (w.saturating_sub(iw + 10 + right) as i32, (8 + top + below) as i32);
            let (iw, ih) = (iw as i32, ih as i32);
            list.push(Overlay::Fill { x, y, w: iw + 2, h: ih + 2, rgb: 0x606070 });
            list.push(Overlay::Map { x: x + 1, y: y + 1, w: iw, h: ih });
        }
    }

    /// How the stick is read in this view.
    pub fn steering(&self) -> Steering {
        match self.mode {
            ViewMode::FirstPerson => Steering::Eyes,
            ViewMode::ThirdPerson if self.relative_controls => Steering::Behind,
            _ => Steering::Screen,
        }
    }

    /// Eases the camera's heading toward the way Dig Dug faces, or the way
    /// it should look instead.
    fn track_yaw(&mut self, scene: &Scene, jumped: bool, rate: f32) -> f32 {
        let target = match self.steering() {
            // Up the arcade screen, so that rocks fall down this one.
            Steering::Screen => 0.0,
            Steering::Behind if self.keep_view.is_some() => yaw_for_facing(self.keep_view.unwrap_or(0)),
            _ => scene.player.map_or(self.smooth_yaw, |pl| yaw_for_facing(pl.facing)),
        };
        self.smooth_yaw = if jumped {
            target
        } else {
            approach_angle(self.smooth_yaw, target, rate_for_frame(rate, self.frame_dt))
        };
        self.smooth_yaw
    }

    /// Draws the current mode into `out`, which must hold `frame_size()`
    /// pixels. Returns the frame's width and height. `arcade` is the
    /// composited classic frame (used as-is, for the map and the HUD).
    pub fn render(&mut self, scene: &Scene, arcade: &[u32], out: &mut [u32]) -> (usize, usize) {
        self.render_between(scene, None, 1.0, 1.0 / 60.0, arcade, out)
    }

    /// Moves the camera and works out everything one 3D frame shows.
    /// `frame_dt` is the time since the last drawn frame. With `reuse`, the
    /// terrain is only rebuilt after `scene` was updated.
    fn plan<'a>(
        &mut self,
        scene: &'a Scene,
        prev: Option<&Motion>,
        alpha: f32,
        frame_dt: f32,
        reuse: bool,
    ) -> Plan<'a> {
        self.frame_dt = frame_dt.clamp(0.0, 0.25);
        self.clock = (self.clock + self.frame_dt * 60.0) % 6000.0;
        let alpha = alpha.clamp(0.0, 1.0);
        // Sprite offsets from this tick's position back toward last tick's.
        let mut offsets: Vec<(f32, f32)> = match prev {
            Some(m) => scene
                .sprites
                .iter()
                .map(|s| {
                    let now = s.center();
                    m.sprites
                        .iter()
                        .find(|(slot, _, _)| *slot == s.slot)
                        .map(|&(_, x, y)| {
                            let at = lerp_point((x, y), now, alpha);
                            (at.0 - now.0, at.1 - now.1)
                        })
                        .unwrap_or((0.0, 0.0))
                })
                .collect(),
            None => Vec::new(),
        };
        // The player for the camera, eased between ticks.
        let mut eased_player = scene.player.map(|mut p| {
            if let Some(from) = prev.and_then(|m| m.player) {
                let (x, y) = lerp_point(from, (p.cx, p.cy), alpha);
                p.cx = x;
                p.cy = y;
            }
            p
        });
        let (w, h) = self.size;
        let mode = self.mode;
        let followed = mode == ViewMode::ThirdPerson
            || (mode == ViewMode::Voxel && self.voxel_camera == VoxelCamera::Follow);
        self.steady = eased_player
            .filter(|_| followed)
            .map(|p| Steady::follow(self.steady, (p.cx, p.cy), self.frame_dt));
        if let (Some(p), Some(steady)) = (eased_player.as_mut(), self.steady) {
            // His picture and shadow move along with him.
            let by = (steady.at.0 - p.cx, steady.at.1 - p.cy);
            (p.cx, p.cy) = steady.at;
            offsets.resize(scene.sprites.len(), (0.0, 0.0));
            for (offset, sprite) in offsets.iter_mut().zip(&scene.sprites) {
                if sprite.slot == PLAYER_SPRITE {
                    *offset = (offset.0 + by.0, offset.1 + by.1);
                }
            }
        }
        self.eased_player = eased_player;
        // The title screens keep their big letters as part of the 3D ground.
        let on_screen_text = scene.bg_enabled && (scene.in_game || mode != ViewMode::Voxel);
        self.hf.hide_text = on_screen_text;
        self.hf.curved = self.curve > 0;
        let first_person = mode == ViewMode::FirstPerson;
        let chase = mode == ViewMode::ThirdPerson;
        let built = Some((scene.generation, mode));
        if self.detailed != self.hf.detail.is_some() {
            self.hf.detail = self.detailed.then(Box::default);
            self.crumbs = Crumbs::default();
            (self.built, self.terrain_cache) = (None, None);
        }
        let terrain_changed = !reuse || self.built != built;
        if terrain_changed {
            // Rocks fall between ticks too, but in the voxel views they are
            // part of the terrain, so they move once per tick.
            let dirt = if first_person { DIRT_HEIGHT } else { VOXEL_DIRT_HEIGHT };
            self.hf.solid_rocks = self.voxel_figures;
            self.hf.build(scene, !first_person, dirt);
            if let (true, Some(pl)) = (first_person, scene.player) {
                let wy = pl.cy - FIELD_TOP as f32;
                self.hf.clear_around(pl.cx, wy, 7.0);
                self.hf.cut_ahead(pl.cx, wy, yaw_for_facing(pl.facing));
            }
            self.hf.refine();
            if self.detailed {
                self.crumbs.notice(scene, &self.hf);
            }
            self.built = built;
        }
        let (cam, backdrop, fog, style);
        if first_person {
            let (p, jumped) = self.track_player(0.4);
            cam = Camera {
                x: p.0,
                y: p.1,
                z: EYE_HEIGHT,
                yaw: self.track_yaw(scene, jumped, 0.22),
                horizon: h as f32 / 2.0,
                fov: 1.35,
                far: 170.0,
                fog_start: 10.0,
                bend: 0.0,
                bend_from: 0.0,
            }
            .curved(self.curve, 8.0, 90.0);
            let on_surface = p.1 + (FIELD_TOP as f32) < SKY_BOTTOM as f32;
            (backdrop, fog) = if on_surface || !scene.bg_enabled {
                (Backdrop::Sky, 0x5070A0)
            } else {
                (Backdrop::Cave, 0x0C0806)
            };
            style = BillboardStyle {
                scale: BILLBOARD_SCALE,
                max_height: 13.0,
                over_dirt: false,
                beside_figures: false,
                upright_player: false,
            };
        } else {
            cam = 'cam: { match self.voxel_camera {
                _ if chase => {
                    let (p, jumped) = self.track_player(0.25);
                    let yaw = self.track_yaw(scene, jumped, 0.12);
                    let zoom = self.chase_zoom.step(self.frame_dt);
                    // Look a little ahead of him, and from higher up as
                    // the camera pulls away.
                    let fixed = self.steering() == Steering::Screen;
                    // A camera that never turns has to show all sides of him.
                    let (ahead, rise) = if fixed { (3.0 * zoom, 1.6) } else { (14.0 * zoom, 1.0) };
                    let target = (p.0 + yaw.sin() * ahead, p.1 - yaw.cos() * ahead);
                    if is_upright(w, h) {
                        let away = (94.0 * zoom, 80.0 * zoom.powf(1.2) * rise);
                        break 'cam upright::behind(target, yaw, away, 1.0, w, h).curved(self.curve, away.0, away.0);
                    }
                    let (dist, height) = (94.0 * zoom, 46.0 * zoom.powf(1.2) * rise);
                    Camera::looking_at(target, yaw, dist, height, 1.1, w, h).curved(self.curve, dist, dist)
                }
                VoxelCamera::Overview => {
                    self.smooth_pos = None;
                    if is_upright(w, h) {
                        break 'cam upright::overview(self.orbit_yaw, w, h).curved(self.curve, 900.0, 285.0);
                    }
                    let target = (W as f32 / 2.0, FIELD_ROWS as f32 * 0.62);
                    // From the near edge of the field, so all of it curves.
                    Camera::looking_at(target, self.orbit_yaw, 520.0, 420.0, 0.72, w, h).curved(self.curve, 410.0, 285.0)
                }
                VoxelCamera::Follow => {
                    let (p, _) = self.track_player(0.25);
                    let zoom = self.follow_zoom.step(self.frame_dt);
                    // Drift toward the middle of the field when far out,
                    // so the view isn't half empty near the edges.
                    let t = ((zoom - 1.0) / (Zoom::MAX - 1.0)).clamp(0.0, 1.0) * 0.8;
                    let mid = (W as f32 / 2.0, FIELD_ROWS as f32 * 0.55);
                    let target = (p.0 + (mid.0 - p.0) * t, p.1 + (mid.1 - p.1) * t);
                    if is_upright(w, h) {
                        let zoom = upright::follow_zoom(zoom);
                        let away = (150.0 * zoom, 170.0 * zoom);
                        break 'cam upright::behind(target, self.orbit_yaw, away, 0.85, w, h).curved(self.curve, away.0, away.0);
                    }
                    let (dist, height) = (120.0 * zoom, 95.0 * zoom);
                    Camera::looking_at(target, self.orbit_yaw, dist, height, 1.0, w, h).curved(self.curve, dist, dist)
                }
            } };
            (backdrop, fog) = (Backdrop::Sky, 0x90B0D8);
            // Characters stand up as cut-outs; rocks stay as raised blocks.
            style = BillboardStyle {
                scale: 1.0,
                max_height: 22.0,
                over_dirt: true,
                beside_figures: self.voxel_figures,
                upright_player: chase,
            };
        }
        let (mut solid, drawn) = if self.voxel_figures {
            self.stand_figures(scene, prev, &cam, &style, &offsets)
        } else {
            (Vec::new(), Vec::new())
        };
        // In first person the pump line replaces the arcade's flat hose.
        // Everything else ahead, above all Fygar's fire, must stay visible.
        let skip = |slot: usize| match mode {
            _ if drawn.contains(&slot) => true,
            ViewMode::FirstPerson => slot == PLAYER_SPRITE || HOSE_SLOTS.contains(&slot),
            ViewMode::ThirdPerson => ROCK_SLOTS.contains(&slot) || HOSE_SLOTS.contains(&slot),
            _ => ROCK_SLOTS.contains(&slot),
        };
        let sprites = place_billboards(scene, &self.hf, &cam, w, &style, &skip, &offsets);
        let mut lights = Lights::default();
        if let Some(detail) = &self.hf.detail {
            lights = self.lights(scene, &offsets);
            for figure in &mut solid {
                figure.tint = lights.on_figure([figure.at[0], figure.at[1], figure.at[2] + 5.0]);
            }
            solid.push(Figure::loose(0, detail.roots.clone()));
            self.crumbs.step(self.frame_dt, &self.hf);
            if !self.crumbs.is_empty() {
                let faces = self.crumbs.faces(&cam, fog);
                solid.push(Figure::loose(1, std::sync::Arc::new(Model { faces })));
            }
        }
        let mut overlays = Vec::new();
        if first_person {
            let firing = scene.player.is_some_and(|pl| pl.harpoon);
            pump_overlays(&mut overlays, w, h, firing, self.clock as u32);
        }
        message_overlays(scene, on_screen_text, &mut overlays, w, h);
        if self.show_hud {
            self.hud_overlays(&mut overlays, w, h);
        }
        Plan {
            width: w,
            height: h,
            hose: if chase { hose_dots(scene, &cam, w) } else { Vec::new() },
            cam,
            backdrop,
            fog,
            sprites,
            figures: solid,
            lights,
            overlays,
            terrain_changed,
        }
    }

    /// The shadows of the characters and rocks, the light Dig Dug carries,
    /// and the glow of fire.
    fn lights(&self, scene: &Scene, offsets: &[(f32, f32)]) -> Lights {
        let first_person = self.mode == ViewMode::FirstPerson;
        let mut lights = Lights { ambient: if first_person { 0.66 } else { 1.0 }, ..Lights::default() };
        let mut fire: Vec<(f32, f32)> = Vec::new();
        for (i, s) in scene.sprites.iter().enumerate() {
            let (ox, oy) = offsets.get(i).copied().unwrap_or((0.0, 0.0));
            let (cx, cy) = s.center();
            let (x, y) = (cx + ox, cy + oy - FIELD_TOP as f32);
            if !(0.0..FIELD_ROWS as f32).contains(&y) || !scene.bg_enabled {
                continue;
            }
            if FIRE_SLOTS.contains(&s.slot) && (0x2C..=0x31).contains(&s.code) {
                fire.push((x, y));
            }
            let (player, rock) = (s.slot == PLAYER_SPRITE, figures::is_rock(s));
            // Eyes in the dirt throw no shadow.
            let enemy = ENEMY_SLOTS.contains(&s.slot) && !(0x28..=0x2B).contains(&s.code);
            if !(rock || enemy || (player && !first_person)) || lights.shades.len() >= crate::light::MAX_SHADES {
                continue;
            }
            let stance = self.stances.iter().find(|t| t.slot == s.slot).filter(|_| self.voxel_figures);
            let base = stance.map_or_else(|| self.hf.terrain_height(x, y), |t| t.base);
            let scale = if first_person { BILLBOARD_SCALE } else { 1.0 };
            let (wide, tall) = (s.w.max(12) as f32 * scale, s.h as f32 * scale);
            let (radius, reach, strength) = match s.code {
                0x75 if rock => (8.5, 1.0, 0.35),
                _ if rock => (9.5, 9.0, 0.62),
                _ => (wide * 0.52, tall * 0.40, 0.58),
            };
            lights.shades.push(Shade { at: [x, y, base], throw: [0.86 * reach, 0.5 * reach], radius, strength });
        }
        if let Some(p) = self.eased_player.filter(|_| scene.bg_enabled) {
            let at = [p.cx, p.cy - FIELD_TOP as f32, if first_person { 7.0 } else { 4.0 }];
            // Fades away on the surface, where there is daylight.
            let deep = ((p.cy - SKY_BOTTOM as f32) / 24.0).clamp(0.0, 1.0);
            let (radius, k) = if first_person { (64.0, 0.50) } else { (34.0, 0.85) };
            lights.glows.push(Glow { at, radius, rgb: [k * deep, 0.82 * k * deep, 0.56 * k * deep], over: 0.0 });
        }
        if !fire.is_empty() {
            let n = fire.len() as f32;
            let (x, y) = fire.iter().fold((0.0, 0.0), |a, f| (a.0 + f.0 / n, a.1 + f.1 / n));
            let flicker = 1.0 + 0.12 * (self.clock * 0.9).sin() + 0.08 * (self.clock * 2.3).sin();
            let rgb = [1.7, 0.78, 0.22].map(|v| v * flicker);
            lights.glows.push(Glow { at: [x, y, 5.0], radius: 26.0 + 6.0 * n, rgb, over: 0.25 });
        }
        lights
    }

    /// Stands every character with a figure in the scene, turned the way it
    /// is going. Also returns their sprite slots.
    fn stand_figures(
        &mut self,
        scene: &Scene,
        prev: Option<&Motion>,
        cam: &Camera,
        style: &BillboardStyle,
        offsets: &[(f32, f32)],
    ) -> (Vec<Figure>, Vec<usize>) {
        let first_person = self.mode == ViewMode::FirstPerson;
        self.stances.retain(|t| scene.sprites.iter().any(|s| s.slot == t.slot));
        let (mut solid, mut drawn) = (Vec::new(), Vec::new());
        for (i, sprite) in scene.sprites.iter().enumerate() {
            let player = sprite.slot == PLAYER_SPRITE;
            if figures::Pose::of_sprite(sprite, 0.0, false).is_none() || (player && first_person) {
                continue;
            }
            let now = sprite.center();
            let (ox, oy) = offsets.get(i).copied().unwrap_or((0.0, 0.0));
            let mut at = (now.0 + ox, now.1 + oy);
            let ground = if self.hf.terrain_height(at.0, at.1 - FIELD_TOP as f32) >= self.hf.dirt * 0.5 {
                self.hf.dirt
            } else {
                0.0
            };
            let side = if sprite.flip_x { yaw_for_facing(6) } else { yaw_for_facing(2) };
            let known = self.stances.iter().position(|t| t.slot == sprite.slot);
            let t = known.unwrap_or_else(|| {
                self.stances.push(Stance { slot: sprite.slot, at: now, yaw: side, heading: side, base: ground, still: 1.0 });
                self.stances.len() - 1
            });
            let t = &mut self.stances[t];
            if (t.at.0 - now.0).abs() + (t.at.1 - now.1).abs() > MAX_EASE * 2.0 {
                (t.yaw, t.heading, t.base, t.still) = (side, side, ground, 1.0);
            }
            t.at = now;
            // Face the way it moves; standing still, the way its picture does.
            t.still += self.frame_dt;
            let was = prev.and_then(|m| m.sprites.iter().find(|p| p.0 == sprite.slot));
            if let Some(&(_, x, y)) = was {
                let (dx, dy) = (now.0 - x, now.1 - y);
                // Pictures differ in size by a pixel or so, which shifts
                // their middle; only a move along one axis is a step.
                if (dx == 0.0) != (dy == 0.0) && dx.abs() + dy.abs() >= 1.0 && dx.abs() + dy.abs() <= MAX_EASE {
                    (t.heading, t.still) = (dx.atan2(-dy), 0.0);
                }
            }
            if t.still > 0.3 {
                t.heading = side;
            }
            if let (true, Some(pl)) = (player, scene.player) {
                t.heading = yaw_for_facing(pl.facing);
                at = self.eased_player.map_or(at, |p| (p.cx, p.cy));
            }
            t.yaw = approach_angle(t.yaw, t.heading, rate_for_frame(0.3, self.frame_dt));
            // Dig Dug always stands in dug space.
            let ground = if player { 0.0 } else { ground };
            t.base += (ground - t.base) * rate_for_frame(0.25, self.frame_dt);
            let stand = Stand {
                at,
                yaw: t.yaw,
                base: t.base,
                scale: style.scale.min(style.max_height / sprite.h.max(1) as f32),
                over_dirt: style.over_dirt,
            };
            drawn.push(sprite.slot);
            solid.extend(figures::place(&mut self.figures, &self.hf, cam, sprite, stand));
        }
        (solid, drawn)
    }

    /// The next 3D frame for the graphics card: the terrain and what to draw
    /// on it. The current mode must be a 3D one.
    pub fn plan_for_gpu<'a>(
        &mut self,
        scene: &'a Scene,
        prev: Option<&Motion>,
        alpha: f32,
        frame_dt: f32,
    ) -> (&Heightfield, Plan<'a>) {
        let plan = self.plan(scene, prev, alpha, frame_dt, true);
        (&self.hf, plan)
    }

    /// Like `render`, for a frame drawn `alpha` (0 to 1) of the way from the
    /// previous tick (`prev`) to the scene's tick, `frame_dt` seconds after
    /// the last drawn frame. The 3D views ease the player, camera and
    /// characters between the two ticks; the 2D views show the tick as is.
    pub fn render_between(
        &mut self,
        scene: &Scene,
        prev: Option<&Motion>,
        alpha: f32,
        frame_dt: f32,
        arcade: &[u32],
        out: &mut [u32],
    ) -> (usize, usize) {
        let (w, h) = self.frame_size();
        match self.mode {
            ViewMode::Classic => {
                for (o, a) in out[..W * H].iter_mut().zip(arcade) {
                    *o = a & 0xFFFFFF;
                }
                return (w, h);
            }
            ViewMode::Widescreen => {
                render_widescreen(scene, arcade, out);
                return (w, h);
            }
            _ => {}
        }
        let plan = self.plan(scene, prev, alpha, frame_dt, false);
        if self.depth.len() < w * h {
            self.depth.resize(w * h, f32::INFINITY);
        }
        // Keyed on the terrain itself, not the tick: walking through dug
        // tunnels leaves it unchanged, so most whole-field frames reuse it.
        let still = self.mode == ViewMode::Voxel && self.voxel_camera == VoxelCamera::Overview;
        let key = (self.hf.fingerprint(), self.orbit_yaw.to_bits(), self.curve, w, h);
        match self.terrain_cache.as_ref().filter(|c| still && c.key == key) {
            Some(c) => {
                out[..w * h].copy_from_slice(&c.colour);
                self.depth[..w * h].copy_from_slice(&c.depth);
            }
            None => {
                render_heightfield(
                    &self.hf,
                    &plan.cam,
                    out,
                    &mut self.scratch,
                    &mut self.depth,
                    w,
                    h,
                    plan.backdrop,
                    plan.fog,
                );
                if still {
                    self.terrain_cache = Some(TerrainCache {
                        key,
                        colour: out[..w * h].to_vec(),
                        depth: self.depth[..w * h].to_vec(),
                    });
                }
            }
        }
        if self.hf.detail.is_some() {
            plan.lights.paint(&plan.cam, self.hf.dirt, out, &self.depth, w, h);
        }
        draw_hose(&plan.hose, out, &self.depth, w, h);
        figures::draw(&plan.figures, &plan.cam, out, &mut self.depth, w, h, plan.fog);
        draw_billboards(&plan.sprites, out, &mut self.depth, w, h, plan.fog);
        paint_overlays(&plan.overlays, out, w, h, arcade);
        (w, h)
    }
}

// ------------------------------------------------------- relative controls

/// A turn the player asked for and the way it leads.
#[derive(Clone, Copy)]
struct Turn {
    /// Quarter turns to the right: 0 on, 1 right, 2 back, 3 left.
    steps: u8,
    from: u8,
    to: u8,
    /// Ticks since the key was let go.
    age: u32,
}

/// Turns "on / back / left / right", as seen from the camera, into the
/// arcade's four screen directions. Runs once per tick.
///
/// A push is read once, when it is made: Dig Dug turns that way and walks on
/// for as long as it is held, while the camera swings behind him. The game
/// turns only at grid lines, which can be half a second apart, so a turn is
/// remembered after its key is let go and made at the next line.
///
/// In third person, back walks him toward the camera, which stays where it
/// is until the key is let go. `view` is the way it looks meanwhile.
#[derive(Default)]
pub struct RelativeControls {
    turn: Option<Turn>,
    prev: [bool; 4],
    view: Option<u8>,
}

/// Longest wait for a grid line after the key is let go; digging from one to
/// the next takes about 33 ticks.
const TURN_WAIT: u32 = 45;

pub fn input_for_facing(facing: u8) -> u8 {
    match facing & 0x07 {
        2 => INPUT_RIGHT,
        4 => INPUT_DOWN,
        6 => INPUT_LEFT,
        _ => INPUT_UP,
    }
}

impl RelativeControls {
    /// The cabinet's joystick for one tick. `held` is up, down, left, right.
    pub fn joystick(&mut self, steering: Steering, facing: Option<u8>, held: [bool; 4], fire: bool) -> u8 {
        let [up, down, left, right] = held;
        match facing {
            Some(facing) if steering != Steering::Screen => self.map(steering, facing, held, fire),
            _ => {
                *self = Self::default();
                match () {
                    _ if up => INPUT_UP,
                    _ if down => INPUT_DOWN,
                    _ if left => INPUT_LEFT,
                    _ if right => INPUT_RIGHT,
                    _ => 0,
                }
            }
        }
    }

    /// The facing the camera should keep looking along, if not Dig Dug's.
    pub fn view(&self) -> Option<u8> {
        self.view
    }

    fn map(&mut self, steering: Steering, facing: u8, held: [bool; 4], fire: bool) -> u8 {
        let facing = facing & 0x06;
        let view = self.view.unwrap_or(facing);
        let begin = |steps: u8, view: u8| Turn { steps, from: facing, to: (view + steps * 2) & 0x06, age: 0 };
        let [forward, back, left, right] = held;
        let keys = [(left, 3), (right, 1), (back, 2), (forward, 0)];
        let is_held = |steps: u8| keys.iter().any(|k| k.0 && k.1 == steps);

        let now = keys.map(|k| k.0);
        let pressed = keys.iter().zip(self.prev).find(|(key, before)| key.0 && !before);
        self.prev = now;
        if let Some((key, _)) = pressed {
            // On is already the way he goes, unless he is walking back.
            if key.1 != 0 || view != facing {
                self.turn = Some(begin(key.1, view));
            }
        }
        self.turn = self.turn.and_then(|mut turn| {
            let still = is_held(turn.steps);
            turn.age += 1;
            if facing == turn.to {
                still.then_some(turn)
            } else if facing != turn.from {
                // The game turned him itself, as it does when a round starts.
                self.view = None;
                still.then(|| begin(turn.steps, facing))
            } else if still {
                Some(Turn { age: 0, ..turn })
            } else {
                // Pumping calls off a turn, so he doesn't walk on afterwards.
                let called_off = fire && !forward;
                (turn.age <= TURN_WAIT && !called_off).then_some(turn)
            }
        });
        if self.turn.is_none() {
            let view = self.view.unwrap_or(facing);
            self.turn = keys[..3].iter().find(|k| k.0).map(|k| begin(k.1, view));
        }
        // The camera waits while he walks back and until the next turn is made.
        self.view = self.turn.filter(|t| {
            let waits = t.steps == 2 || self.view.is_some() && facing != t.to;
            steering == Steering::Behind && waits
        })
        .map(|t| (t.to + 8 - t.steps * 2) & 0x06);
        match self.turn {
            Some(turn) => input_for_facing(turn.to),
            None if forward => input_for_facing(facing),
            None => 0,
        }
    }
}

/// How the stick's directions are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steering {
    /// As on the arcade screen, which is also how a fixed camera sees them.
    Screen,
    /// From Dig Dug's eyes.
    Eyes,
    /// From a camera that follows behind him.
    Behind,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::synthetic_scene;

    const NONE: [bool; 4] = [false; 4];
    const FORWARD: [bool; 4] = [true, false, false, false];
    const BACK: [bool; 4] = [false, true, false, false];
    const LEFT: [bool; 4] = [false, false, true, false];
    const RIGHT: [bool; 4] = [false, false, false, true];

    const BOTH: [Steering; 2] = [Steering::Eyes, Steering::Behind];

    #[test]
    fn pushes_are_read_from_the_camera() {
        for (facing, held, want) in [
            (4, LEFT, INPUT_RIGHT),
            (4, RIGHT, INPUT_LEFT),
            (4, FORWARD, INPUT_DOWN),
            (0, BACK, INPUT_DOWN),
            (6, RIGHT, INPUT_UP),
            (2, LEFT, INPUT_UP),
        ] {
            for steering in BOTH {
                let mut rc = RelativeControls::default();
                assert_eq!(rc.joystick(steering, Some(facing), held, false), want);
            }
        }
        let mut rc = RelativeControls::default();
        assert_eq!(rc.joystick(Steering::Screen, Some(4), LEFT, false), INPUT_LEFT);
        assert_eq!(rc.joystick(Steering::Behind, None, LEFT, false), INPUT_LEFT);
    }

    #[test]
    fn a_tapped_turn_waits_for_the_next_grid_line() {
        for (steering, then) in BOTH.into_iter().flat_map(|s| [(s, NONE), (s, FORWARD)]) {
            let mut rc = RelativeControls::default();
            rc.map(steering, 4, LEFT, false);
            for _ in 0..35 {
                assert_eq!(rc.map(steering, 4, then, false), INPUT_RIGHT);
            }
            let after = if then == FORWARD { INPUT_RIGHT } else { 0 };
            assert_eq!(rc.map(steering, 2, then, false), after);
        }
        // It is given up if he cannot get there, or starts pumping.
        let mut rc = RelativeControls::default();
        rc.map(Steering::Eyes, 4, LEFT, false);
        assert_eq!((0..60).map(|_| rc.map(Steering::Eyes, 4, NONE, false)).last(), Some(0));
        rc.map(Steering::Eyes, 4, LEFT, false);
        assert_eq!(rc.map(Steering::Eyes, 4, NONE, true), 0);
        assert_eq!(rc.map(Steering::Eyes, 4, NONE, false), 0);
    }

    #[test]
    fn a_held_push_turns_once_and_walks_on() {
        for steering in BOTH {
            for (held, facing, want) in [(RIGHT, 2, INPUT_RIGHT), (LEFT, 6, INPUT_LEFT), (BACK, 4, INPUT_DOWN)] {
                let mut rc = RelativeControls::default();
                assert_eq!(rc.map(steering, 0, held, false), want);
                assert!((0..300).all(|_| rc.map(steering, facing, held, false) == want));
                // Pushed again, it is read from the new view.
                rc.map(steering, facing, NONE, false);
                assert_ne!(rc.map(steering, facing, held, false), want);
            }
        }
    }

    #[test]
    fn the_camera_waits_while_he_walks_back() {
        let mut rc = RelativeControls::default();
        let mut step = |facing, held| (rc.map(Steering::Behind, facing, held, false), rc.view());
        assert_eq!(step(0, BACK), (INPUT_DOWN, Some(0)));
        assert_eq!(step(4, BACK), (INPUT_DOWN, Some(0)));
        // Left is still the camera's left, and it swings once he has turned.
        assert_eq!(step(4, LEFT), (INPUT_LEFT, Some(0)));
        assert_eq!(step(6, LEFT), (INPUT_LEFT, None));
        assert_eq!(step(6, NONE), (0, None));
        // On, after back, turns him away from the camera again.
        assert_eq!(step(6, BACK), (INPUT_RIGHT, Some(6)));
        assert_eq!(step(2, BACK), (INPUT_RIGHT, Some(6)));
        assert_eq!(step(2, FORWARD), (INPUT_LEFT, Some(6)));
        assert_eq!(step(6, FORWARD), (INPUT_LEFT, None));
        // Let go, it swings behind him.
        step(6, NONE);
        step(6, BACK);
        step(2, BACK);
        assert_eq!(step(2, NONE), (0, None));
        // From his eyes it always looks where he does.
        let mut rc = RelativeControls::default();
        rc.map(Steering::Eyes, 0, BACK, false);
        assert_eq!(rc.view(), None);
    }

    #[test]
    fn a_held_turn_follows_the_game_turning_dig_dug_itself() {
        for steering in BOTH {
            let mut rc = RelativeControls::default();
            assert_eq!(rc.map(steering, 6, LEFT, false), INPUT_DOWN);
            assert_eq!(rc.map(steering, 0, LEFT, false), INPUT_LEFT);
        }
    }

    #[test]
    fn the_fixed_camera_looks_up_the_screen_whichever_way_he_faces() {
        let mut scene = synthetic_scene();
        let mut r = ModeRenderer::new(ViewMode::ThirdPerson);
        for facing in [0, 2, 4, 6] {
            scene.player.as_mut().unwrap().facing = facing;
            r.relative_controls = false;
            r.smooth_pos = None;
            assert_eq!(r.plan(&scene, None, 1.0, 1.0 / 60.0, false).cam.yaw, 0.0);
            r.relative_controls = true;
            r.smooth_pos = None;
            assert_eq!(r.plan(&scene, None, 1.0, 1.0 / 60.0, false).cam.yaw, yaw_for_facing(facing));
        }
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
            ViewMode::ThirdPerson,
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
    fn detailed_views_are_lit_and_leave_the_terrain_alone() {
        let mut scene = synthetic_scene();
        scene.sprites[1].slot = 30;
        scene.sprites[1].code = 0x1E;
        let arcade = vec![0x404040u32; W * H];
        let mut out = vec![0u32; 640 * 360];
        for mode in [ViewMode::Voxel, ViewMode::FirstPerson, ViewMode::ThirdPerson] {
            // On the title screens there is no dirt.
            for dirt in [true, false] {
                scene.bg_enabled = dirt;
                let make = |detailed| {
                    let mut r = ModeRenderer::new(mode);
                    r.voxel_camera = VoxelCamera::Follow;
                    r.set_output_size(640, 360);
                    r.detailed = detailed;
                    r
                };
                let (mut plain, mut fine) = (make(false), make(true));
                plain.render(&scene, &arcade, &mut out);
                let before = out.clone();
                fine.render(&scene, &arcade, &mut out);
                assert!(plain.hf.height == fine.hf.height && plain.hf.kind == fine.hf.kind);
                assert!(out != before);
                assert!(out.iter().filter(|p| **p != 0).count() > out.len() / 2);
                // Switched off again, it draws just what the plain one does.
                fine.detailed = false;
                fine.render(&scene, &arcade, &mut out);
                let mut again = before;
                plain.render(&scene, &arcade, &mut again);
                assert!(out == again, "{mode:?}");
            }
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
    fn an_open_tunnel_ahead_keeps_its_walls() {
        let scene = synthetic_scene();
        let mut hf = Heightfield::new();
        hf.build(&scene, false, DIRT_HEIGHT);
        let before = hf.height.clone();
        // Two pixels off the shaft's centre, looking down along it.
        hf.cut_ahead(106.0, 60.0, yaw_for_facing(4));
        assert!(hf.height == before);
    }

    #[test]
    fn zoom_eases_stays_in_limits_and_is_kept_per_view() {
        let mut r = ModeRenderer::new(ViewMode::Voxel);
        // Zooming in from the whole field moves to the follow camera, far out.
        assert!(!r.zoom_by(1.1));
        assert!(r.zoom_by(0.9));
        assert_eq!(r.voxel_camera, VoxelCamera::Follow);
        assert_eq!(r.follow_zoom.now, Zoom::MAX);
        for _ in 0..100 {
            r.zoom_by(0.5);
        }
        assert_eq!(r.follow_zoom.target, Zoom::MIN);
        let first = r.follow_zoom.step(1.0 / 60.0);
        assert!(first < Zoom::MAX && first > Zoom::MIN);
        r.mode = ViewMode::ThirdPerson;
        assert_eq!(r.chase_zoom.target, 1.0);
        r.zoom_by(100.0);
        assert_eq!((r.chase_zoom.target, r.follow_zoom.target), (Zoom::MAX, Zoom::MIN));
    }

    #[test]
    fn fygars_fire_stays_visible_while_pumping_in_first_person() {
        let mut scene = synthetic_scene();
        if let Some(p) = scene.player.as_mut() {
            (p.cy, p.facing, p.harpoon) = (80.0, 4, true);
        }
        let flame = |slot| SpriteImage {
            slot,
            code: 0x2C,
            x: 96,
            y: 104,
            w: 16,
            h: 16,
            flip_x: false,
            pixels: vec![0xFF00_FF00; 256],
        };
        let arcade = vec![0u32; W * H];
        let green = |scene: &Scene| {
            let mut r = ModeRenderer::new(ViewMode::FirstPerson);
            let mut out = vec![0u32; VIEW3D_W * VIEW3D_H];
            r.render(scene, &arcade, &mut out);
            let is_green = |p: &&u32| (*p >> 8) & 0xFF > 150 && (*p >> 16) < 60 && *p & 0xFF < 60;
            out.iter().filter(is_green).count()
        };
        scene.sprites = vec![flame(21)];
        assert!(green(&scene) > 1000);
        scene.sprites = vec![flame(2)];
        assert_eq!(green(&scene), 0);
    }

    #[test]
    fn ready_is_drawn_on_screen_and_the_flower_is_not() {
        let mut scene = synthetic_scene();
        let mut letter = scene.sprites[0].clone();
        letter.pixels.fill(0xFF12_FE34);
        let arcade = vec![0u32; W * H];
        let mut count = |code: u8, x: i32| {
            letter.code = code;
            letter.x = x;
            scene.sprites = vec![letter.clone()];
            let mut out = vec![0u32; VIEW3D_W * VIEW3D_H];
            ModeRenderer::new(ViewMode::FirstPerson).render(&scene, &arcade, &mut out);
            out.iter().filter(|p| **p == 0x12FE34).count()
        };
        // Behind the player, so only an on-screen message can show up.
        assert!(count(0x6C, 200) >= 256);
        assert_eq!(count(0x69, 200), 0);
    }

    #[test]
    fn third_person_camera_moves_while_the_terrain_stands_still() {
        let mut scene = synthetic_scene();
        let arcade = vec![0u32; W * H];
        let mut r = ModeRenderer::new(ViewMode::ThirdPerson);
        let mut frames = vec![vec![0u32; VIEW3D_W * VIEW3D_H]; 2];
        r.render(&scene, &arcade, &mut frames[0]);
        if let Some(p) = scene.player.as_mut() {
            p.cy -= 20.0;
        }
        r.render(&scene, &arcade, &mut frames[1]);
        assert!(frames[0] != frames[1]);
    }

    #[test]
    fn output_size_follows_the_window_up_to_4k() {
        let mut r = ModeRenderer::new(ViewMode::Voxel);
        r.set_output_size(1280, 720);
        assert_eq!(r.frame_size(), (1280, 720));
        r.set_output_size(3840, 2160);
        assert_eq!(r.frame_size(), (1920, 1080));
        r.set_max_size(3840, 2160);
        r.set_output_size(7680, 4320);
        assert_eq!(r.frame_size(), (3840, 2160));
        r.mode = ViewMode::Classic;
        assert_eq!(r.frame_size(), (W, H));
    }

    #[test]
    fn frames_between_ticks_ease_sprites_and_camera() {
        let scene = synthetic_scene();
        let mut prev = Motion::of(&scene);
        // Last tick everything was 2 pixels further left.
        for s in &mut prev.sprites {
            s.1 -= 2.0;
        }
        prev.player = prev.player.map(|(x, y)| (x - 2.0, y));
        let mut r = ModeRenderer::new(ViewMode::FirstPerson);
        let mut out = vec![0u32; VIEW3D_W * VIEW3D_H];
        r.set_output_size(VIEW3D_W, VIEW3D_H);
        r.render_between(
            &scene,
            Some(&prev),
            0.25,
            1.0 / 240.0,
            &[0; W * H],
            &mut out,
        );
        let p = scene.player.unwrap();
        let eased = r.eased_player.unwrap();
        assert!((eased.cx - (p.cx - 1.5)).abs() < 1e-4);
        // Smoothing per frame shrinks with shorter frames.
        assert!(rate_for_frame(0.4, 1.0 / 240.0) < rate_for_frame(0.4, 1.0 / 60.0));
        assert!((rate_for_frame(0.4, 1.0 / 60.0) - 0.4).abs() < 1e-5);
        // A jump is not eased.
        assert_eq!(lerp_point((0.0, 0.0), (50.0, 0.0), 0.5), (50.0, 0.0));
    }

    #[test]
    fn fps_counter_draws_lit_digits() {
        let mut out = vec![0u32; 200 * 50];
        draw_counter(&mut out, 200, 50, "240 FPS", 2, 2, 2, 0xFFFFFF);
        assert!(out.iter().filter(|&&p| p == 0xFFFFFF).count() > 40);
    }

    #[test]
    fn he_walks_evenly_beside_a_camera_that_follows() {
        for (mode, camera) in [
            (ViewMode::ThirdPerson, VoxelCamera::Overview),
            (ViewMode::Voxel, VoxelCamera::Follow),
        ] {
            for frames_per_tick in [1, 2] {
                let mut scene = synthetic_scene();
                let mut r = ModeRenderer::new(mode);
                r.voxel_camera = camera;
                let mut gaps = Vec::new();
                for tick in 0..90 {
                    let prev = Motion::of(&scene);
                    // As the arcade walks him: two pixels every third tick.
                    if tick % 3 == 0 {
                        scene.player.as_mut().unwrap().cy += 2.0;
                    }
                    for f in 1..=frames_per_tick {
                        let part = f as f32 / frames_per_tick as f32;
                        let dt = 1.0 / 60.0 / frames_per_tick as f32;
                        r.plan(&scene, Some(&prev), part, dt, false);
                        let (him, eye) = (r.eased_player.unwrap(), r.smooth_pos.unwrap());
                        if tick >= 60 {
                            gaps.push(him.cy - FIELD_TOP as f32 - eye.1);
                        }
                    }
                }
                let (low, high) = gaps.iter().fold((f32::MAX, f32::MIN), |a, g| (a.0.min(*g), a.1.max(*g)));
                assert!(high - low < 0.15, "{mode:?} shakes by {} pixels", high - low);
                // Standing still, he is drawn exactly where he is.
                for _ in 0..60 {
                    r.plan(&scene, None, 1.0, 1.0 / 60.0, false);
                }
                assert!((r.eased_player.unwrap().cy - scene.player.unwrap().cy).abs() < 0.01);
            }
        }
    }

    #[test]
    fn camera_holds_still_while_no_player_is_on_the_field() {
        let mut scene = synthetic_scene();
        let mut r = ModeRenderer::new(ViewMode::FirstPerson);
        r.eased_player = scene.player;
        let first = r.track_player(0.4).0;
        scene.player = None;
        r.eased_player = None;
        assert_eq!(r.track_player(0.4), (first, false));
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
            bend: 0.0,
            bend_from: 0.0,
        };
        let mut out = vec![0u32; VIEW3D_W * VIEW3D_H];
        let mut depth = vec![0f32; VIEW3D_W * VIEW3D_H];
        render_heightfield(
            &hf,
            &cam,
            &mut out,
            &mut Vec::new(),
            &mut depth,
            VIEW3D_W,
            VIEW3D_H,
            Backdrop::Cave,
            0,
        );
        // Screen edges above the horizon are close walls, not far away.
        assert!(depth[5 * VIEW3D_H + 200] < 30.0);
        assert!(depth[(VIEW3D_W - 5) * VIEW3D_H + 200] < 30.0);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn score_and_map_fit_an_upright_screen() {
        let (w, h) = (1080, 1920);
        let mut list = Vec::new();
        ModeRenderer::new(ViewMode::ThirdPerson).hud_overlays(&mut list, w, h);
        let mut score_bottom = 0;
        for o in &list {
            match *o {
                Overlay::Strip { x, y, row, rows, scale } => {
                    assert!(x as usize + W * scale <= w && y as usize + rows * scale <= h);
                    if row == 0 {
                        score_bottom = y + (rows * scale) as i32;
                    }
                }
                Overlay::Map { x, y, w: mw, h: mh } => {
                    assert!(y > score_bottom && x + mw <= w as i32 && y + mh < h as i32 / 2);
                }
                _ => {}
            }
        }
        assert!(score_bottom > 0);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_whole_field_fills_an_upright_screen() {
        for (w, h) in [(1080, 1920), (1440, 2560), (768, 1024), (720, 912)] {
            let cam = upright::overview(0.0, w, h);
            let focal = cam.focal(w);
            let place = |x: f32, y: f32| {
                let away = cam.y - y;
                (w as f32 / 2.0 + (x - cam.x) * focal / away, cam.horizon + cam.z * focal / away)
            };
            let (near, far) = (place(0.0, FIELD_ROWS as f32), place(0.0, 0.0));
            assert!(near.0 >= 0.0 && near.0 < w as f32 * 0.03, "{w}x{h}: {near:?}");
            assert!(near.1 < h as f32 && far.1 > (FIELD_TOP * upright::score_scale(w)) as f32, "{w}x{h}: {far:?}");
            assert!(near.1 - far.1 > h as f32 * 0.7);
            let mut list = Vec::new();
            ModeRenderer::new(ViewMode::Voxel).hud_overlays(&mut list, w, h);
            assert!(!list.iter().any(|o| matches!(o, Overlay::Map { .. })));
        }
    }
}
