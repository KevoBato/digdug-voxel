//! The detailed figures: MagicaVoxel files in `assets/figures`, built into
//! the program. They have four cubes for each one of `figures`' own grid, on
//! the same axes and turning point.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use crate::figures::{Face, Model, Pose, NORMALS};
use crate::modes::scale_rgb;

/// Cubes along one cube of the hand-built figures.
const DETAIL: i32 = 4;
/// Grid cell of the turning point, on the ground.
const ORIGIN: [i32; 3] = [18 * DETAIL, 18 * DETAIL, DETAIL];
/// How far a rock set in the dirt is lowered.
const SUNK: i32 = 3 * DETAIL;

macro_rules! file {
    ($name:literal) => {{
        const FILE: &[u8] = include_bytes!(concat!("../assets/figures/", $name, ".vox"));
        FILE
    }};
}

const WALK: [&[u8]; 8] = [
    file!("digdug_walk_0"), file!("digdug_walk_1"), file!("digdug_walk_2"), file!("digdug_walk_3"),
    file!("digdug_walk_4"), file!("digdug_walk_5"), file!("digdug_walk_6"), file!("digdug_walk_7"),
];
const DRILL: [&[u8]; 8] = [
    file!("digdug_drill_0"), file!("digdug_drill_1"), file!("digdug_drill_2"), file!("digdug_drill_3"),
    file!("digdug_drill_4"), file!("digdug_drill_5"), file!("digdug_drill_6"), file!("digdug_drill_7"),
];

/// The file for a pose, or None for the eyes, which come from the game's ROM.
fn file(pose: Pose) -> Option<&'static [u8]> {
    Some(match pose {
        Pose::Walk(step) => WALK[usize::from(step) % 8],
        Pose::Dig(step) => DRILL[usize::from(step) % 8],
        Pose::Throw => file!("digdug_throw"),
        Pose::Pump(false) => file!("digdug_pump_up"),
        Pose::Pump(true) => file!("digdug_pump_down"),
        Pose::Startled => file!("digdug_startled"),
        Pose::Caught(_) | Pose::Crushed => file!("digdug_caught"),
        Pose::Burst => file!("digdug_burst"),
        Pose::Pooka(true) => file!("pooka_walk_1"),
        Pose::Pooka(false) | Pose::Squashed { fygar: false } | Pose::Swollen { fygar: false, size: 0 } => {
            file!("pooka_walk_0")
        }
        Pose::Fygar { flash: true, .. } => file!("fygar_fire_warning"),
        Pose::Fygar { shut: true, .. } | Pose::Squashed { fygar: true } => file!("fygar_mouth_shut"),
        Pose::Fygar { .. } | Pose::Swollen { fygar: true, size: 0 } => file!("fygar_mouth_open"),
        Pose::Swollen { fygar: false, size: 1 } => file!("pooka_inflated_1"),
        Pose::Swollen { fygar: false, size: 2 } => file!("pooka_inflated_2"),
        Pose::Swollen { fygar: false, .. } => file!("pooka_inflated_3"),
        Pose::Swollen { fygar: true, size: 1 } => file!("fygar_inflated_1"),
        Pose::Swollen { fygar: true, size: 2 } => file!("fygar_inflated_2"),
        Pose::Swollen { fygar: true, .. } => file!("fygar_inflated_3"),
        Pose::Rock { stage: 0, .. } => file!("rock_whole"),
        Pose::Rock { stage: 1, .. } => file!("rock_split"),
        Pose::Rock { .. } => file!("rock_rubble"),
        Pose::Ghost(_) => return None,
    })
}

/// The cubes in a file: grid cell and colour.
fn read(file: &[u8]) -> Option<Vec<([i32; 3], u32)>> {
    let word = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize);
    let (mut cubes, mut palette): (&[u8], &[u8]) = (&[], &[]);
    // "VOX ", version and the MAIN chunk's header come before the parts.
    let mut at = 20;
    while at < file.len() {
        let size = word(at + 4)?;
        let part = file.get(at + 12..at + 12 + size)?;
        match &file[at..at + 4] {
            b"XYZI" => cubes = part.get(4..)?,
            b"RGBA" => palette = part,
            _ => {}
        }
        at += 12 + size;
    }
    cubes
        .chunks_exact(4)
        .map(|c| {
            let ink = palette.get((usize::from(c[3]).checked_sub(1)?) * 4..)?.get(..3)?;
            let rgb = ink.iter().fold(0, |rgb, v| rgb << 8 | u32::from(*v));
            Some(([0, 1, 2].map(|k| i32::from(c[k]) - ORIGIN[k]), rgb))
        })
        .collect()
}

fn build(pose: Pose) -> Option<Model> {
    let mut cubes = read(file(pose)?)?;
    if let Pose::Rock { stage: 0, sunk: true } = pose {
        cubes.iter_mut().for_each(|c| c.0[2] -= SUNK);
        cubes.retain(|c| c.0[2] >= 0);
    }
    Some(Model { faces: Cells::new(&cubes)?.faces() })
}

/// Every pose with a file.
fn poses() -> Vec<Pose> {
    let mut all: Vec<Pose> = (0..8).flat_map(|s| [Pose::Walk(s), Pose::Dig(s)]).collect();
    all.extend([Pose::Throw, Pose::Pump(false), Pose::Pump(true), Pose::Startled, Pose::Burst]);
    all.extend((0..3).map(Pose::Caught));
    all.extend([Pose::Crushed, Pose::Pooka(true), Pose::Pooka(false)]);
    for fygar in [false, true] {
        all.push(Pose::Squashed { fygar });
        all.extend((0..4).map(|size| Pose::Swollen { fygar, size }));
        all.extend([false, true].map(|flash| Pose::Fygar { shut: fygar, flash }));
        all.extend((0..3).map(|stage| Pose::Rock { stage, sunk: fygar }));
    }
    all
}

static MODELS: LazyLock<HashMap<Pose, Arc<Model>>> = LazyLock::new(|| {
    let poses = poses();
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    std::thread::scope(|scope| {
        let parts: Vec<_> = poses
            .chunks(poses.len().div_ceil(threads))
            .map(|part| scope.spawn(|| part.iter().filter_map(|p| Some((*p, Arc::new(build(*p)?)))).collect::<Vec<_>>()))
            .collect();
        parts.into_iter().flat_map(|part| part.join().expect("figure files are sound")).collect()
    })
});

/// Prepares every figure in the background, so none holds up a frame when it
/// first appears.
pub fn prepare() {
    std::thread::spawn(|| LazyLock::force(&MODELS));
}

pub fn model(pose: Pose) -> Option<Arc<Model>> {
    MODELS.get(&pose).cloned()
}

/// The figure's box of cells, with an empty border. Colours have their top
/// byte set; `OUTSIDE` marks empty cells the outside reaches.
struct Cells {
    low: [i32; 3],
    size: [i32; 3],
    cells: Vec<u32>,
}

const OUTSIDE: u32 = 1;

impl Cells {
    fn new(cubes: &[([i32; 3], u32)]) -> Option<Self> {
        let edge = |k: usize| Some((cubes.iter().map(|c| c.0[k]).min()?, cubes.iter().map(|c| c.0[k]).max()?));
        let edges = [edge(0)?, edge(1)?, edge(2)?];
        let (low, size) = (edges.map(|e| e.0 - 1), edges.map(|e| e.1 - e.0 + 3));
        let mut grid = Self { low, size, cells: vec![0; size.iter().product::<i32>() as usize] };
        for (p, rgb) in cubes {
            let i = grid.index(*p)?;
            grid.cells[i] = rgb | 0xFF00_0000;
        }
        // The files hold only a shell. Finding what the outside reaches keeps
        // the faces of the hollow inside from being drawn.
        let mut next = vec![low];
        grid.cells[0] = OUTSIDE;
        while let Some(p) = next.pop() {
            for n in NORMALS {
                let q = add(p, n);
                if let Some(i) = grid.index(q).filter(|i| grid.cells[*i] == 0) {
                    grid.cells[i] = OUTSIDE;
                    next.push(q);
                }
            }
        }
        Some(grid)
    }

    fn index(&self, p: [i32; 3]) -> Option<usize> {
        let q = [0, 1, 2].map(|k| p[k] - self.low[k]);
        (0..3)
            .all(|k| (0..self.size[k]).contains(&q[k]))
            .then(|| ((q[2] * self.size[1] + q[1]) * self.size[0] + q[0]) as usize)
    }

    fn get(&self, p: [i32; 3]) -> u32 {
        self.index(p).map_or(OUTSIDE, |i| self.cells[i])
    }

    /// The colour of a cube's face, or None if it cannot be seen.
    fn face(&self, p: [i32; 3], dir: usize) -> Option<u32> {
        let rgb = self.get(p);
        let front = add(p, NORMALS[dir]);
        if rgb <= OUTSIDE || self.get(front) != OUTSIDE {
            return None;
        }
        // The files' colours have their own shading, so corners are only a
        // little darker.
        let around = NORMALS.iter().enumerate().filter(|(d, n)| d / 2 != dir / 2 && self.get(add(front, **n)) > OUTSIDE);
        Some(scale_rgb(rgb & 0xFF_FFFF, 1.0 - 0.04 * around.count() as f32))
    }

    fn faces(&self) -> Vec<Face> {
        let mut out = Vec::new();
        for dir in 0..6 {
            // Along `a`, equal neighbours join into one face, no longer than
            // a cube of the hand-built figures.
            let (a, b, n) = ((dir / 2 + 1) % 3, (dir / 2 + 2) % 3, dir / 2);
            for i in 0..self.size[n] {
                for j in 0..self.size[b] {
                    let cell = |k: i32| {
                        let mut p = self.low;
                        (p[n], p[b], p[a]) = (p[n] + i, p[b] + j, p[a] + k);
                        p
                    };
                    let mut k = 0;
                    while k < self.size[a] {
                        let Some(rgb) = self.face(cell(k), dir) else {
                            k += 1;
                            continue;
                        };
                        let start = cell(k);
                        let mut long = 1;
                        while long < DETAIL && self.face(cell(k + long), dir) == Some(rgb) {
                            long += 1;
                        }
                        k += long;
                        let corner = |da: i32, db: i32| {
                            let mut c = start;
                            c[n] += i32::from(dir % 2 == 0);
                            c[a] += da;
                            c[b] += db;
                            // The turning point is the middle of a big cube.
                            let c = c.map(|v| v as f32 / DETAIL as f32);
                            [c[0] - 0.5, c[1] - 0.5, c[2]]
                        };
                        let corners = [corner(0, 0), corner(long, 0), corner(long, 1), corner(0, 1)];
                        out.push(Face { corners, dir: dir as u8, rgb });
                    }
                }
            }
        }
        out
    }
}

fn add(p: [i32; 3], n: [i32; 3]) -> [i32; 3] {
    [p[0] + n[0], p[1] + n[1], p[2] + n[2]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pose_but_the_eyes_has_a_file_standing_on_the_ground() {
        for pose in poses() {
            let model = model(pose).unwrap_or_else(|| panic!("{pose:?}"));
            assert!((500..60_000).contains(&model.faces.len()), "{pose:?}: {} faces", model.faces.len());
            let low = model.faces.iter().flat_map(|f| f.corners).map(|c| c[2]).fold(f32::INFINITY, f32::min);
            let floats = pose == Pose::Burst;
            assert!(low == 0.0 || floats, "{pose:?} starts at {low}");
        }
        assert!(model(Pose::Ghost(0x28)).is_none());
    }

    #[test]
    fn the_hollow_inside_has_no_faces() {
        // A shell of 3x3x3 cubes around one empty cell.
        let shell: Vec<_> = (0..27)
            .map(|i| [i % 3, i / 3 % 3, i / 9])
            .filter(|p| *p != [1, 1, 1])
            .map(|p| (p, 0x808080))
            .collect();
        let faces = Cells::new(&shell).unwrap().faces();
        assert_eq!(faces.len(), 6 * 3, "each side is three strips");
    }
}
