//! Dig Dug as a solid voxel figure for the 3D views.
//!
//! The figure is modelled by hand after the arcade art, one cube per arcade
//! pixel: seen from the side it has the same outline and colours as the
//! game's own picture. Helmet, face, suit, arms, legs and tools are separate
//! solid parts, so he can walk, dig, throw, pump and turn.
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;

use crate::modes::{fog_amount, mix_rgb, scale_rgb, Camera, Heightfield};
use crate::scene::{SpriteImage, FIELD_ROWS, FIELD_TOP};

const WHITE: u32 = 0xDEDEDE;
const BLUE: u32 = 0x0068DE;
const BLACK: u32 = 0x050505;
const RED: u32 = 0xFF0000;

/// Grid size: `x` forward, `y` to his left, `z` up.
const NX: i32 = 26;
const NY: i32 = 19;
const NZ: i32 = 20;
/// Grid cell of the spot on the ground he turns around.
const OX: i32 = 9;
const OY: i32 = 9;
const OZ: i32 = 1;

/// Face directions: +x, -x, +y, -y, +z, -z.
const NORMALS: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// Steps in a full walking cycle.
const STEPS: u8 = 8;

/// What he is doing, taken from the arcade picture code.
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
}

impl Pose {
    /// The pose for an arcade picture, `walked` pixels into his path. None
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

fn build(pose: Pose) -> Model {
    let mut g = Grid::new();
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
        Pose::Caught(_) => {
            leg(&mut g, 1, 3, 0);
            leg(&mut g, -1, -3, 0);
            body(&mut g);
            g.oval(4, -4, 4, 5.0, WHITE);
            g.oval(3, -4, 4, 5.0, WHITE);
            for side in [1.0, -1.0] {
                arm(&mut g, side, [2.0 * side, 6.0, 7.0]);
            }
        }
    }
    head(&mut g, matches!(pose, Pose::Caught(_)), pose == Pose::Startled);
    Model { faces: g.faces() }
}

/// Figures already built.
#[derive(Default)]
pub struct Figures(HashMap<Pose, Arc<Model>>);

impl Figures {
    pub fn model(&mut self, pose: Pose) -> Arc<Model> {
        self.0.entry(pose).or_insert_with(|| Arc::new(build(pose))).clone()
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
    pub distance: f32,
    /// How much nearer to count him than he is, against the terrain, so the
    /// near edge of his tunnel doesn't hide his legs.
    pub lead: f32,
    pub fog: f32,
}

/// Stands Dig Dug at the sprite's place. `yaw` is the way he faces, as for a
/// camera.
pub fn place(
    models: &mut Figures,
    hf: &Heightfield,
    cam: &Camera,
    sprite: &SpriteImage,
    (cx, cy): (f32, f32),
    yaw: f32,
) -> Option<Figure> {
    let pose = Pose::of(sprite.code as u8, cx + cy)?;
    let wy = cy - FIELD_TOP as f32;
    let (f, _) = cam.basis();
    let z = (cx - cam.x) * f.0 + (wy - cam.y) * f.1;
    if !(0.0..FIELD_ROWS as f32).contains(&wy) || z < 1.5 || z > cam.far {
        return None;
    }
    let (s, c) = yaw.sin_cos();
    let (mut ahead, left, mut up) = ([s, -c, 0.0], [-c, -s, 0.0], [0.0, 0.0, 1.0f32]);
    let mut at = [cx, wy, 0.0];
    if let Pose::Caught(stage) = pose {
        // Tips over backwards, a little further each time.
        let (ts, tc) = (0.35 + 0.45 * f32::from(stage)).sin_cos();
        (ahead, up) = (
            [ahead[0] * tc, ahead[1] * tc, ts],
            [-ahead[0] * ts, -ahead[1] * ts, tc],
        );
        at[2] = 3.0 * ts;
    }
    // Light from above, and from the lower left of the arcade screen.
    let lit = |n: [f32; 3]| 0.91 + 0.17 * n[2] - 0.05 * n[0] + 0.07 * n[1];
    let minus = |v: [f32; 3]| v.map(|k| -k);
    Some(Figure {
        model: models.model(pose),
        at,
        axes: [ahead, left, up],
        light: [ahead, minus(ahead), left, minus(left), up, minus(up)].map(lit),
        distance: z,
        lead: (hf.dirt * z / cam.z.max(1.0) + 1.5).min(10.0),
        fog: fog_amount(cam, z).min(1.0),
    })
}

/// Draws figures on the processor. `depth` is stored column by column.
pub fn draw(list: &[Figure], cam: &Camera, out: &mut [u32], depth: &mut [f32], w: usize, h: usize, fog: u32) {
    let (f, r) = cam.basis();
    let focal = cam.focal(w);
    let mut touched = Vec::new();
    for fig in list {
        for face in &fig.model.faces {
            let mut nearest = 0.0;
            let mut points = [(0.0f32, 0.0f32); 4];
            for (p, c) in points.iter_mut().zip(face.corners) {
                let at = |k: usize| fig.at[k] + (0..3).map(|a| fig.axes[a][k] * c[a]).sum::<f32>();
                let (x, y) = (at(0) - cam.x, at(1) - cam.y);
                let z = (x * f.0 + y * f.1).max(0.3);
                nearest += z / 4.0;
                let lateral = x * r.0 + y * r.1;
                *p = (w as f32 / 2.0 + lateral * focal / z, cam.horizon + (cam.z - at(2)) * focal / z);
            }
            let rgb = mix_rgb(scale_rgb(face.rgb, fig.light[face.dir as usize]), fog, fig.fog);
            fill(&points, nearest - fig.lead, rgb, out, depth, &mut touched, w, h);
        }
        // Other sprites compare with his true distance.
        touched.sort_unstable();
        touched.dedup();
        for i in touched.drain(..) {
            depth[i] += fig.lead;
        }
    }
}

/// Fills a four-sided shape at one distance and notes the pixels it drew.
#[allow(clippy::too_many_arguments)]
fn fill(p: &[(f32, f32); 4], z: f32, rgb: u32, out: &mut [u32], depth: &mut [f32], touched: &mut Vec<usize>, w: usize, h: usize) {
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
                touched.push(x * h + y);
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
        let model = build(pose);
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
        for code in (0x00..=0x09).chain([0x0C, 0x0D, 0x10, 0x11]).chain(0x14..=0x1B).chain([0x4C, 0x4D]) {
            assert!(!build(Pose::of(code, 0.0).unwrap()).faces.is_empty());
        }
        assert_eq!(Pose::of(0x66, 0.0), None);
        assert_ne!(Pose::of(0x06, 4.0), Pose::of(0x06, 12.0));
    }
}
