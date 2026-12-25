//! New ways to view the game: widescreen 2D, a voxel 3D diorama and a
//! first-person view from inside the tunnels. All of them draw from a
//! [`Scene`], so gameplay is still the original translated game logic.
//!
//! The 3D views use a CPU "voxel space" height-field renderer: every arcade
//! pixel of the playfield becomes one column whose height says whether it is
//! dirt, tunnel floor, sky band or a sprite. It needs no GPU libraries.

use crate::hardware::{INPUT_DOWN, INPUT_LEFT, INPUT_RIGHT, INPUT_UP};
use crate::scene::{Cell, Scene, FIELD_ROWS, FIELD_TOP, H, PLAYER_SPRITE, SKY_BOTTOM, W};

pub const WIDE_W: usize = 512;
pub const WIDE_H: usize = 288;
pub const VIEW3D_W: usize = 960;
pub const VIEW3D_H: usize = 540;

pub const DIRT_HEIGHT: f32 = 14.0;
pub const SPRITE_HEIGHT: f32 = 9.0;
pub const EYE_HEIGHT: f32 = 7.0;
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
        }
    }

    pub fn build(&mut self, scene: &Scene, with_sprites: bool) {
        for fy in 0..FIELD_ROWS {
            let sy = fy + FIELD_TOP;
            for x in 0..W {
                let si = sy * W + x;
                let i = fy * W + x;
                let bg = scene.bg[si];
                let (mut h, mut c) = match scene.cells[si] {
                    Cell::Dirt => (DIRT_HEIGHT, bg),
                    Cell::Tunnel => (0.0, scale_rgb(mix_rgb(bg, 0x201810, 0.5), 0.45)),
                    Cell::Sky => (0.0, bg),
                    // Message letters lie flat on the remembered ground.
                    Cell::Text if scene.bg_enabled => {
                        let under = if scene.ground[si] == Cell::Dirt {
                            DIRT_HEIGHT
                        } else {
                            0.0
                        };
                        (under, scene.fg[si] & 0xFFFFFF)
                    }
                    Cell::Text => (3.0, scene.fg[si] & 0xFFFFFF),
                    Cell::Blank => (0.0, 0x101014),
                };
                if with_sprites && scene.sprite_layer[si] != 0 {
                    h = if h >= DIRT_HEIGHT * 0.5 {
                        DIRT_HEIGHT + 2.0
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
                    DIRT_HEIGHT
                } else {
                    0.0
                };
            }
        }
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

/// Front-to-back "voxel space" column renderer with face shading and fog.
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
    // Backdrop gradient.
    for y in 0..h {
        let t = y as f32 / h as f32;
        let c = match backdrop {
            Backdrop::Sky => mix_rgb(0x1838A0, 0x90B8F0, t),
            Backdrop::Cave => mix_rgb(0x0A0604, 0x241810, t),
        };
        out[y * w..(y + 1) * w].fill(c);
    }
    depth[..w * h].fill(f32::INFINITY);

    let (f, r) = cam.basis();
    let tan_half = (cam.fov / 2.0).tan();
    let focal = cam.focal(w);
    for col in 0..w {
        let u = (2.0 * (col as f32 + 0.5) / w as f32 - 1.0) * tan_half;
        let dx = f.0 + r.0 * u;
        let dy = f.1 + r.1 * u;
        let mut ybuf = h as i32;
        let mut z = 0.3f32;
        let mut prev: Option<(f32, i32, i32)> = None;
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
                let top = sy.max(0);
                for y in top..ybuf {
                    let o = y as usize * w + col;
                    out[o] = c;
                    depth[o] = z;
                }
                ybuf = top;
            }
            prev = Some((hgt, cx, cy));
            z += 0.2 + z * 0.006;
        }
    }
}

/// Draws sprites as upright cut-outs facing the camera, depth-tested against
/// the terrain. `skip` leaves one slot out (the player, in first-person).
pub fn draw_billboards(
    scene: &Scene,
    cam: &Camera,
    out: &mut [u32],
    depth: &mut [f32],
    w: usize,
    h: usize,
    skip: Option<usize>,
    fog: u32,
) {
    let (f, r) = cam.basis();
    let focal = cam.focal(w);
    for spr in &scene.sprites {
        if Some(spr.slot) == skip {
            continue;
        }
        let (cx, cy) = spr.center();
        if cy < FIELD_TOP as f32 || cy >= (FIELD_TOP + FIELD_ROWS) as f32 {
            continue;
        }
        let rel = (cx - cam.x, cy - FIELD_TOP as f32 - cam.y);
        let zf = rel.0 * f.0 + rel.1 * f.1;
        if zf < 1.5 || zf > cam.far {
            continue;
        }
        let lat = rel.0 * r.0 + rel.1 * r.1;
        let bw = spr.w as f32 * BILLBOARD_SCALE;
        let bh = spr.h as f32 * BILLBOARD_SCALE;
        let px_per_unit = focal / zf;
        let left = w as f32 / 2.0 + (lat - bw / 2.0) * px_per_unit;
        let right = left + bw * px_per_unit;
        let top = cam.horizon + (cam.z - bh) * px_per_unit;
        let bottom = cam.horizon + cam.z * px_per_unit;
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

fn fill_rect(out: &mut [u32], w: usize, h: usize, x0: i32, y0: i32, rw: i32, rh: i32, c: u32) {
    for y in y0.max(0)..(y0 + rh).min(h as i32) {
        for x in x0.max(0)..(x0 + rw).min(w as i32) {
            out[y as usize * w + x as usize] = c;
        }
    }
}

/// A simple pump held at the bottom of the first-person view.
fn draw_pump_hud(out: &mut [u32], w: usize, h: usize, firing: bool, frame: u32) {
    let cx = w as i32 / 2;
    let bob = if firing {
        ((frame / 3) % 2) as i32 * 4
    } else {
        0
    };
    let base_y = h as i32 - 90 + bob;
    fill_rect(out, w, h, cx - 46, base_y + 30, 92, 70, 0x3060D0); // sleeve
    fill_rect(out, w, h, cx - 30, base_y, 60, 46, 0xC8C8D0); // pump body
    fill_rect(out, w, h, cx - 30, base_y, 60, 6, 0xF0F0F8);
    fill_rect(out, w, h, cx - 6, base_y - 26, 12, 28, 0x909098); // nozzle
    if firing {
        fill_rect(
            out,
            w,
            h,
            cx - 2,
            h as i32 / 2 + 10,
            4,
            base_y - 26 - (h as i32 / 2 + 10),
            0xF8F0A0,
        );
    }
    // Aim mark.
    fill_rect(out, w, h, cx - 1, h as i32 / 2 - 6, 2, 12, 0xFFFFFF);
    fill_rect(out, w, h, cx - 6, h as i32 / 2 - 1, 12, 2, 0xFFFFFF);
}

// ------------------------------------------------------------- view state

/// Everything the new modes keep between frames.
pub struct ModeRenderer {
    pub mode: ViewMode,
    pub voxel_camera: VoxelCamera,
    pub orbit_yaw: f32,
    pub show_map: bool,
    pub relative_controls: bool,
    hf: Heightfield,
    depth: Vec<f32>,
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
            depth: vec![f32::INFINITY; VIEW3D_W * VIEW3D_H],
            smooth_pos: None,
            smooth_yaw: 0.0,
            frame: 0,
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

    /// Draws the current mode. Returns the frame's width and height.
    /// `arcade` is the composited classic frame (used as-is and for the map).
    pub fn render(&mut self, scene: &Scene, arcade: &[u32], out: &mut [u32]) -> (usize, usize) {
        self.frame = self.frame.wrapping_add(1);
        let (w, h) = self.mode.frame_size();
        match self.mode {
            ViewMode::Classic => {
                for (o, a) in out[..W * H].iter_mut().zip(arcade) {
                    *o = a & 0xFFFFFF;
                }
            }
            ViewMode::Widescreen => render_widescreen(scene, arcade, out),
            ViewMode::Voxel => {
                self.hf.build(scene, true);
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
                render_heightfield(
                    &self.hf,
                    &cam,
                    out,
                    &mut self.depth,
                    w,
                    h,
                    Backdrop::Sky,
                    0x90B0D8,
                );
                if self.show_map {
                    draw_inset(out, w, h, arcade, w - 160, 8, 150, 193);
                }
            }
            ViewMode::FirstPerson => {
                self.hf.build(scene, false);
                let (p, jumped) = self.track_player(scene, 0.4);
                let target_yaw = scene
                    .player
                    .map(|pl| yaw_for_facing(pl.facing))
                    .unwrap_or(self.smooth_yaw);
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
                draw_billboards(
                    scene,
                    &cam,
                    out,
                    &mut self.depth,
                    w,
                    h,
                    Some(PLAYER_SPRITE),
                    fog,
                );
                let firing = scene.player.map(|pl| pl.harpoon).unwrap_or(false);
                draw_pump_hud(out, w, h, firing, self.frame);
                if self.show_map {
                    draw_inset(out, w, h, arcade, w - 160, 8, 150, 193);
                }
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
            assert_eq!((w, h), mode.frame_size());
            let lit = out[..w * h].iter().filter(|&&p| p != 0).count();
            assert!(lit > w * h / 2, "{mode:?} lit only {lit} pixels");
        }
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
        hf.build(&scene, false);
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
