//! Turns the terrain's height map into flat tops and upright walls for the
//! graphics card. Colours are not part of the mesh: the shader looks them up
//! by world position, so the mesh only changes when heights do.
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
}

impl Mesh<'_> {
    /// Two triangles from corners given as (position, outward direction). The
    /// shader nudges corners outward by a sliver of a pixel to close seams.
    fn quad(&mut self, corners: [([f32; 3], [f32; 3]); 4], kind: f32, owner: i32) {
        for i in [0, 1, 2, 2, 1, 3] {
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

/// Builds the whole world as triangles, `FLOATS` numbers per corner.
pub fn build(hf: &Heightfield) -> Vec<f32> {
    let mut m = Mesh { hf, out: Vec::new() };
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
    // The world beyond the field: bands of rows to the left and right.
    m.top(-EDGE, w + EDGE, -EDGE, 0, 0.0);
    m.top(-EDGE, w + EDGE, rows, rows + EDGE, height(hf, -1, rows));
    let mut start = 0;
    for y in 0..=rows {
        let (before, after) = (height(hf, -1, y - 1), height(hf, -1, y));
        for (a, b) in [(-EDGE, 0), (w, w + EDGE)] {
            if y > start && (y == rows || before != after) {
                m.top(a, b, start, y, before);
            }
            if (before - after).abs() > 0.01 {
                m.wall(WALL_Y, y, a, b, before, after);
            }
        }
        if before != after {
            start = y;
        }
    }
    m.out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Area of all tops, and of all walls, inside the field.
    fn areas(mesh: &[f32]) -> (f32, f32) {
        let (mut tops, mut walls) = (0.0, 0.0);
        for q in mesh.chunks(FLOATS * 6) {
            let p = |i: usize| &q[i * FLOATS..i * FLOATS + 3];
            let side = |a: usize, b: usize| (0..3).map(|k| (p(a)[k] - p(b)[k]).abs()).sum::<f32>();
            // Corners 0, 1 and 2 of the quad.
            let area = side(0, 1) * side(0, 2);
            let inside = (0..6).all(|i| (0.0..=W as f32).contains(&p(i)[0]) && (0.0..=FIELD_ROWS as f32).contains(&p(i)[1]));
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
        let (tops, walls) = areas(&build(&hf));
        assert_eq!(tops, (W * FIELD_ROWS) as f32);
        // Plus the sky edge above row 0, where the dirt drops to nothing.
        assert_eq!(walls, (2.0 * (30.0 + 10.0) + W as f32) * hf.dirt);
    }

    #[test]
    fn flat_ground_needs_few_triangles() {
        assert!(build(&Heightfield::new()).len() / FLOATS / 6 < 10);
    }
}
