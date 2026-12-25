//! Chunky 3D "voxel" versions of the sprites, built from their own pixels.
//!
//! Every sprite picture (each animation frame and facing of Dig Dug, the
//! Pookas, Fygars, rocks, vegetables, the hose, fire...) becomes a small
//! block model: each pixel is a column of cubes through the figure. Bodies
//! are thicker in the middle and thin at the edges, bright details such as
//! eyes and goggles stand out on the front, and the back shows the body
//! colour without the face, so the figure looks right from behind too.
//! Models are cached by picture, so each is built once.
//!
//! Drawing uses the 3D views' own projection and depth buffer, so the
//! models sit in the terrain exactly where the flat cut-outs did.
use std::collections::HashMap;
use std::sync::Arc;

use crate::modes::{mix_rgb, scale_rgb, BillboardStyle, Camera, Heightfield};
use crate::scene::{Scene, SpriteImage, EYE_BLACK, FIELD_ROWS, FIELD_TOP, PLAYER_SPRITE};

/// Thickest a figure gets, in cubes, either side of its middle.
pub const MAX_HALF_DEPTH: i32 = 8;

/// Colour for holes closed in by a figure's own art (the arcade shows the
/// black tunnel through them, so they read as dark outline).
const HOLE_DARK: u32 = 0xFF_0C0C0C;

/// How far, in pixels, a pixel looks for the thickest point of the part it
/// belongs to, so arms and arrows stay thin and bodies get round.
const PART_RADIUS: i32 = 4;

/// Size of a figure against its flat cut-out.
const FIGURE_FIT: f32 = 0.9;

/// Face directions: +u (right), -u, +v (down), -v (up), +d (front), -d (back).
const NORMALS: [(i32, i32, i32); 6] = [
    (1, 0, 0),
    (-1, 0, 0),
    (0, 1, 0),
    (0, -1, 0),
    (0, 0, 1),
    (0, 0, -1),
];

/// One visible cube face of a model, in model cells.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub u: i16,
    pub v: i16,
    pub d: i16,
    pub dir: u8,
    pub rgb: u32,
}

/// A sprite turned into cubes: `w` by `h` pixels, front faces toward +d.
#[derive(Debug)]
pub struct VoxelModel {
    pub w: usize,
    pub h: usize,
    pub faces: Vec<Face>,
    pub cubes: usize,
}

fn is_bright(p: u32) -> bool {
    let (r, g, b) = ((p >> 16) & 0xFF, (p >> 8) & 0xFF, p & 0xFF);
    r.min(g).min(b) > 0xB0
}

/// Pixels in 8-connected groups, as group ids per pixel (`usize::MAX` for
/// pixels `member` rejects) and each group's size.
fn groups(w: usize, h: usize, member: &dyn Fn(usize) -> bool) -> (Vec<usize>, Vec<usize>) {
    let mut id = vec![usize::MAX; w * h];
    let mut sizes = Vec::new();
    for start in 0..w * h {
        if id[start] != usize::MAX || !member(start) {
            continue;
        }
        let g = sizes.len();
        let mut n = 0;
        let mut todo = vec![start];
        id[start] = g;
        while let Some(i) = todo.pop() {
            n += 1;
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if id[j] == usize::MAX && member(j) {
                        id[j] = g;
                        todo.push(j);
                    }
                }
            }
        }
        sizes.push(n);
    }
    (id, sizes)
}

/// The picture with holes closed in by its own art filled dark. Gaps open
/// to the edge stay empty.
fn close_holes(w: usize, h: usize, pixels: &[u32]) -> Vec<u32> {
    let mut outside = vec![false; w * h];
    let mut todo: Vec<usize> = (0..w * h)
        .filter(|&i| {
            let (x, y) = (i % w, i / w);
            x == 0 || y == 0 || x + 1 == w || y + 1 == h
        })
        .collect();
    while let Some(i) = todo.pop() {
        if outside[i] || pixels[i] != 0 {
            continue;
        }
        outside[i] = true;
        let (x, y) = (i % w, i / w);
        if x > 0 {
            todo.push(i - 1);
        }
        if x + 1 < w {
            todo.push(i + 1);
        }
        if y > 0 {
            todo.push(i - w);
        }
        if y + 1 < h {
            todo.push(i + w);
        }
    }
    pixels
        .iter()
        .zip(outside)
        .map(|(&p, out)| if p == 0 && !out { HOLE_DARK } else { p })
        .collect()
}

/// Distance of each filled pixel to the nearest empty one, in pixels
/// (3-4 chamfer, so steps of a third).
fn outline_distance(w: usize, h: usize, pixels: &[u32]) -> Vec<f32> {
    let filled = |x: i32, y: i32| {
        x >= 0
            && y >= 0
            && (x as usize) < w
            && (y as usize) < h
            && pixels[y as usize * w + x as usize] != 0
    };
    let big = 1_000i32;
    let mut dist = vec![big; w * h];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let i = y as usize * w + x as usize;
            if !filled(x, y) {
                dist[i] = 0;
                continue;
            }
            let mut best = big;
            for (dx, dy, step) in [(-1, 0, 3), (0, -1, 3), (-1, -1, 4), (1, -1, 4)] {
                let (nx, ny) = (x + dx, y + dy);
                let n = if nx < 0 || ny < 0 || nx >= w as i32 {
                    0
                } else {
                    dist[ny as usize * w + nx as usize]
                };
                best = best.min(n + step);
            }
            dist[i] = best;
        }
    }
    for y in (0..h as i32).rev() {
        for x in (0..w as i32).rev() {
            let i = y as usize * w + x as usize;
            if dist[i] == 0 {
                continue;
            }
            for (dx, dy, step) in [(1, 0, 3), (0, 1, 3), (1, 1, 4), (-1, 1, 4)] {
                let (nx, ny) = (x + dx, y + dy);
                let n = if nx < 0 || nx >= w as i32 || ny >= h as i32 {
                    0
                } else {
                    dist[ny as usize * w + nx as usize]
                };
                dist[i] = dist[i].min(n + step);
            }
        }
    }
    dist.into_iter().map(|d| d as f32 / 3.0).collect()
}

impl VoxelModel {
    /// Builds the model of one picture (`0` pixels are empty).
    ///
    /// Each pixel becomes a column of cubes through the figure. A pixel's
    /// depth follows a rounded cross-section of the part it belongs to: a
    /// body about as deep as it is wide, a one-pixel arm or arrow only two
    /// cubes deep. Small bright spots and eye black (eyes, goggles, teeth)
    /// stand one cube proud of the front. The back shows the same picture
    /// without those spots, so a figure keeps its colours from behind.
    pub fn build(w: usize, h: usize, pixels: &[u32]) -> Self {
        let pixels = close_holes(w, h, pixels);
        let filled_count = pixels.iter().filter(|&&p| p != 0).count().max(1);

        // Details (eyes, mouths, goggles): eye black; small bright groups;
        // and small same-colour groups closed in by the rest of the figure.
        // A white body or a belt that reaches the outline is body.
        let small = |n: usize| n * 8 <= filled_count;
        let (bright_id, bright_sizes) = groups(w, h, &|i| pixels[i] != 0 && is_bright(pixels[i]));
        let mut same_id = vec![usize::MAX; w * h];
        let mut same_info: Vec<(usize, bool)> = Vec::new(); // (size, touches the outline)
        for start in 0..w * h {
            if pixels[start] == 0 || same_id[start] != usize::MAX {
                continue;
            }
            let g = same_info.len();
            let colour = pixels[start];
            let (mut n, mut edge) = (0, false);
            let mut todo = vec![start];
            same_id[start] = g;
            while let Some(i) = todo.pop() {
                n += 1;
                let (x, y) = ((i % w) as i32, (i / w) as i32);
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        edge = true;
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if pixels[j] == 0 {
                        edge = true;
                    } else if pixels[j] == colour && same_id[j] == usize::MAX {
                        same_id[j] = g;
                        todo.push(j);
                    }
                }
            }
            same_info.push((n, edge));
        }
        let detail: Vec<bool> = (0..w * h)
            .map(|i| {
                if pixels[i] == 0 {
                    return false;
                }
                let (n, edge) = same_info[same_id[i]];
                pixels[i] == EYE_BLACK
                    || (bright_id[i] != usize::MAX && small(bright_sizes[bright_id[i]]))
                    || (!edge && small(n))
            })
            .collect();

        // Back colours: details take the colour of the nearest plain pixel.
        let mut back = vec![0u32; w * h];
        let mut todo = std::collections::VecDeque::new();
        for i in 0..w * h {
            if pixels[i] != 0 && !detail[i] {
                back[i] = pixels[i];
                todo.push_back(i);
            }
        }
        while let Some(i) = todo.pop_front() {
            let (x, y) = (i % w, i / w);
            let mut near = Vec::with_capacity(4);
            if x > 0 {
                near.push(i - 1);
            }
            if x + 1 < w {
                near.push(i + 1);
            }
            if y > 0 {
                near.push(i - w);
            }
            if y + 1 < h {
                near.push(i + w);
            }
            for j in near {
                if pixels[j] != 0 && back[j] == 0 {
                    back[j] = back[i];
                    todo.push_back(j);
                }
            }
        }

        // Rounded depth: distance to the outline against the thickest point
        // nearby (the part's own radius).
        let dist = outline_distance(w, h, &pixels);
        let mut half = vec![0i32; w * h];
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let i = y as usize * w + x as usize;
                if pixels[i] == 0 {
                    continue;
                }
                let mut radius = dist[i];
                for dy in -PART_RADIUS..=PART_RADIUS {
                    for dx in -PART_RADIUS..=PART_RADIUS {
                        let (nx, ny) = (x + dx, y + dy);
                        if nx >= 0
                            && ny >= 0
                            && nx < w as i32
                            && ny < h as i32
                            && dx * dx + dy * dy <= PART_RADIUS * PART_RADIUS
                        {
                            radius = radius.max(dist[ny as usize * w + nx as usize]);
                        }
                    }
                }
                let t = (dist[i] / radius).min(1.0);
                let round = (1.0 - (1.0 - t) * (1.0 - t)).sqrt();
                half[i] = (radius * 0.95 * round)
                    .round()
                    .clamp(1.0, MAX_HALF_DEPTH as f32) as i32;
            }
        }

        let span = |x: i32, y: i32| -> Option<(i32, i32)> {
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                return None;
            }
            let i = y as usize * w + x as usize;
            if pixels[i] == 0 {
                return None;
            }
            let front = if detail[i] { half[i] + 1 } else { half[i] };
            Some((-half[i], front))
        };
        let occupied = |x: i32, y: i32, d: i32| span(x, y).is_some_and(|(b, f)| d >= b && d < f);

        let mut faces = Vec::new();
        let mut cubes = 0;
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let Some((back_d, front_d)) = span(x, y) else {
                    continue;
                };
                let i = y as usize * w + x as usize;
                let p = pixels[i];
                let back_rgb = back[i];
                for d in back_d..front_d {
                    cubes += 1;
                    for (dir, &(nu, nv, nd)) in NORMALS.iter().enumerate() {
                        if occupied(x + nu, y + nv, d + nd) {
                            continue;
                        }
                        let rgb = match dir {
                            4 => p,
                            5 => back_rgb,
                            // Sides take the front colour near the front and
                            // the back colour behind the middle.
                            _ if d >= 0 => p,
                            _ => back_rgb,
                        };
                        faces.push(Face {
                            u: x as i16,
                            v: y as i16,
                            d: d as i16,
                            dir: dir as u8,
                            rgb: rgb & 0xFF_FFFF,
                        });
                    }
                }
            }
        }
        Self { w, h, faces, cubes }
    }
}

/// Models already built, by picture.
#[derive(Default)]
pub struct VoxelCache {
    models: HashMap<u64, Arc<VoxelModel>>,
}

fn picture_key(w: usize, h: usize, pixels: &[u32]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64 ^ ((w as u64) << 32 | h as u64);
    for &p in pixels {
        hash = (hash ^ u64::from(p)).wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

impl VoxelCache {
    pub fn model(&mut self, spr: &SpriteImage) -> Arc<VoxelModel> {
        let key = picture_key(spr.w, spr.h, &spr.pixels);
        if self.models.len() > 2048 {
            self.models.clear();
        }
        self.models
            .entry(key)
            .or_insert_with(|| Arc::new(VoxelModel::build(spr.w, spr.h, &spr.pixels)))
            .clone()
    }

    pub fn len(&self) -> usize {
        self.models.len()
    }

    pub fn is_empty(&self) -> bool {
        self.models.is_empty()
    }
}

/// Which way the models face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Facing {
    /// Fronts toward the bottom of the arcade screen, like the original
    /// art; turning the camera shows their sides and backs.
    Fixed,
    /// Fronts turned toward the camera (first-person, so enemies coming
    /// along a side tunnel aren't seen edge-on).
    TowardCamera,
    /// Front toward this camera-style yaw (0 = up the arcade screen): Dig Dug
    /// in third person faces where he walks, so the camera sees his back.
    Yaw(f32),
}

/// Fills a convex polygon at one depth, behind-tested against `depth`
/// (column-major, `x * h + y`).
#[allow(clippy::too_many_arguments)]
fn fill_polygon(
    pts: &[(f32, f32)],
    z: f32,
    rgb: u32,
    out: &mut [u32],
    depth: &mut [f32],
    w: usize,
    h: usize,
) {
    let y_min = pts
        .iter()
        .map(|p| p.1)
        .fold(f32::INFINITY, f32::min)
        .max(0.0);
    let y_max = pts
        .iter()
        .map(|p| p.1)
        .fold(f32::NEG_INFINITY, f32::max)
        .min(h as f32);
    if y_min >= y_max {
        return;
    }
    let n = pts.len();
    let mut y = y_min.floor() as usize;
    while (y as f32) < y_max {
        let sy = y as f32 + 0.5;
        let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            if (a.1 <= sy && b.1 > sy) || (b.1 <= sy && a.1 > sy) {
                let x = a.0 + (sy - a.1) * (b.0 - a.0) / (b.1 - a.1);
                left = left.min(x);
                right = right.max(x);
            }
        }
        if left < right {
            let x0 = (left + 0.5).floor().max(0.0) as usize;
            let x1 = ((right + 0.5).floor().max(0.0) as usize).min(w);
            for x in x0..x1 {
                let di = x * h + y;
                if z < depth[di] {
                    depth[di] = z;
                    out[y * w + x] = rgb;
                }
            }
        }
        y += 1;
    }
}

/// Draws the sprites as voxel models, placed and sized like
/// `modes::draw_billboards` (same `style`, `skip` and between-tick offsets).
#[allow(clippy::too_many_arguments)]
pub fn draw_voxel_sprites(
    scene: &Scene,
    hf: &Heightfield,
    cam: &Camera,
    out: &mut [u32],
    depth: &mut [f32],
    w: usize,
    h: usize,
    style: &BillboardStyle,
    skip: &dyn Fn(&SpriteImage) -> bool,
    offsets: &[(f32, f32)],
    fog: u32,
    facing: &dyn Fn(&SpriteImage) -> Facing,
    cache: &mut VoxelCache,
) {
    let (f, r) = cam.basis();
    let focal = cam.focal(w);
    let cam_pos = (cam.x, cam.y, cam.z);
    for (index, spr) in scene.sprites.iter().enumerate() {
        if skip(spr) || spr.is_message() {
            continue;
        }
        let stood_up;
        let spr = if style.upright_player && spr.slot == PLAYER_SPRITE {
            stood_up = spr.upright_player();
            &stood_up
        } else {
            spr
        };
        let (cx, cy) = spr.center();
        let (ox, oy) = offsets.get(index).copied().unwrap_or((0.0, 0.0));
        let (cx, cy) = (cx + ox, cy + oy);
        if cy < FIELD_TOP as f32 || cy >= (FIELD_TOP + FIELD_ROWS) as f32 {
            continue;
        }
        let wy = cy - FIELD_TOP as f32;
        let zf_center = (cx - cam.x) * f.0 + (wy - cam.y) * f.1;
        if zf_center < 1.5 || zf_center > cam.far {
            continue;
        }
        // A touch smaller than the cut-outs, so a figure fits inside the
        // 16-pixel-wide tunnel with its walls showing either side.
        let s = style.scale.min(style.max_height / spr.h.max(1) as f32) * FIGURE_FIT;
        // Figures stand on the tunnel floor. One out in the dirt (a rock
        // still buried, an enemy ghosting through) sits half sunk into it,
        // so it neither floats on top nor disappears.
        let base = if hf.terrain_height(cx, wy) >= hf.dirt * 0.5 {
            (hf.dirt - spr.h as f32 * s * 0.5).max(0.0)
        } else {
            0.0
        };
        // Model axes in the world: `a` across the picture, `b` out of its front.
        let (a, b) = match facing(spr) {
            Facing::Fixed => ((1.0, 0.0), (0.0, 1.0)),
            Facing::TowardCamera => (r, (-f.0, -f.1)),
            Facing::Yaw(yaw) => {
                let (sn, cs) = yaw.sin_cos();
                // Front along the yaw; the picture's right to the left of
                // that, so seen from behind its left is on the left.
                ((-cs, -sn), (sn, -cs))
            }
        };
        // A figure turned toward a close camera (first person, pumping an
        // enemy right in front) would poke into the eye: keep its front a
        // little way off by sliding it back along the view.
        let (cx, wy, zf_center) = if matches!(facing(spr), Facing::TowardCamera) {
            let reach = (MAX_HALF_DEPTH + 1) as f32 * s;
            let push = (3.0 + reach - zf_center).max(0.0);
            (cx + f.0 * push, wy + f.1 * push, zf_center + push)
        } else {
            (cx, wy, zf_center)
        };
        let fog_t = ((zf_center - cam.fog_start) / (cam.far - cam.fog_start))
            .max(0.0)
            .powf(1.4);
        let model = cache.model(spr);
        let half_w = model.w as f32 / 2.0;
        let mh = model.h as f32;
        // Model cell corner (u, v, d) to world.
        let world = |u: f32, v: f32, d: f32| -> (f32, f32, f32) {
            let du = (u - half_w) * s;
            let dd = d * s;
            (
                cx + a.0 * du + b.0 * dd,
                wy + a.1 * du + b.1 * dd,
                base + (mh - v) * s,
            )
        };
        let project = |p: (f32, f32, f32)| -> Option<(f32, f32, f32)> {
            let rel = (p.0 - cam.x, p.1 - cam.y);
            let zf = rel.0 * f.0 + rel.1 * f.1;
            if zf < 0.5 {
                return None;
            }
            let lat = rel.0 * r.0 + rel.1 * r.1;
            Some((
                w as f32 / 2.0 + lat / zf * focal,
                cam.horizon + (cam.z - p.2) / zf * focal,
                zf,
            ))
        };
        for face in &model.faces {
            let (nu, nv, nd) = NORMALS[face.dir as usize];
            // Face normal in the world (v points down the picture).
            let n = (
                a.0 * nu as f32 + b.0 * nd as f32,
                a.1 * nu as f32 + b.1 * nd as f32,
                -(nv as f32),
            );
            let (u, v, d) = (face.u as f32, face.v as f32, face.d as f32);
            let centre = world(
                u + 0.5 + nu as f32 * 0.5,
                v + 0.5 + nv as f32 * 0.5,
                d + 0.5 + nd as f32 * 0.5,
            );
            let to_cam = (
                cam_pos.0 - centre.0,
                cam_pos.1 - centre.1,
                cam_pos.2 - centre.2,
            );
            if n.0 * to_cam.0 + n.1 * to_cam.1 + n.2 * to_cam.2 <= 0.0 {
                continue;
            }
            // The face's four corners: fix the normal's axis, sweep the others.
            let corners: [(f32, f32, f32); 4] = match face.dir {
                0 | 1 => {
                    let x = u + if nu > 0 { 1.0 } else { 0.0 };
                    [
                        (x, v, d),
                        (x, v + 1.0, d),
                        (x, v + 1.0, d + 1.0),
                        (x, v, d + 1.0),
                    ]
                }
                2 | 3 => {
                    let y = v + if nv > 0 { 1.0 } else { 0.0 };
                    [
                        (u, y, d),
                        (u + 1.0, y, d),
                        (u + 1.0, y, d + 1.0),
                        (u, y, d + 1.0),
                    ]
                }
                _ => {
                    let z = d + if nd > 0 { 1.0 } else { 0.0 };
                    [
                        (u, v, z),
                        (u + 1.0, v, z),
                        (u + 1.0, v + 1.0, z),
                        (u, v + 1.0, z),
                    ]
                }
            };
            let mut pts = [(0.0f32, 0.0f32); 4];
            let mut zsum = 0.0;
            let mut visible = true;
            for (i, &(cu, cv, cd)) in corners.iter().enumerate() {
                match project(world(cu, cv, cd)) {
                    Some((sx, sy, zf)) => {
                        pts[i] = (sx, sy);
                        zsum += zf;
                    }
                    None => visible = false,
                }
            }
            if !visible {
                continue;
            }
            // Light from above and a little from the front.
            let light = match face.dir {
                3 => 1.08,
                2 => 0.5,
                4 => 1.0,
                5 => 0.82,
                _ => 0.7,
            };
            let shaded = scale_rgb(face.rgb, light);
            let rgb = if fog_t > 0.0 {
                mix_rgb(shaded, fog, fog_t)
            } else {
                shaded
            };
            fill_polygon(&pts, zsum / 4.0, rgb, out, depth, w, h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc(size: usize) -> Vec<u32> {
        let c = size as i32 / 2;
        (0..size * size)
            .map(|i| {
                let (x, y) = ((i % size) as i32 - c, (i / size) as i32 - c);
                if x * x + y * y <= c * c {
                    0xFF_CC2020
                } else {
                    0
                }
            })
            .collect()
    }

    #[test]
    fn bodies_are_thicker_in_the_middle_than_at_the_edge() {
        let px = disc(16);
        let m = VoxelModel::build(16, 16, &px);
        let front_at = |u: i16, v: i16| {
            m.faces
                .iter()
                .filter(|f| f.dir == 4 && f.u == u && f.v == v)
                .map(|f| f.d)
                .max()
        };
        let middle = front_at(8, 8).unwrap();
        let edge = front_at(8, 1).unwrap();
        assert!(middle > edge, "middle {middle} edge {edge}");
        assert!(m.cubes > 256);
    }

    #[test]
    fn eyes_stand_out_in_front_and_the_back_shows_the_body_colour() {
        let plain = VoxelModel::build(16, 16, &disc(16));
        let mut px = disc(16);
        px[6 * 16 + 6] = 0xFF_FFFFFF;
        let m = VoxelModel::build(16, 16, &px);
        let front = |m: &VoxelModel| {
            m.faces
                .iter()
                .find(|f| f.dir == 4 && f.u == 6 && f.v == 6)
                .unwrap()
                .d
        };
        assert_eq!(front(&m), front(&plain) + 1);
        let eye_back = m
            .faces
            .iter()
            .find(|f| f.dir == 5 && f.u == 6 && f.v == 6)
            .unwrap();
        assert_eq!(eye_back.rgb, 0xCC2020);
    }

    #[test]
    fn a_white_body_is_body_and_its_back_stays_white() {
        // A white disc with a dark-blue belt across it: the white is the
        // body, and the belt reaches the outline, so it is body too.
        let mut px: Vec<u32> = disc(16)
            .into_iter()
            .map(|p| if p != 0 { 0xFF_DEDEDE } else { 0 })
            .collect();
        for x in 0..16 {
            if px[10 * 16 + x] != 0 {
                px[10 * 16 + x] = 0xFF_2040C0;
            }
        }
        let m = VoxelModel::build(16, 16, &px);
        let back = m
            .faces
            .iter()
            .find(|f| f.dir == 5 && f.u == 8 && f.v == 5)
            .unwrap();
        assert_eq!(back.rgb, 0xDEDEDE);
        let band_back = m
            .faces
            .iter()
            .find(|f| f.dir == 5 && f.u == 8 && f.v == 10)
            .unwrap();
        assert_eq!(band_back.rgb, 0x2040C0);
    }

    #[test]
    fn bodies_are_round_and_thin_parts_stay_thin() {
        // A 14-wide disc with a one-pixel stick poking out to the right.
        let (w, h) = (24, 16);
        let mut px = vec![0u32; w * h];
        for y in 0..16i32 {
            for x in 0..16i32 {
                if (x - 7) * (x - 7) + (y - 7) * (y - 7) <= 49 {
                    px[y as usize * w + x as usize] = 0xFF_CC2020;
                }
            }
        }
        for x in 15..24 {
            px[7 * w + x] = 0xFF_CC2020;
        }
        let m = VoxelModel::build(w, h, &px);
        let depth_at = |u: i16, v: i16| {
            let front = m
                .faces
                .iter()
                .filter(|f| f.dir == 4 && f.u == u && f.v == v)
                .map(|f| f.d)
                .max()
                .unwrap();
            let back = m
                .faces
                .iter()
                .filter(|f| f.dir == 5 && f.u == u && f.v == v)
                .map(|f| f.d)
                .min()
                .unwrap();
            front - back + 1
        };
        // About as deep as wide in the middle.
        assert!(depth_at(7, 7) >= 10, "middle depth {}", depth_at(7, 7));
        assert!(depth_at(21, 7) <= 2, "stick depth {}", depth_at(21, 7));
    }

    #[test]
    fn holes_closed_in_by_the_art_are_filled_dark() {
        let mut px = disc(16);
        px[8 * 16 + 8] = 0;
        let m = VoxelModel::build(16, 16, &px);
        assert!(m
            .faces
            .iter()
            .any(|f| f.dir == 4 && f.u == 8 && f.v == 8 && f.rgb == HOLE_DARK & 0xFF_FFFF));
    }

    #[test]
    fn a_small_closed_in_mark_is_a_face_detail_not_on_the_back() {
        let mut px = disc(16);
        for x in 6..10 {
            px[11 * 16 + x] = 0xFF_401060;
        }
        let m = VoxelModel::build(16, 16, &px);
        let back = m
            .faces
            .iter()
            .find(|f| f.dir == 5 && f.u == 7 && f.v == 11)
            .unwrap();
        assert_eq!(back.rgb, 0xCC2020);
    }

    #[test]
    fn the_cache_builds_each_picture_once() {
        let spr = SpriteImage {
            slot: 50,
            code: 0x20,
            x: 0,
            y: 0,
            w: 16,
            h: 16,
            pixels: disc(16),
        };
        let mut cache = VoxelCache::default();
        let a = cache.model(&spr);
        let b = cache.model(&spr);
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn filled_polygons_respect_the_depth_buffer() {
        let (w, h) = (20, 20);
        let mut out = vec![0u32; w * h];
        let mut depth = vec![f32::INFINITY; w * h];
        depth[10 * h + 10] = 1.0;
        fill_polygon(
            &[(2.0, 2.0), (18.0, 2.0), (18.0, 18.0), (2.0, 18.0)],
            5.0,
            0xABCDEF,
            &mut out,
            &mut depth,
            w,
            h,
        );
        assert_eq!(out[5 * w + 5], 0xABCDEF);
        assert_eq!(out[10 * w + 10], 0);
        assert_eq!(depth[5 * h + 5], 5.0);
    }
}
