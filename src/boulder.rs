//! The rocks in small cubes: broken faces, cracks, chips, and pieces that
//! come away. Used with the detailed dirt; `figures` has the plain ones.
use std::sync::{Arc, OnceLock};

use crate::detail::chance;
use crate::figures::{Face, Model};
use crate::modes::scale_rgb;

/// Small cubes along one arcade pixel.
const FINE: i32 = 3;
const NX: i32 = 17 * FINE;
const NY: i32 = 23 * FINE;
const NZ: i32 = 17 * FINE;
/// The rock's shades from the arcade, dark to light, with steps between.
const SHADES: [[f32; 3]; 5] = [
    [38.0, 17.0, 2.0],
    [71.0, 33.0, 0.0],
    [151.0, 71.0, 0.0],
    [172.0, 108.0, 32.0],
    [196.0, 163.0, 84.0],
];

type V3 = [f32; 3];

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: V3) -> V3 {
    let long = dot(v, v).sqrt().max(1e-4);
    v.map(|k| k / long)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Smooth noise in three directions, 0 to 1.
fn noise(p: V3, size: f32, seed: u32) -> f32 {
    let p = p.map(|v| v / size);
    let low = p.map(f32::floor);
    let t = [0, 1, 2].map(|k| smooth(p[k] - low[k]));
    let mut sum = 0.0;
    for corner in 0..8 {
        let d = [corner & 1, corner >> 1 & 1, corner >> 2 & 1];
        let part: f32 = (0..3).map(|k| if d[k] == 1 { t[k] } else { 1.0 - t[k] }).product();
        sum += part * chance(low[0] as i32 + d[0], low[1] as i32 + d[1] * 57 + (low[2] as i32 + d[2]) * 3571, seed);
    }
    sum
}

/// One block of stone: a rounded lump cut flat by several planes.
struct Lump {
    at: V3,
    size: V3,
    cuts: Vec<(V3, f32)>,
}

impl Lump {
    fn new(at: V3, size: V3, cuts: usize, seed: u32) -> Self {
        let cuts = (0..cuts as i32)
            .map(|n| {
                let c = |k| chance(n, k, seed) * 2.0 - 1.0;
                (unit([c(0), c(1), 0.2 + c(2)]), 0.76 + 0.18 * chance(n, 3, seed))
            })
            .collect();
        Self { at, size, cuts }
    }

    /// The same without the cuts.
    fn round(&self, p: V3) -> f32 {
        // The fourth root of fourth powers: between a ball and a box.
        let q = [0, 1, 2].map(|k| ((p[k] - self.at[k]) / self.size[k]).powi(2));
        0.5 * dot(q, q).sqrt().sqrt() + 0.5 * (q[0] + q[1] + q[2]).sqrt()
    }

    /// Below 1 inside, growing outward.
    fn far(&self, p: V3) -> f32 {
        let q = [0, 1, 2].map(|k| (p[k] - self.at[k]) / self.size[k]);
        self.cuts.iter().fold(self.round(p), |far, (n, d)| far.max(dot(q, *n) / d))
    }
}

/// How many different shapes there are.
const KINDS: usize = 3;

/// The rock for a sprite slot, at one stage. The first call makes them all,
/// so that none has to be made in the middle of a game.
pub fn model(stage: u8, sunk: bool, slot: usize) -> Arc<Model> {
    static ALL: OnceLock<Vec<Arc<Model>>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let wanted: Vec<(u8, bool, u8)> = (0..KINDS as u8)
            .flat_map(|kind| [(0, false, kind), (0, true, kind), (1, false, kind), (2, false, kind)])
            .collect();
        std::thread::scope(|scope| {
            let jobs: Vec<_> = wanted.iter().map(|&(s, d, k)| scope.spawn(move || Arc::new(build(s, d, k)))).collect();
            jobs.into_iter().map(|j| j.join().expect("making rocks")).collect()
        })
    });
    let shape = match (stage, sunk) {
        (0, false) => 0,
        (0, true) => 1,
        (1, _) => 2,
        _ => 3,
    };
    all[slot % KINDS * 4 + shape].clone()
}

/// A rock at one stage (whole, split, rubble), set in the dirt or not.
/// `kind` picks between a few shapes.
fn build(stage: u8, sunk: bool, kind: u8) -> Model {
    let seed = 700 + u32::from(kind) * 31;
    let mut lumps = Vec::new();
    match stage {
        0 => {
            for (n, (at, size)) in [
                ([0.0, 0.6, 5.6], [6.4, 5.6, 8.2]),
                ([0.6, -4.4, 3.8], [5.8, 4.2, 6.4]),
                ([-0.4, 5.2, 4.0], [5.4, 3.8, 6.2]),
                ([4.0, 0.4, 2.4], [3.6, 5.8, 4.4]),
                ([-4.0, -1.0, 2.8], [3.6, 5.4, 4.8]),
            ]
            .into_iter()
            .enumerate()
            {
                lumps.push(Lump::new(at, size, 6, seed + n as u32));
            }
        }
        1 => {
            for (n, (at, size)) in [
                ([0.0, -5.0, 4.4], [5.6, 3.3, 6.8]),
                ([1.0, -2.8, 1.4], [4.6, 2.8, 2.6]),
                ([0.0, 4.6, 5.2], [5.6, 3.9, 8.0]),
                ([1.0, 2.2, 1.2], [4.4, 2.4, 2.4]),
            ]
            .into_iter()
            .enumerate()
            {
                lumps.push(Lump::new(at, size, 8, seed + 10 + n as u32));
            }
        }
        _ => {
            for n in 0..19 {
                let c = |k| chance(n, k, seed + 20);
                let r = 0.55 + 1.9 * c(0) * c(0);
                let at = [(c(1) - 0.5) * 9.0, (c(2) - 0.5) * 15.0, r * 0.55];
                lumps.push(Lump::new(at, [r * (0.9 + 0.5 * c(3)), r * (0.9 + 0.5 * c(4)), r], 7, seed + 40 + n as u32));
            }
        }
    }
    if stage == 1 {
        // Chips between the halves.
        for n in 0..9 {
            let c = |k| chance(n, k, seed + 90);
            let r = 0.45 + 0.6 * c(0);
            lumps.push(Lump::new([(c(1) - 0.3) * 9.0, (c(2) - 0.5) * 6.0, r * 0.5], [r; 3], 5, seed + 100 + n as u32));
        }
    }
    let down = if sunk && stage == 0 { 2.6 } else { 0.0 };
    // Cracks follow bent planes through the rock.
    let cracks: Vec<(V3, f32)> = (0..if stage == 0 { 3 } else { 1 })
        .map(|n| {
            let c = |k| chance(n, k, seed + 60) * 2.0 - 1.0;
            (unit([c(0), c(1) * 1.4, c(2) * 0.5]), c(3) * 3.0)
        })
        .collect();
    // Chips knocked off the outside.
    let chips: Vec<(V3, f32)> = (0..if stage == 2 { 0 } else { 9 })
        .map(|n| {
            let c = |k| chance(n, k, seed + 80);
            let turn = c(0) * std::f32::consts::TAU;
            ([turn.cos() * 6.6, turn.sin() * 8.4, 2.0 + 10.0 * c(1)], 1.2 + 1.5 * c(2))
        })
        .collect();

    let place = |x: i32, y: i32, z: i32| {
        [(x - NX / 2) as f32 / FINE as f32, (y - NY / 2) as f32 / FINE as f32, z as f32 / FINE as f32 + 0.17]
    };
    let smallest = lumps.iter().flat_map(|l| l.size).fold(9.0, f32::min);
    let at = |x: i32, y: i32, z: i32| ((z * NY + y) * NX + x) as usize;
    // 0 is air; otherwise which kind of surface, plus one.
    let mut grid = vec![0u8; (NX * NY * NZ) as usize];
    for z in 0..NZ {
        for y in 0..NY {
            for x in 0..NX {
                let p = place(x, y, z);
                let q = [p[0], p[1], p[2] + down];
                // Air well outside, and solid stone well inside, need no care.
                let rough = lumps.iter().map(|l| l.round(q)).fold(9.0, f32::min);
                if rough > 1.0 + 1.0 / smallest {
                    continue;
                }
                if lumps.iter().any(|l| l.far(q) < 1.0 - 2.6 / l.size[0].min(l.size[1]).min(l.size[2])) {
                    grid[at(x, y, z)] = 1;
                    continue;
                }
                let bent = [
                    q[0] + 1.3 * (noise(q, 2.6, seed + 1) - 0.5),
                    q[1] + 1.3 * (noise(q, 2.6, seed + 2) - 0.5),
                    q[2] + 1.0 * (noise(q, 2.6, seed + 3) - 0.5),
                ];
                let mut far = [9.0f32, 9.0];
                for lump in &lumps {
                    let f = lump.far(bent);
                    if f < far[0] {
                        far = [f, far[0]];
                    } else if f < far[1] {
                        far[1] = f;
                    }
                }
                if far[0] > 1.0 {
                    continue;
                }
                let skin = 1.0 - far[0];
                let chipped = chips.iter().any(|(c, r)| {
                    let d = [0, 1, 2].map(|k| q[k] - c[k]);
                    dot(d, d) < (r + 0.7 * (noise(q, 1.2, seed + 5) - 0.5)).powi(2)
                });
                if chipped {
                    continue;
                }
                let near_chip = chips.iter().any(|(c, r)| {
                    let d = [0, 1, 2].map(|k| q[k] - c[k]);
                    dot(d, d) < (r + 0.75).powi(2)
                });
                let bend = 2.4 * (noise(q, 3.4, seed + 6) - 0.5) + 0.8 * (noise(q, 1.1, seed + 7) - 0.5);
                let crack = cracks.iter().map(|(n, d)| (dot(q, *n) - d + bend).abs()).fold(9.0, f32::min);
                // Cracks are cut in, and stay dark inside.
                let wide = 0.30 * noise(q, 3.0, seed + 8) - 0.02;
                if stage != 2 && crack < wide && skin < 0.16 {
                    continue;
                }
                grid[at(x, y, z)] = if stage != 2 && crack < wide + 0.17 {
                    2
                } else if near_chip {
                    3
                } else if far[1] < 1.10 && far[1] - far[0] < 0.05 && lumps.len() < 9 {
                    // Where two blocks meet.
                    2
                } else {
                    1
                };
            }
        }
    }
    let get = |x: i32, y: i32, z: i32| {
        let inside = (0..NX).contains(&x) && (0..NY).contains(&y) && (0..NZ).contains(&z);
        if inside { grid[at(x, y, z)] } else { 0 }
    };
    let mut faces = Vec::new();
    for z in 0..NZ {
        for y in 0..NY {
            for x in 0..NX {
                let what = get(x, y, z);
                if what == 0 {
                    continue;
                }
                let bare = |dir: usize| {
                    let d = 1 - 2 * (dir as i32 % 2);
                    let mut c = [x, y, z];
                    c[dir / 2] += d;
                    get(c[0], c[1], c[2]) == 0
                };
                // Nobody sees the underside.
                if !(0..5).any(bare) {
                    continue;
                }
                // Which way the surface leans here, and how closed in it is.
                let (mut lean, mut full) = ([0.0f32; 3], 0);
                for dz in -2..=2 {
                    for dy in -2..=2 {
                        for dx in -2..=2 {
                            if get(x + dx, y + dy, z + dz) != 0 {
                                full += 1;
                                lean = [lean[0] - dx as f32, lean[1] - dy as f32, lean[2] - dz as f32];
                            }
                        }
                    }
                }
                let lean = unit(lean);
                let closed = ((full as f32 / 125.0) - 0.45).max(0.0) * 1.9;
                let p = place(x, y, z);
                let grain = chance(x + y * 91, z, seed + 9) - 0.5;
                let bands = noise(p, 2.4, seed + 10) - 0.5;
                // Lit from its upper left, like the arcade's rock.
                let lit = 0.50 + 0.50 * dot(lean, unit([0.2, -0.6, 0.8])) - closed;
                let tone = match what {
                    2 => 0.5 + 1.2 * lit,
                    3 => 1.7 + 2.0 * lit,
                    _ => 0.95 + 2.2 * lit,
                } + 0.55 * grain + 0.8 * bands;
                // In steps, so it stays cube art and not a smooth photo.
                let tone = (tone.clamp(0.0, 4.0) * 2.0).round() / 2.0;
                let (low, t) = ((tone as usize).min(3), tone - (tone as usize).min(3) as f32);
                let c = [0, 1, 2].map(|k| SHADES[low][k] + (SHADES[low + 1][k] - SHADES[low][k]) * t);
                let rgb = (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
                for dir in (0..5).filter(|d| bare(*d)) {
                    let (a, b) = ((dir / 2 + 1) % 3, (dir / 2 + 2) % 3);
                    let corner = |da: i32, db: i32| {
                        let mut c = [x, y, z];
                        c[dir / 2] += i32::from(dir % 2 == 0);
                        c[a] += da;
                        c[b] += db;
                        let f = FINE as f32;
                        [(c[0] - NX / 2) as f32 / f, (c[1] - NY / 2) as f32 / f, c[2] as f32 / f]
                    };
                    faces.push(Face {
                        corners: [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)],
                        dir: dir as u8,
                        rgb: scale_rgb(rgb, 1.0),
                    });
                }
            }
        }
    }
    Model { faces }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rocks_have_three_shapes_that_fit_their_sprite() {
        for slot in 0..KINDS {
            for (stage, sunk) in [(0, false), (0, true), (1, false), (2, false)] {
                let m = model(stage, sunk, slot);
                assert!((1_000..12_000).contains(&m.faces.len()), "{stage} {sunk}: {}", m.faces.len());
                println!("{stage} {sunk} {slot}: {}", m.faces.len());
                let most = |k: usize| m.faces.iter().flat_map(|f| f.corners).map(|c| c[k].abs()).fold(0.0, f32::max);
                // Much the size of the plain rock, so they mean the same in play.
                assert!(most(1) <= 10.0 && most(2) <= 15.0, "{} {}", most(1), most(2));
            }
        }
        assert!(!Arc::ptr_eq(&model(0, false, 0), &model(0, false, 1)));
        assert!(Arc::ptr_eq(&model(0, false, 0), &model(0, false, KINDS)));
    }
}
