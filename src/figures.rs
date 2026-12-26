//! Dig Dug, Pooka, Fygar and the rocks as solid voxel figures.
//!
//! The figures are modelled by hand after the arcade art, one cube per
//! arcade pixel, with the game's own colours. Dig Dug's helmet, face, suit,
//! arms, legs and tools are separate solid parts, so he can walk, dig,
//! throw, pump and turn; the enemies swell, burst and flatten.
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;

use crate::figure_files;
use crate::boulder;
use crate::modes::{fog_amount, mix_rgb, scale_rgb, Camera, Heightfield};
use crate::scene::{SpriteImage, ENEMY_SLOTS, FIELD_ROWS, FIELD_TOP, PLAYER_SPRITE, ROCK_SLOTS};

const WHITE: u32 = 0xDEDEDE;
const BLUE: u32 = 0x0068DE;
const BLACK: u32 = 0x050505;
const RED: u32 = 0xFF0000;
const YELLOW: u32 = 0xDEDE00;
const GREEN: u32 = 0x00B800;
/// The rock's shades: crevices, face, lit edges.
const ROCK: [u32; 3] = [0x472100, 0x974700, 0xB89747];

/// Grid size: `x` forward, `y` to his left, `z` up.
const NX: i32 = 36;
const NY: i32 = 36;
const NZ: i32 = 32;
/// Grid cell of the spot on the ground he turns around.
const OX: i32 = 18;
const OY: i32 = 18;
const OZ: i32 = 1;

/// Face directions: +x, -x, +y, -y, +z, -z.
pub(crate) const NORMALS: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// Steps in a full walking cycle.
const STEPS: u8 = 8;

/// What a figure is doing, taken from the arcade picture code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pose {
    Walk(u8),
    Dig(u8),
    Throw,
    /// Pump handle up (`false`) or pushed down.
    Pump(bool),
    Startled,
    /// Rolling over after being caught, three stages.
    Caught(u8),
    Burst,
    /// Under a rock.
    Crushed,
    /// Walking with the left or right foot ahead.
    Pooka(bool),
    /// Mouth open or shut; the flag before breathing fire is `flash`.
    Fygar { shut: bool, flash: bool },
    /// Pumped up, sizes 0 (just hit) to 3 (bursting).
    Swollen { fygar: bool, size: u8 },
    Squashed { fygar: bool },
    /// The eyes that drift through the dirt, by arcade picture.
    Ghost(u8),
    /// Whole (0), split (1) or rubble (2); `sunk` when set in the dirt.
    Rock { stage: u8, sunk: bool },
}

/// True for the pictures of a rock, which the title screens' other pictures
/// in the same sprite slots are not.
pub fn is_rock(sprite: &SpriteImage) -> bool {
    ROCK_SLOTS.contains(&sprite.slot) && matches!(sprite.code, 0x1E | 0x1F | 0x74 | 0x75)
}

impl Pose {
    /// The pose of any character's sprite; `on_dirt` when it is over dirt.
    pub fn of_sprite(sprite: &SpriteImage, walked: f32, on_dirt: bool) -> Option<Self> {
        if sprite.slot == PLAYER_SPRITE {
            return Self::of(sprite.code, walked);
        }
        if is_rock(sprite) {
            let stage = match sprite.code {
                0x74 => 1,
                0x75 => 2,
                _ => 0,
            };
            return Some(Self::Rock { stage, sunk: on_dirt });
        }
        if !ENEMY_SLOTS.contains(&sprite.slot) {
            return None;
        }
        // Fygar's red parts blink white before he breathes fire.
        let flash = !sprite.pixels.iter().any(|p| p & 0xFF_FFFF == RED);
        Some(match sprite.code {
            0x20 | 0x21 => Self::Pooka(sprite.code == 0x21),
            0x24 | 0x25 => Self::Fygar { shut: sprite.code == 0x25, flash },
            0x22 | 0x26 => Self::Squashed { fygar: sprite.code == 0x26 },
            0x23 | 0x27 => Self::Swollen { fygar: sprite.code == 0x27, size: 0 },
            0x80..=0x82 => Self::Swollen { fygar: false, size: sprite.code - 0x7F },
            0x83..=0x85 => Self::Swollen { fygar: true, size: sprite.code - 0x82 },
            0x28..=0x2B => Self::Ghost(sprite.code),
            _ => return None,
        })
    }

    /// Dig Dug's pose for an arcade picture, `walked` pixels into his path. None
    /// for pictures without a figure.
    pub fn of(code: u8, walked: f32) -> Option<Self> {
        // A full cycle, both legs, every 16 pixels.
        let step = ((walked / 16.0).rem_euclid(1.0) * f32::from(STEPS)) as u8 % STEPS;
        Some(match code {
            0x00..=0x03 => Self::Dig(step),
            0x04..=0x07 => Self::Walk(step),
            0x08 | 0x0C => Self::Pump(false),
            0x09 | 0x0D => Self::Pump(true),
            0x10 | 0x11 => Self::Throw,
            0x14..=0x16 => Self::Caught(code - 0x14),
            0x18..=0x1A => Self::Caught(code - 0x18),
            0x17 | 0x1B => Self::Burst,
            0x1C => Self::Crushed,
            0x4C | 0x4D => Self::Startled,
            _ => return None,
        })
    }
}

/// One visible cube face: its four corners in cubes from the turning point.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub corners: [[f32; 3]; 4],
    pub dir: u8,
    pub rgb: u32,
}

#[derive(Debug)]
pub struct Model {
    pub faces: Vec<Face>,
}

struct Grid(Vec<u32>);

impl Grid {
    fn new() -> Self {
        Self(vec![0; (NX * NY * NZ) as usize])
    }

    fn at(x: i32, y: i32, z: i32) -> Option<usize> {
        let (x, y, z) = (x + OX, y + OY, z + OZ);
        ((0..NX).contains(&x) && (0..NY).contains(&y) && (0..NZ).contains(&z))
            .then(|| ((z * NY + y) * NX + x) as usize)
    }

    fn set(&mut self, x: i32, y: i32, z: i32, rgb: u32) {
        if let Some(i) = Self::at(x, y, z) {
            self.0[i] = rgb | 0xFF00_0000;
        }
    }

    fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        Self::at(x, y, z).map_or(0, |i| self.0[i])
    }

    /// One level of a rounded part: an oval from `x0` to `x1`, `half` wide.
    fn oval(&mut self, z: i32, x0: i32, x1: i32, half: f32, rgb: u32) {
        let (cx, rx) = ((x0 + x1) as f32 / 2.0, (x1 - x0 + 1) as f32 / 2.0);
        for x in x0..=x1 {
            for y in -8..=8 {
                let (dx, dy) = ((x as f32 - cx) / rx, y as f32 / half);
                // Between an ellipse and a box, so the outline stays full.
                if dx.abs().powf(2.6) + dy.abs().powf(2.6) <= 1.0 {
                    self.set(x, y, z, rgb);
                }
            }
        }
    }

    fn block(&mut self, x: [i32; 2], y: [i32; 2], z: [i32; 2], rgb: u32) {
        for zz in z[0]..=z[1] {
            for yy in y[0]..=y[1] {
                for xx in x[0]..=x[1] {
                    self.set(xx, yy, zz, rgb);
                }
            }
        }
    }

    /// A rounded ball, coloured cube by cube.
    fn ball(&mut self, c: [f32; 3], r: [f32; 3], paint: impl Fn(i32, i32, i32) -> u32) {
        let span = |k: usize| (c[k] - r[k]).floor() as i32..=(c[k] + r[k]).ceil() as i32;
        for z in span(2) {
            for y in span(1) {
                for x in span(0) {
                    let d = [x as f32, y as f32, z as f32];
                    let far: f32 = (0..3).map(|k| ((d[k] - c[k]) / r[k]).abs().powf(2.3)).sum();
                    if far <= 1.0 && z >= 0 {
                        self.set(x, y, z, paint(x, y, z));
                    }
                }
            }
        }
    }

    /// A limb two cubes thick from `a` to `b`.
    fn limb(&mut self, a: [f32; 3], b: [f32; 3], rgb: u32) {
        for i in 0..=16 {
            let t = i as f32 / 16.0;
            let p = |k: usize| (a[k] + (b[k] - a[k]) * t).floor() as i32;
            self.block([p(0), p(0) + 1], [p(1), p(1) + 1], [p(2), p(2) + 1], rgb);
        }
    }

    fn faces(&self) -> Vec<Face> {
        let mut out = Vec::new();
        for z in -OZ..NZ - OZ {
            for y in -OY..NY - OY {
                for x in -OX..NX - OX {
                    let rgb = self.get(x, y, z);
                    if rgb == 0 {
                        continue;
                    }
                    for (dir, n) in NORMALS.iter().enumerate() {
                        let front = [x + n[0], y + n[1], z + n[2]];
                        if self.get(front[0], front[1], front[2]) != 0 {
                            continue;
                        }
                        // Darker in corners: count cubes standing around the
                        // face, so joints and folds read clearly.
                        let (a, b) = ((dir / 2 + 1) % 3, (dir / 2 + 2) % 3);
                        let mut around = 0;
                        for (da, db) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            let mut c = front;
                            c[a] += da;
                            c[b] += db;
                            around += i32::from(self.get(c[0], c[1], c[2]) != 0);
                        }
                        // And in the shade of anything just above, so the
                        // white helmet stands out from the white suit.
                        let shade = (1..=3).find(|k| self.get(front[0], front[1], front[2] + k) != 0);
                        let shade = shade.map_or(0.0, |k| 0.28 - 0.06 * k as f32);
                        let corner = |da: i32, db: i32| {
                            let mut c = [x, y, z];
                            c[dir / 2] += i32::from(dir % 2 == 0);
                            c[a] += da;
                            c[b] += db;
                            c.map(|v| v as f32)
                        };
                        // The turning point is the middle of cell (0, 0).
                        let corners = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)]
                            .map(|c| [c[0] - 0.5, c[1] - 0.5, c[2]]);
                        out.push(Face {
                            corners,
                            dir: dir as u8,
                            rgb: scale_rgb(rgb, 1.0 - 0.07 * around as f32 - shade),
                        });
                    }
                }
            }
        }
        out
    }
}

/// The helmet and face. Column 0 of the arcade picture is x = -5.
fn head(g: &mut Grid, crossed_eyes: bool, wide_eyes: bool) {
    // Face, set back under the brim.
    g.oval(9, -4, 4, 4.4, BLUE);
    g.oval(8, -4, 4, 4.4, BLUE);
    g.oval(7, -4, 4, 4.4, BLUE);
    // Helmet: knob, crown, brim, and the shell around the back and ears.
    g.oval(13, -1, 1, 1.6, WHITE);
    g.oval(12, -3, 2, 3.4, WHITE);
    g.oval(11, -4, 4, 4.9, WHITE);
    g.oval(10, -5, 5, 5.6, WHITE);
    for z in 7..=9 {
        let mut shell = Grid::new();
        shell.oval(z, -5, 5, if z == 7 { 5.0 } else { 5.6 }, WHITE);
        for x in -5..=(if z == 7 { -2 } else { -3 }) {
            for y in -6..=6 {
                if shell.get(x, y, z) != 0 {
                    g.set(x, y, z, WHITE);
                }
            }
        }
    }
    // Eyes, on the front of the face.
    let mut eye = |y: i32, z: i32| {
        if let Some(x) = (-5..=6).rev().find(|x| g.get(*x, y, z) != 0) {
            g.set(x, y, z, BLACK);
        }
    };
    for side in [-1, 1] {
        if crossed_eyes {
            for (y, z) in [(2, 9), (2, 8), (2, 7), (1, 8), (3, 8)] {
                eye(side * y, z);
            }
        } else {
            for z in [8, 9] {
                eye(side * 2, z);
                if wide_eyes {
                    eye(side * 1, z);
                }
            }
        }
    }
}

fn body(g: &mut Grid) {
    g.oval(6, -2, 2, 3.0, WHITE);
    g.oval(5, -3, 3, 4.0, WHITE);
    g.oval(4, -3, 3, 4.3, WHITE);
    g.oval(3, -3, 3, 4.3, WHITE);
    g.oval(2, -2, 2, 3.8, WHITE);
}

/// A leg and foot; `swing` is how far forward the foot is.
fn leg(g: &mut Grid, side: i32, swing: i32, lift: i32) {
    let y = if side > 0 { [1, 3] } else { [-3, -1] };
    let knee = (swing as f32 * 0.6).round() as i32;
    g.block([knee - 1, knee + 1], y, [1 + lift, 2], WHITE);
    g.block([swing - 1, swing + 2], y, [lift, lift], WHITE);
}

/// An arm from the shoulder to a glove centred near `hand`.
fn arm(g: &mut Grid, side: f32, hand: [f32; 3]) {
    let flip = |p: [f32; 3]| [p[0], if side > 0.0 { p[1] } else { -p[1] - 1.0 }, p[2]];
    g.limb(flip([-1.0, 4.0, 5.0]), flip(hand), BLUE);
    let [x, y, z] = flip(hand).map(|v| v.floor() as i32);
    g.block([x, x + 2], [y, y + 1], [z, z + 1], BLUE);
    g.block([x, x + 1], [y, y + 1], [z - 1, z + 2], BLUE);
}

fn legs(g: &mut Grid, step: u8) {
    let swing = (f32::from(step) / f32::from(STEPS) * TAU).sin();
    let lift = (f32::from(step) / f32::from(STEPS) * TAU).cos();
    for (side, s, l) in [(1, swing, lift), (-1, -swing, -lift)] {
        leg(g, side, (s * 3.4).round() as i32, i32::from(l > 0.6));
    }
}

/// Pooka: a red ball with yellow goggles, yellow feet and a white tail.
fn pooka(g: &mut Grid, r: [f32; 3], step: i32) {
    let middle = 1.5 + r[2];
    // Goggles from the front, by distance from the nose and height.
    let paint = |x: i32, y: i32, z: i32| {
        // Pumped up, they ride higher and hardly grow.
        let (size, up) = if r[0] > 7.0 { (1.2, 0.3 * r[2]) } else { (1.0, 0.8) };
        let across = (y.abs() as f32 / size).round() as i32;
        let row = ((z as f32 - middle - up) / size + 3.0).round() as i32;
        if (x as f32) < 0.35 * r[0] || across > 6 {
            return if matches!(row, 3 | 4) { YELLOW } else { RED };
        }
        match (row, across) {
            (6, 0..=5) | (1, _) | (0, 1..=4) | (2, 0) => YELLOW,
            (3 | 4, 2 | 3) => BLACK,
            (2..=5, 0..=4) => WHITE,
            (2..=5, _) => YELLOW,
            _ => RED,
        }
    };
    let back = -(r[0].round() as i32);
    g.block([back - 1, back + 1], [0, 0], [4, 5], WHITE);
    g.block([back - 1, back - 1], [0, 0], [6, 6], WHITE);
    for side in [-1, 1] {
        let y = if side > 0 { [1, 4] } else { [-4, -1] };
        let x = step * side;
        g.block([x - 1, x + 2], y, [0, 0], YELLOW);
        g.block([x, x + 1], [side * 2, side * 3].map(|v| v.min(side * 2 + 1)), [1, 3], YELLOW);
    }
    g.ball([0.0, 0.0, middle], r, paint);
}

/// A white eye standing out from the side of Fygar's head.
fn fygar_eye(g: &mut Grid, side: i32, [x, y, z]: [i32; 3], r: f32) {
    let ball = [x as f32, (side * y) as f32, z as f32];
    let front = x + r.floor() as i32;
    g.ball(ball, [r, 1.8, r], |px, py, pz| {
        let pupil = (z - 1..=z).contains(&pz) && (px == front || (py * side > y && (x - 1..=x).contains(&px)));
        if pupil { BLACK } else { WHITE }
    });
}

/// Fygar: a green dragon with a long toothy snout, eyes on the sides of his
/// head, red wings and feet, and a tail.
fn fygar(g: &mut Grid, shut: bool, accent: u32) {
    // Skull, then upper and lower jaws reaching forward.
    g.oval(12, -1, 4, 2.6, GREEN);
    g.oval(11, -4, 6, 3.6, GREEN);
    for z in 6..=10 {
        g.oval(z, -4, 1, 3.6, GREEN);
    }
    let (top, bottom) = if shut { (10, 8) } else { (10, 6) };
    g.oval(top, -4, 6, 3.6, GREEN);
    for z in 6..=bottom {
        g.oval(z, -4, if z == 6 && shut { 3 } else { 6 }, 3.4, GREEN);
    }
    // Teeth around the rim of the open or shut mouth.
    let mut rim = Grid::new();
    rim.oval(0, -4, 6, 3.4, WHITE);
    for x in 2..=6 {
        for y in -4..=4i32 {
            let edge = rim.get(x, y, 0) != 0 && (rim.get(x + 1, y, 0) == 0 || rim.get(x, y + y.signum(), 0) == 0);
            if edge && (x + y) % 2 == 0 {
                g.set(x, y, 9, WHITE);
                if !shut {
                    g.set(x, y, 7, WHITE);
                }
            } else if shut && rim.get(x, y, 0) != 0 {
                g.set(x, y, 9, BLACK);
            }
        }
    }
    for side in [-1, 1] {
        g.set(6, side, top + 1, BLACK);
        fygar_eye(g, side, [-3, 3, 9], 2.4);
    }
    // Body with a white belly, then wings, feet and tail.
    let belly = |x: i32, y: i32, _| if x >= 2 && y.abs() <= 2 { WHITE } else { GREEN };
    g.ball([0.0, 0.0, 3.5], [4.2, 3.9, 3.6], belly);
    g.block([-7, -3], [-1, 1], [0, 1], GREEN);
    g.block([-8, -7], [0, 0], [1, 2], GREEN);
    for side in [-1, 1] {
        let wing = if side > 0 { [4, 5] } else { [-5, -4] };
        g.block([-5, -1], wing, [3, 4], accent);
        g.block([-4, -1], wing, [5, 5], accent);
        g.block([-4, -3], wing, [2, 2], accent);
        let x = if shut { side } else { -side };
        let y = if side > 0 { [1, 3] } else { [-3, -1] };
        g.block([x, x + 3], y, [0, 0], accent);
        g.block([x, x + 1], y, [1, 1], accent);
    }
}

/// Fygar pumped up into a ball.
fn round_fygar(g: &mut Grid, r: f32) {
    let middle = r + 0.5;
    let belly = |x: i32, y: i32, z: i32| {
        let (dy, dz) = (y as f32, z as f32 - middle + 0.3 * r);
        if x > 0 && (dy * dy + dz * dz).sqrt() < 0.58 * r { WHITE } else { GREEN }
    };
    g.ball([0.0, 0.0, middle], [r, r, r], belly);
    // The snout, with its mouth a dark line between teeth.
    let lip = (middle + 0.42 * r).round() as i32;
    g.ball([0.85 * r, 0.0, lip as f32], [3.6, 3.6, 2.4], |_, y, z| match (z - lip, y % 2) {
        (0, 0) => WHITE,
        (0, _) => BLACK,
        _ => GREEN,
    });
    let tail = -(r.round() as i32);
    g.block([tail - 2, tail + 2], [-1, 1], [1, 2], GREEN);
    for side in [-1, 1] {
        let out = (0.62 * r).round() as i32;
        fygar_eye(g, side, [(0.3 * r).round() as i32, out, (middle + 0.68 * r).round() as i32], 2.5);
        let hand = side * (0.72 * r).round() as i32;
        let z = middle.round() as i32;
        g.block([out, out + 3], [hand.min(hand + side), hand.max(hand + side)], [z - 1, z], RED);
        let y = if side > 0 { [2, 4] } else { [-4, -2] };
        g.block([1, 5], y, [0, 1], RED);
    }
}

/// Tears the back open: a dark hollow with white scraps flying out.
fn burst(g: &mut Grid, r: f32) {
    let c = [-1.1 * r, 0.0, r + 2.0];
    let hole = 0.85 * r;
    for z in 0..NZ - OZ {
        for y in -OY..NY - OY {
            for x in -OX..NX - OX {
                let d = [x as f32 - c[0], y as f32 - c[1], z as f32 - c[2]];
                let far = d.iter().map(|v| v * v).sum::<f32>().sqrt();
                // A ragged edge.
                let far = far + if (x * 7 + y * 5 + z * 3) % 4 == 0 { 0.9 } else { 0.0 };
                if far < hole {
                    if let Some(i) = Grid::at(x, y, z) {
                        g.0[i] = 0;
                    }
                } else if far < hole + 1.8 && g.get(x, y, z) != 0 {
                    g.set(x, y, z, BLACK);
                }
            }
        }
    }
    for i in 0..22 {
        let up = 0.95 - 1.9 * (i as f32 + 0.5) / 22.0;
        let (turn, flat) = (i as f32 * 2.4, (1.0 - up * up).sqrt());
        let dir = [-(turn.cos() * flat).abs(), turn.sin() * flat, up];
        let start = hole * if i % 2 == 0 { 0.75 } else { 0.95 };
        for k in 0..3 {
            let p = [0, 1, 2].map(|a| (c[a] + 3.0 * f32::from(a == 0) + dir[a] * (start + k as f32)).round() as i32);
            if p[2] >= 0 {
                g.set(p[0], p[1], p[2], WHITE);
            }
        }
    }
}

/// A boulder of a few lumps, lit from its upper left like the arcade's.
fn rock(g: &mut Grid, stage: u8, sunk: bool) {
    // Each lump: middle and size, as depth, across, height.
    let lumps: &[([f32; 3], [f32; 3])] = match stage {
        0 => &[
            ([0.0, 0.8, 6.0], [6.2, 5.2, 7.6]),
            ([0.5, -4.0, 4.2], [5.4, 4.0, 5.6]),
            ([-0.5, 5.0, 4.4], [5.0, 3.4, 5.4]),
            ([4.0, 0.5, 2.6], [3.4, 5.4, 3.8]),
            ([-4.0, -1.0, 3.0], [3.4, 5.2, 4.2]),
        ],
        1 => &[
            ([0.0, -5.0, 4.4], [5.4, 3.0, 6.4]),
            ([1.0, -2.6, 1.6], [4.6, 3.0, 2.6]),
            ([0.0, 4.4, 5.4], [5.4, 3.6, 7.6]),
            ([1.0, 2.0, 1.4], [4.6, 2.6, 2.4]),
        ],
        _ => &[
            ([1.0, -5.5, 0.8], [2.4, 1.8, 2.0]),
            ([-2.0, -1.0, 1.0], [2.6, 2.4, 2.6]),
            ([2.6, 1.0, 0.8], [2.2, 1.8, 1.8]),
            ([0.0, 5.5, 0.8], [2.6, 1.8, 2.2]),
        ],
    };
    let down = if sunk && stage == 0 { 3.0 } else { 0.0 };
    for (i, (c, r)) in lumps.iter().enumerate() {
        g.ball([c[0], c[1], c[2] - down], *r, |x, y, z| {
            let p = [x as f32, y as f32, z as f32 + down];
            let lit: f32 = [0.35, -0.45, 0.8].iter().zip(0..3).map(|(l, k)| l * (p[k] - c[k]) / r[k]).sum();
            // Dark where this lump meets another.
            let crevice = lumps.iter().enumerate().any(|(j, (c, r))| {
                let d: f32 = (0..3).map(|k| ((p[k] - c[k]) / r[k]).powi(2)).sum();
                j != i && d < 1.35
            });
            let speck = (x * 13 + y * 7 + z * 5).rem_euclid(17);
            ROCK[match () {
                () if crevice || lit < -0.12 || speck == 0 => 0,
                () if lit > 0.72 && speck < 12 => 2,
                () => 1,
            }]
        });
    }
}

fn build(pose: Pose, sprite: Option<&SpriteImage>) -> Model {
    let mut g = Grid::new();
    let size = |s: u8| [6.8, 8.6, 10.2, 10.6][usize::from(s.min(3))];
    match pose {
        Pose::Pooka(left) => pooka(&mut g, [6.5, 6.5, 5.2], if left { 2 } else { -2 }),
        Pose::Fygar { shut, flash } => fygar(&mut g, shut, if flash { WHITE } else { RED }),
        Pose::Squashed { fygar: true } => fygar(&mut g, true, RED),
        Pose::Squashed { fygar: false } => pooka(&mut g, [6.5, 6.5, 5.2], 0),
        Pose::Swollen { fygar: true, size: 0 } => fygar(&mut g, false, RED),
        Pose::Swollen { fygar, size: s } => {
            let r = size(s);
            if fygar {
                round_fygar(&mut g, r);
            } else {
                pooka(&mut g, [r, r, r * 0.92], 0);
            }
            if s >= 3 {
                burst(&mut g, r);
            }
        }
        Pose::Ghost(_) => {
            // The game's own eyes, bent around the front of a face.
            for (i, p) in sprite.iter().flat_map(|s| s.pixels.iter().enumerate()) {
                let s = sprite.expect("pixels come from it");
                let (y, z) = ((i % s.w) as i32 - s.w as i32 / 2, (s.h - 1 - i / s.w) as i32 + 3);
                if *p != 0 {
                    let x = (6.0 * (1.0 - (y as f32 / 9.0).powi(2)).max(0.0).sqrt()).round() as i32;
                    g.block([x - 5, x - 4], [y, y], [z, z], p & 0xFF_FFFF);
                }
            }
        }
        Pose::Rock { stage, sunk } => rock(&mut g, stage, sunk),
        _ => return dig_dug(g, pose),
    }
    Model { faces: g.faces() }
}

fn dig_dug(mut g: Grid, pose: Pose) -> Model {
    match pose {
        Pose::Burst => {
            // The arcade's burst: a ring of white specks.
            for i in 0..14 {
                let turn = i as f32 * 2.4;
                let up = 1.0 - 2.0 * (i as f32 + 0.5) / 14.0;
                let flat = (1.0 - up * up).sqrt();
                for r in [5.0, 6.0] {
                    let (x, y) = (turn.cos() * flat * r, turn.sin() * flat * r);
                    g.set(x.round() as i32, y.round() as i32, (up * r).round() as i32 + 7, WHITE);
                }
            }
            return Model { faces: g.faces() };
        }
        Pose::Walk(step) => {
            let swing = (f32::from(step) / f32::from(STEPS) * TAU).sin();
            legs(&mut g, step);
            body(&mut g);
            for side in [1.0, -1.0] {
                let s = -swing * side;
                arm(&mut g, side, [s * 4.0 - 0.5, 5.0, 2.6 + s.abs() * 1.2]);
            }
        }
        Pose::Dig(step) => {
            legs(&mut g, step);
            body(&mut g);
            // The drill, held in both hands ahead of the suit.
            g.block([-6, 9], [5, 5], [4, 4], RED);
            for (x, r) in [(7, 2.3f32), (8, 1.5), (9, 0.5)] {
                for y in -3..=3i32 {
                    for z in -3..=3i32 {
                        if ((y * y + z * z) as f32).sqrt() <= r {
                            g.set(x, 5 + y, 4 + z, RED);
                        }
                    }
                }
            }
            arm(&mut g, 1.0, [1.0, 5.0, 3.0]);
            g.limb([0.0, -5.0, 5.0], [4.0, -3.0, 3.0], BLUE);
            g.limb([4.0, -3.0, 3.0], [4.0, 3.0, 3.0], BLUE);
        }
        Pose::Throw => {
            leg(&mut g, 1, 3, 0);
            leg(&mut g, -1, -3, 0);
            body(&mut g);
            arm(&mut g, -1.0, [7.0, 4.0, 7.0]);
            arm(&mut g, 1.0, [-4.0, 5.0, 3.0]);
        }
        Pose::Pump(down) => {
            leg(&mut g, 1, 1, 0);
            leg(&mut g, -1, -1, 0);
            body(&mut g);
            // A stand pump: foot plate, barrel, rod and cross handle.
            let handle = if down { 4 } else { 6 };
            g.block([5, 9], [-2, 2], [0, 0], RED);
            g.block([6, 8], [-1, 1], [1, 3], RED);
            g.block([7, 7], [0, 0], [4, handle], RED);
            g.block([7, 7], [-4, 4], [handle, handle], RED);
            for (x, z) in [(10, 1), (11, 2), (12, 3), (12, 4)] {
                g.block([x, x], [0, 0], [z, z], RED);
            }
            for side in [1.0, -1.0] {
                arm(&mut g, side, [6.0, 3.0, handle as f32 - 0.5]);
            }
        }
        Pose::Startled => {
            leg(&mut g, 1, 0, 0);
            leg(&mut g, -1, 0, 0);
            body(&mut g);
            for side in [1.0, -1.0] {
                arm(&mut g, side, [0.0, 6.5, 9.0]);
            }
        }
        Pose::Caught(_) | Pose::Crushed => {
            leg(&mut g, 1, 3, 0);
            leg(&mut g, -1, -3, 0);
            body(&mut g);
            g.oval(4, -4, 4, 5.0, WHITE);
            g.oval(3, -4, 4, 5.0, WHITE);
            for side in [1.0, -1.0] {
                arm(&mut g, side, [2.0 * side, 6.0, 7.0]);
            }
        }
        _ => {}
    }
    head(&mut g, matches!(pose, Pose::Caught(_) | Pose::Crushed), pose == Pose::Startled);
    Model { faces: g.faces() }
}

/// Figures already built.
#[derive(Default)]
pub struct Figures(HashMap<Pose, Arc<Model>>);

impl Figures {
    pub fn model(&mut self, pose: Pose, sprite: &SpriteImage) -> Arc<Model> {
        self.0.entry(pose).or_insert_with(|| {
            figure_files::model(pose).unwrap_or_else(|| Arc::new(build(pose, Some(sprite))))
        }).clone()
    }
}

/// A figure standing in the world.
pub struct Figure {
    pub model: Arc<Model>,
    /// The spot he stands on, in world units.
    pub at: [f32; 3],
    /// Forward and left directions on the ground, and up, each as long as
    /// one cube.
    pub axes: [[f32; 3]; 3],
    /// Brightness of each face direction.
    pub light: [f32; 6],
    /// How much nearer to count him than he is, against the terrain, so the
    /// near edge of his tunnel doesn't hide his legs.
    pub lead: f32,
    /// Below 0, each part of it fades by its own distance.
    pub fog: f32,
    /// Colour of the light on it.
    pub tint: [f32; 3],
    /// How much darker it gets toward the ground it stands on.
    pub foot: f32,
    /// Set for shapes made anew all the time: only the last one with the
    /// same number is worth keeping.
    pub loose: Option<u8>,
}

/// Height over which `foot` fades out.
pub const FOOT: f32 = 5.0;

impl Figure {
    /// Loose shapes whose corners are already places in the world.
    pub fn loose(number: u8, model: Arc<Model>) -> Self {
        Self {
            model,
            at: [0.0; 3],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            light: [0.72, 0.96, 0.80, 0.90, 1.08, 0.5],
            lead: 0.0,
            fog: if number == 0 { -1.0 } else { 0.0 },
            tint: [1.0; 3],
            foot: 0.0,
            loose: Some(number),
        }
    }
}

/// Where and how to stand a figure.
#[derive(Clone, Copy, Debug)]
pub struct Stand {
    /// Middle of the sprite on the arcade screen.
    pub at: (f32, f32),
    /// The way it faces, as for a camera.
    pub yaw: f32,
    /// Height of the ground under it.
    pub base: f32,
    /// World units per cube.
    pub scale: f32,
    /// Move it nearer against the terrain (views from above).
    pub over_dirt: bool,
}

/// How much nearer than they are to count things standing in tunnels, so
/// the near edge of a tunnel, or the dirt, doesn't hide their feet.
pub fn lead(hf: &Heightfield, cam: &Camera, z: f32) -> f32 {
    (hf.dirt * z / cam.z.max(1.0) + 1.5).min(10.0)
}

/// Stands a character at its sprite's place, if it has a figure and is in
/// front of the camera.
pub fn place(models: &mut Figures, hf: &Heightfield, cam: &Camera, sprite: &SpriteImage, stand: Stand) -> Option<Figure> {
    let (cx, cy) = stand.at;
    let on_dirt = stand.base > hf.dirt * 0.5;
    let pose = Pose::of_sprite(sprite, cx + cy, on_dirt)?;
    let wy = cy - FIELD_TOP as f32;
    let (f, _) = cam.basis();
    let z = (cx - cam.x) * f.0 + (wy - cam.y) * f.1;
    if !(0.0..FIELD_ROWS as f32).contains(&wy) || z < 1.5 || z > cam.far {
        return None;
    }
    // Eyes in the dirt always look at you, as in the arcade; rocks show the
    // side the arcade shows, and rock to and fro before they fall.
    let yaw = match pose {
        Pose::Ghost(_) => cam.yaw + TAU / 2.0,
        Pose::Rock { .. } => TAU / 2.0 + if sprite.code == 0x1F { 0.25 } else { 0.0 },
        _ => stand.yaw,
    };
    let (s, c) = yaw.sin_cos();
    let (mut ahead, left, mut up) = ([s, -c, 0.0], [-c, -s, 0.0], [0.0, 0.0, 1.0f32]);
    let mut at = [cx, wy, stand.base];
    let lean = match pose {
        Pose::Caught(stage) => 0.35 + 0.45 * f32::from(stage),
        Pose::Swollen { size: 0, .. } => 0.3,
        _ => 0.0,
    };
    if lean > 0.0 {
        // Tips over backwards.
        let (ts, tc) = lean.sin_cos();
        (ahead, up) = (
            [ahead[0] * tc, ahead[1] * tc, ts],
            [-ahead[0] * ts, -ahead[1] * ts, tc],
        );
        at[2] += 3.0 * ts * stand.scale;
    }
    // Light from above, and from the lower left of the arcade screen.
    let fine = hf.detail.is_some();
    let lit = |n: [f32; 3]| {
        if fine {
            // The detailed dirt's light comes from the left and above.
            0.88 + 0.20 * n[2] - 0.09 * n[0] + 0.05 * n[1]
        } else {
            0.91 + 0.17 * n[2] - 0.05 * n[0] + 0.07 * n[1]
        }
    };
    let minus = |v: [f32; 3]| v.map(|k| -k);
    let light = [ahead, minus(ahead), left, minus(left), up, minus(up)].map(lit);
    let flat = if matches!(pose, Pose::Squashed { .. } | Pose::Crushed) { 0.5 } else { 1.0 };
    let tall = up.map(|v| v * flat);
    Some(Figure {
        model: match pose {
            Pose::Rock { stage, sunk } if fine => boulder::model(stage, sunk, sprite.slot),
            _ => models.model(pose, sprite),
        },
        at,
        axes: [ahead, left, tall].map(|a| a.map(|v| v * stand.scale)),
        light,
        lead: if stand.over_dirt { lead(hf, cam, z) } else { 0.0 },
        fog: fog_amount(cam, z).min(1.0),
        tint: [1.0; 3],
        foot: if fine { 0.30 } else { 0.0 },
        loose: None,
    })
}

/// Draws figures on the processor. `depth` is stored column by column.
pub fn draw(list: &[Figure], cam: &Camera, out: &mut [u32], depth: &mut [f32], w: usize, h: usize, fog: u32) {
    let (f, r) = cam.basis();
    let focal = cam.focal(w);
    for fig in list {
        // Detailed shapes have many faces, so skip those turned away.
        let cull = fig.foot > 0.0 || fig.loose.is_some();
        'faces: for face in &fig.model.faces {
            if cull {
                let axis = usize::from(face.dir / 2);
                let out = if face.dir % 2 == 0 { 1.0 } else { -1.0 };
                let c = face.corners[0];
                let part = |k: usize| fig.at[k] + (0..3).map(|a| fig.axes[a][k] * c[a]).sum::<f32>();
                let high = cam.above((part(0) - cam.x) * f.0 + (part(1) - cam.y) * f.1);
                let toward: f32 = (0..3)
                    .map(|k| {
                        let at = fig.at[k] + (0..3).map(|a| fig.axes[a][k] * c[a]).sum::<f32>();
                        fig.axes[axis][k] * ([cam.x, cam.y, high][k] - at)
                    })
                    .sum();
                if toward * out <= 0.0 {
                    continue;
                }
            }
            let mut nearest = 0.0;
            let mut points = [(0.0f32, 0.0f32); 4];
            for (p, c) in points.iter_mut().zip(face.corners) {
                let at = |k: usize| fig.at[k] + (0..3).map(|a| fig.axes[a][k] * c[a]).sum::<f32>();
                let (x, y) = (at(0) - cam.x, at(1) - cam.y);
                let z = x * f.0 + y * f.1;
                if z < 0.5 {
                    continue 'faces;
                }
                nearest += z / 4.0;
                let lateral = x * r.0 + y * r.1;
                *p = (w as f32 / 2.0 + lateral * focal / z, cam.horizon + (cam.above(z) - at(2)) * focal / z);
            }
            let mut light = fig.light[face.dir as usize];
            if fig.foot > 0.0 {
                let high = (0..3).map(|a| fig.axes[a][2] * face.corners[2][a]).sum::<f32>();
                let t = (high / FOOT).clamp(0.0, 1.0);
                light *= 1.0 - fig.foot * (1.0 - t) * (1.0 - t);
            }
            let rgb = if fig.tint == [1.0; 3] {
                scale_rgb(face.rgb, light)
            } else {
                let part = |k: usize, s: u32| (((face.rgb >> s & 0xFF) as f32 * light * fig.tint[k]).min(255.0) as u32) << s;
                part(0, 16) | part(1, 8) | part(2, 0)
            };
            let haze = if fig.fog < 0.0 { fog_amount(cam, nearest).min(1.0) } else { fig.fog };
            let rgb = mix_rgb(rgb, fog, haze);
            fill(&points, nearest - fig.lead, rgb, out, depth, w, h);
        }
    }
}

/// Fills a four-sided shape at one distance.
#[allow(clippy::too_many_arguments)]
fn fill(p: &[(f32, f32); 4], z: f32, rgb: u32, out: &mut [u32], depth: &mut [f32], w: usize, h: usize) {
    let top = p.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).max(0.0);
    let bottom = p.iter().map(|p| p.1).fold(0.0, f32::max).min(h as f32);
    for y in (top - 0.5).ceil().max(0.0) as usize..(bottom - 0.5).ceil().max(0.0) as usize {
        let sy = y as f32 + 0.5;
        let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
        for i in 0..4 {
            let (a, b) = (p[i], p[(i + 1) % 4]);
            if (a.1 <= sy) != (b.1 <= sy) {
                let x = a.0 + (sy - a.1) * (b.0 - a.0) / (b.1 - a.1);
                left = left.min(x);
                right = right.max(x);
            }
        }
        for x in (left - 0.5).ceil().max(0.0) as usize..((right - 0.5).ceil().max(0.0) as usize).min(w) {
            if z < depth[x * h + y] {
                depth[x * h + y] = z;
                out[y * w + x] = rgb;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Colours seen from his right side, one per cube, top row first.
    fn side_view(pose: Pose) -> Vec<Vec<char>> {
        let model = build(pose, None);
        (0..14)
            .rev()
            .map(|z| {
                (-5..8)
                    .map(|x| {
                        let here = |f: &&Face| {
                            f.dir == 3 && f.corners.iter().all(|c| (c[0] - x as f32).abs() < 0.6 && (c[2] - z as f32 - 0.5).abs() < 0.6)
                        };
                        let near = model.faces.iter().filter(here).min_by(|a, b| a.corners[0][1].total_cmp(&b.corners[0][1]));
                        near.map_or('.', |f| {
                            let (r, b) = ((f.rgb >> 16) & 0xFF, f.rgb & 0xFF);
                            match (r > 0x60, b > 0x60) {
                                (true, true) => 'W',
                                (false, true) => 'B',
                                (true, false) => 'R',
                                _ => '#',
                            }
                        })
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn his_head_matches_the_arcade_picture_from_the_side() {
        let seen: Vec<String> = side_view(Pose::Walk(0)).iter().map(|r| r.iter().collect()).collect();
        // Rows of arcade picture $06: knob, crown, brim, then blue face
        // behind a white helmet shell, as wide as in the game.
        assert_eq!(seen[0], "....WWW......");
        assert_eq!(seen[1], "..WWWWWW.....");
        assert_eq!(seen[3], "WWWWWWWWWWW..");
        assert!(seen[4].starts_with("WWWBBBB"), "{}", seen[4]);
        assert!(!seen[13].trim_matches('.').is_empty(), "his feet touch the ground");
    }

    #[test]
    fn every_arcade_pose_has_a_figure_and_walking_alternates_legs() {
        for code in (0x00..=0x09).chain([0x0C, 0x0D, 0x10, 0x11]).chain(0x14..=0x1C).chain([0x4C, 0x4D]) {
            assert!(!build(Pose::of(code, 0.0).unwrap(), None).faces.is_empty());
        }
        assert_eq!(Pose::of(0x66, 0.0), None);
        assert_ne!(Pose::of(0x06, 4.0), Pose::of(0x06, 12.0));
    }

    fn sprite(slot: usize, code: u8) -> SpriteImage {
        let pixels = vec![0xFF00_0000 | RED; 13 * 13];
        SpriteImage { slot, code, x: 0, y: 0, w: 13, h: 13, flip_x: false, pixels }
    }

    #[test]
    fn enemies_and_rocks_have_figures_and_scores_do_not() {
        for code in (0x20..=0x2B).chain(0x80..=0x85) {
            let s = sprite(52, code);
            let pose = Pose::of_sprite(&s, 0.0, false).unwrap();
            assert!(!build(pose, Some(&s)).faces.is_empty(), "{code:02x}");
        }
        for code in [0x1E, 0x1F, 0x74, 0x75] {
            assert!(Pose::of_sprite(&sprite(31, code), 0.0, true).is_some());
        }
        // The title screen's big letters and Dig Dug share these slots.
        assert_eq!(Pose::of_sprite(&sprite(33, 0x87), 0.0, false), None);
        assert_eq!(Pose::of_sprite(&sprite(50, 0x00), 0.0, false), None);
    }

    #[test]
    fn enemies_grow_as_they_are_pumped() {
        for fygar in [false, true] {
            let tall = |size| {
                let model = build(Pose::Swollen { fygar, size }, None);
                model.faces.iter().flat_map(|f| f.corners).map(|c| c[2]).fold(0.0, f32::max)
            };
            assert!(tall(1) < tall(2));
            assert!(tall(0) < tall(1));
        }
    }
}
