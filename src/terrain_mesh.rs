//! Turns the terrain's height map into flat tops and upright walls for the
//! graphics card. Colours are not part of the mesh: the shader looks them up
//! by world position, so the mesh only changes when heights do.
use crate::detail::{smoothed, Detail, CHUNK, CHUNKS_X, CHUNKS_Y, D, FINE_ROWS, FINE_W, TALL};
use crate::modes::Heightfield;
use crate::scene::{FIELD_ROWS, W};

/// Floats per corner: position (3), outward direction (3), kind, owner.
pub const FLOATS: usize = 8;
pub const TOP: f32 = 0.0;
/// A wall across the x axis; `owner` is the column of the cell it belongs to.
pub const WALL_X: f32 = 1.0;
/// A wall across the y axis; `owner` is the row of the cell it belongs to.
pub const WALL_Y: f32 = 2.0;
/// Added to a wall's kind when it shows the dirt's own speckles.
pub const SPECKLED: f32 = 2.0;
/// How far the world carries on past the field, beyond any camera's reach.
const EDGE: i32 = 2600;

/// Side of the pieces a curved world is made of, in world units. Straight
/// pieces this small stay within a hundredth of a unit of the curve.
pub const PIECE: f32 = 4.0;

/// Where to cut a side from `a` to `b` for a curved world: always at the same
/// places in the world, so that neighbours meet. Pieces grow far outside.
fn cuts(a: f32, b: f32, out: &mut Vec<f32>) {
    out.clear();
    out.push(a);
    let mut at = a;
    loop {
        let size = match at.max(-at - PIECE) {
            far if far >= 1024.0 => 128.0,
            far if far >= 256.0 => 16.0,
            _ => PIECE,
        };
        at = ((at / size).floor() + 1.0) * size;
        if at >= b {
            break;
        }
        out.push(at);
    }
    out.push(b);
}

/// Height of any cell, including the mirrored earth beyond the field.
fn height(hf: &Heightfield, x: i32, y: i32) -> f32 {
    if y < 0 {
        return 0.0;
    }
    let row = (y as usize).min(FIELD_ROWS - 1) * W;
    if x >= 0 && x < W as i32 && y < FIELD_ROWS as i32 {
        hf.height[row + x as usize]
    } else {
        // Outside heights are the same all along a row.
        hf.outside_height[row]
    }
}

struct Mesh<'a> {
    hf: &'a Heightfield,
    out: Vec<f32>,
    /// Four corners to a piece, rather than six.
    shared: bool,
    /// Room to work in, for `quad`.
    cuts: [Vec<f32>; 2],
}

impl Mesh<'_> {
    /// Two triangles from corners given as (position, outward direction). The
    /// shader nudges corners outward by a sliver of a pixel to close seams.
    fn quad(&mut self, corners: [([f32; 3], [f32; 3]); 4], kind: f32, owner: i32) {
        if !self.hf.curved {
            return self.piece(corners, kind, owner);
        }
        // Corner 1 is along one side from corner 0, and corner 2 along the
        // other. A wall's upright side needs no cuts: it stays straight.
        let (first, last) = (corners[0].0, corners[3].0);
        let along = |from: usize, to: usize| (0..2).find(|k| corners[from].0[*k] != corners[to].0[*k]);
        let (mut us, mut vs) = (std::mem::take(&mut self.cuts[0]), std::mem::take(&mut self.cuts[1]));
        let (u, v) = (along(0, 1), along(0, 2));
        for (axis, list) in [(u, &mut us), (v, &mut vs)] {
            match axis {
                Some(k) => cuts(first[k], last[k], list),
                None => {
                    list.clear();
                    list.extend([0.0, 1.0]);
                }
            }
        }
        for b in vs.windows(2) {
            for a in us.windows(2) {
                let mut part = corners;
                for (i, (p, _)) in part.iter_mut().enumerate() {
                    if let Some(k) = u {
                        p[k] = a[i % 2];
                    }
                    if let Some(k) = v {
                        p[k] = b[i / 2];
                    }
                }
                self.piece(part, kind, owner);
            }
        }
        self.cuts = [us, vs];
    }

    fn piece(&mut self, corners: [([f32; 3], [f32; 3]); 4], kind: f32, owner: i32) {
        let order: &[usize] = if self.shared { &[0, 1, 2, 3] } else { &[0, 1, 2, 2, 1, 3] };
        for &i in order {
            let (p, d) = corners[i];
            self.out.extend_from_slice(&p);
            self.out.extend_from_slice(&d);
            self.out.extend_from_slice(&[kind, owner as f32]);
        }
    }

    fn top(&mut self, x0: i32, x1: i32, y0: i32, y1: i32, z: f32) {
        let c = |x: i32, y: i32, dx, dy| ([x as f32, y as f32, z], [dx, dy, 0.0]);
        let corners = [c(x0, y0, -1.0, -1.0), c(x1, y0, 1.0, -1.0), c(x0, y1, -1.0, 1.0), c(x1, y1, 1.0, 1.0)];
        self.quad(corners, TOP, 0);
    }

    /// The wall between cells `at - 1` and `at` along `from..to`.
    fn wall(&mut self, kind: f32, at: i32, from: i32, to: i32, before: f32, after: f32) {
        let (owner, low, high) = if before > after {
            (at - 1, after, before)
        } else {
            (at, before, after)
        };
        let speckled = (high - self.hf.dirt).abs() < 0.01;
        let c = |along: i32, z: f32, da: f32, dz: f32| {
            let (a, b) = (at as f32, along as f32);
            if kind == WALL_X {
                ([a, b, z], [0.0, da, dz])
            } else {
                ([b, a, z], [da, 0.0, dz])
            }
        };
        let corners = [c(from, high, -1.0, 1.0), c(to, high, 1.0, 1.0), c(from, low, -1.0, -1.0), c(to, low, 1.0, -1.0)];
        self.quad(corners, if speckled { kind + SPECKLED } else { kind }, owner);
    }

    /// Joins up wall pieces along one line of cell borders.
    fn walls(&mut self, kind: f32, at: i32, len: i32) {
        let hf = self.hf;
        let pair = |i: i32| {
            if kind == WALL_X {
                (height(hf, at - 1, i), height(hf, at, i))
            } else {
                (height(hf, i, at - 1), height(hf, i, at))
            }
        };
        let mut start = 0;
        for i in 1..=len {
            let p = pair(start);
            if i == len || pair(i) != p {
                if (p.0 - p.1).abs() > 0.01 {
                    self.wall(kind, at, start, i, p.0, p.1);
                }
                start = i;
            }
        }
    }
}

impl Mesh<'_> {
    /// The world beyond the field: bands of rows to the left and right. Each
    /// cell counts as `cubes` owners.
    fn beyond(&mut self, cubes: i32) {
        let (w, rows) = (W as i32, FIELD_ROWS as i32);
        let hf = self.hf;
        self.top(-EDGE, w + EDGE, -EDGE, 0, 0.0);
        self.top(-EDGE, w + EDGE, rows, rows + EDGE, height(hf, -1, rows));
        let mut start = 0;
        for y in 0..=rows {
            let (before, after) = (height(hf, -1, y - 1), height(hf, -1, y));
            for (a, b) in [(-EDGE, 0), (w, w + EDGE)] {
                if y > start && (y == rows || before != after) {
                    self.top(a, b, start, y, before);
                }
                if (before - after).abs() > 0.01 {
                    let from = self.out.len();
                    self.wall(WALL_Y, y, a, b, before, after);
                    for corner in self.out[from..].chunks_mut(FLOATS) {
                        // The small cube at the wall, not the cell's first.
                        let last = if before > after { cubes - 1 } else { 0 };
                        corner[FLOATS - 1] = corner[FLOATS - 1] * cubes as f32 + last as f32;
                    }
                }
            }
            if before != after {
                start = y;
            }
        }
    }
}

/// Builds the whole world as triangles, `FLOATS` numbers per corner.
pub fn build(hf: &Heightfield) -> Vec<f32> {
    let mut m = Mesh { hf, out: Vec::new(), shared: false, cuts: Default::default() };
    let (w, rows) = (W as i32, FIELD_ROWS as i32);
    // Tops: runs of equal height along a row, joined with the row above.
    let mut open: Vec<(i32, i32, i32, f32)> = Vec::new();
    for y in 0..=rows {
        let mut runs = Vec::new();
        let mut x0 = 0;
        for x in 1..=w {
            if y < rows && (x == w || height(hf, x, y) != height(hf, x0, y)) {
                runs.push((x0, x, y, height(hf, x0, y)));
                x0 = x;
            }
        }
        for &(a, b, y0, z) in &open {
            match runs.iter_mut().find(|r| (r.0, r.1, r.3) == (a, b, z)) {
                Some(r) => r.2 = y0,
                None => m.top(a, b, y0, y, z),
            }
        }
        open = runs;
    }
    for x in 0..=w {
        m.walls(WALL_X, x, rows);
    }
    for y in 0..=rows {
        m.walls(WALL_Y, y, w);
    }
    m.beyond(1);
    m.out
}

/// One chunk of the detailed dirt as triangles, in the same form. Owners are
/// rows and columns of small cubes, and walls count as `SPECKLED` when they
/// are tall enough to show the stony pattern. There are four corners to a
/// piece, to draw in the order 0, 1, 2, 2, 1, 3. `far` leaves small bumps out,
/// where they would be smaller than a pixel.
pub fn build_fine(detail: &Detail, hf: &Heightfield, chunk: usize, far: bool) -> Vec<f32> {
    const SIDE: usize = CHUNK * D;
    let (cx, cy) = (chunk % CHUNKS_X, chunk / CHUNKS_X);
    let (x0, y0) = ((cx * SIDE) as i32, (cy * SIDE) as i32);
    let (x1, y1) = (x0 + SIDE as i32, y0 + SIDE as i32);
    let at = |x: i32, y: i32| {
        if x >= 0 && y >= 0 && x < FINE_W as i32 && y < FINE_ROWS as i32 {
            let h = detail.height[y as usize * FINE_W + x as usize];
            if far { smoothed(h, hf.dirt) } else { h }
        } else if y < 0 {
            0.0
        } else {
            hf.outside_height[(y as usize / D).min(FIELD_ROWS - 1) * W]
        }
    };
    let mut m = Mesh { hf, out: Vec::new(), shared: true, cuts: Default::default() };
    let unit = 1.0 / D as f32;
    // Tops, joined up as in `build`.
    let mut open: Vec<(i32, i32, i32, f32)> = Vec::new();
    let mut runs: Vec<(i32, i32, i32, f32)> = Vec::new();
    for y in y0..=y1 {
        runs.clear();
        if y < y1 {
            let mut start = x0;
            for x in x0 + 1..=x1 {
                if x == x1 || at(x, y) != at(start, y) {
                    runs.push((start, x, y, at(start, y)));
                    start = x;
                }
            }
        }
        // Both lists go from left to right.
        let mut next = 0;
        for &(a, b, top, z) in &open {
            while next < runs.len() && runs[next].0 < a {
                next += 1;
            }
            match runs.get_mut(next) {
                Some(r) if (r.0, r.1, r.3) == (a, b, z) => r.2 = top,
                _ => {
                    let c = |x: i32, y: i32, dx, dy| ([x as f32 * unit, y as f32 * unit, z], [dx, dy, 0.0]);
                    m.quad([c(a, top, -1.0, -1.0), c(b, top, 1.0, -1.0), c(a, y, -1.0, 1.0), c(b, y, 1.0, 1.0)], TOP, 0);
                }
            }
        }
        std::mem::swap(&mut open, &mut runs);
    }
    let mut walls = |kind: f32, line: i32, from: i32, to: i32| {
        let pair = |i: i32| if kind == WALL_X { (at(line - 1, i), at(line, i)) } else { (at(i, line - 1), at(i, line)) };
        let mut start = from;
        for i in from + 1..=to {
            let p = pair(start);
            if i == to || pair(i) != p {
                if p.0 != p.1 {
                    let (owner, low, high) = if p.0 > p.1 { (line - 1, p.1, p.0) } else { (line, p.0, p.1) };
                    let c = |along: i32, z: f32, da: f32, dz: f32| {
                        let (a, b) = (line as f32 * unit, along as f32 * unit);
                        if kind == WALL_X { ([a, b, z], [0.0, da, dz]) } else { ([b, a, z], [da, 0.0, dz]) }
                    };
                    let corners = [c(start, high, -1.0, 1.0), c(i, high, 1.0, 1.0), c(start, low, -1.0, -1.0), c(i, low, 1.0, -1.0)];
                    m.quad(corners, if high - low > TALL { kind + SPECKLED } else { kind }, owner);
                }
                start = i;
            }
        }
    };
    // Each chunk has the walls on its left and top; the last ones all four.
    for x in x0..x1 + i32::from(cx + 1 == CHUNKS_X) {
        walls(WALL_X, x, y0, y1);
    }
    for y in y0..y1 + i32::from(cy + 1 == CHUNKS_Y) {
        walls(WALL_Y, y, x0, x1);
    }
    m.out
}

/// The earth beyond the field, for the detailed dirt.
pub fn build_beyond(hf: &Heightfield) -> Vec<f32> {
    let mut m = Mesh { hf, out: Vec::new(), shared: true, cuts: Default::default() };
    m.beyond(D as i32);
    m.out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Area of all tops, and of all walls, inside the field.
    fn areas(mesh: &[f32], corners: usize) -> (f32, f32) {
        let (mut tops, mut walls) = (0.0, 0.0);
        for q in mesh.chunks(FLOATS * corners) {
            let p = |i: usize| &q[i * FLOATS..i * FLOATS + 3];
            let side = |a: usize, b: usize| (0..3).map(|k| (p(a)[k] - p(b)[k]).abs()).sum::<f32>();
            // Corners 0, 1 and 2 of the quad.
            let area = side(0, 1) * side(0, 2);
            let inside = (0..corners).all(|i| (0.0..=W as f32).contains(&p(i)[0]) && (0.0..=FIELD_ROWS as f32).contains(&p(i)[1]));
            match (inside, q[6] == TOP) {
                (false, _) => {}
                (true, true) => tops += area,
                (true, false) => walls += area,
            }
        }
        (tops, walls)
    }

    #[test]
    fn a_pit_has_every_cell_covered_once_and_four_walls() {
        let mut hf = Heightfield::new();
        hf.height.fill(hf.dirt);
        hf.outside_height.fill(hf.dirt);
        for y in 50..60 {
            for x in 40..70 {
                hf.height[y * W + x] = 0.0;
            }
        }
        let (tops, walls) = areas(&build(&hf), 6);
        assert_eq!(tops, (W * FIELD_ROWS) as f32);
        // Plus the sky edge above row 0, where the dirt drops to nothing.
        assert_eq!(walls, (2.0 * (30.0 + 10.0) + W as f32) * hf.dirt);
    }

    #[test]
    fn detailed_dirt_is_covered_once_and_closed() {
        let mut hf = Heightfield::new();
        hf.build(&crate::scene::synthetic_scene(), false, 6.0);
        hf.detail = Some(Box::default());
        hf.refine();
        let detail = hf.detail.as_ref().unwrap();
        for far in [false, true] {
            let mesh: Vec<f32> = (0..CHUNKS_X * CHUNKS_Y).flat_map(|c| build_fine(detail, &hf, c, far)).collect();
            let (tops, walls) = areas(&mesh, 4);
            assert!((tops - (W * FIELD_ROWS) as f32).abs() < 1.0, "{tops}");
            // Every step between neighbours needs a wall just as tall.
            let at = |x: usize, y: usize| {
                let h = detail.height[y * FINE_W + x];
                if far { smoothed(h, hf.dirt) } else { h }
            };
            let mut steps = 0.0f64;
            for y in 0..FINE_ROWS {
                let beside = hf.outside_height[y / D * W];
                for x in 0..FINE_W {
                    let left = if x > 0 { at(x - 1, y) } else { beside };
                    let above = if y > 0 { at(x, y - 1) } else { 0.0 };
                    let right = if x + 1 == FINE_W { (at(x, y) - beside).abs() } else { 0.0 };
                    let below = if y + 1 == FINE_ROWS { (at(x, y) - hf.dirt).abs() } else { 0.0 };
                    steps += f64::from((at(x, y) - left).abs() + (at(x, y) - above).abs() + right + below);
                }
            }
            let steps = steps as f32 / D as f32;
            assert!((walls - steps).abs() < steps * 1e-3, "{walls} {steps}");
            // Few enough to draw hundreds of times a second.
            let pieces = mesh.len() / FLOATS / 4;
            println!("{pieces} pieces");
            assert!(pieces < if far { 60_000 } else { 160_000 }, "{pieces}");
        }
    }

    #[test]
    fn a_curved_world_is_the_same_one_in_small_pieces() {
        let mut hf = Heightfield::new();
        hf.build(&crate::scene::synthetic_scene(), false, 6.0);
        hf.detail = Some(Box::default());
        hf.refine();
        let fine = |hf: &Heightfield| -> Vec<f32> {
            let detail = hf.detail.as_ref().unwrap();
            (0..CHUNKS_X * CHUNKS_Y).flat_map(|c| build_fine(detail, hf, c, false)).collect()
        };
        let flat = (areas(&build(&hf), 6), areas(&fine(&hf), 4));
        hf.curved = true;
        let (plain, detailed) = (build(&hf), fine(&hf));
        let curved = (areas(&plain, 6), areas(&detailed, 4));
        for (a, b) in [(flat.0, curved.0), (flat.1, curved.1)] {
            assert!((a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < a.1 * 1e-3, "{a:?} {b:?}");
        }
        for (mesh, corners) in [(plain, 6), (detailed, 4), (build_beyond(&hf), 4)] {
            assert!(mesh.len() / FLOATS / corners < 200_000, "{}", mesh.len() / FLOATS / corners);
            for q in mesh.chunks(FLOATS * corners) {
                let at = |i: usize, k: usize| q[i * FLOATS + k];
                if (0..corners).all(|i| at(i, 0).abs() <= 256.0 && at(i, 1).abs() <= 256.0) {
                    assert!((0..2).all(|k| (at(0, k) - at(1, k)).abs() <= PIECE && (at(0, k) - at(2, k)).abs() <= PIECE));
                }
            }
        }
    }

    #[test]
    fn flat_ground_needs_few_triangles() {
        assert!(build(&Heightfield::new()).len() / FLOATS / 6 < 10);
    }
}
