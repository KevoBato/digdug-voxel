//! Loose dirt that flies when Dig Dug digs, and bits that fall off rocks, for
//! the 3D views with detailed dirt. They bounce, lie still and shrink away;
//! the game never sees them.
use crate::detail::{cube_faces, D};
use crate::figures::{is_rock, Face};
use crate::modes::{fog_amount, mix_rgb, scale_rgb, Camera, Heightfield};
use crate::scene::{Cell, Scene, FIELD_ROWS, FIELD_TOP, W};

/// Most crumbs in the air at once.
const MOST: usize = 160;
const FALL: f32 = 62.0;
const ROCK: [u32; 4] = [0x472100, 0x974700, 0xA8662A, 0xB89747];

struct Crumb {
    at: [f32; 3],
    speed: [f32; 3],
    size: f32,
    rgb: u32,
    /// Seconds left.
    left: f32,
}

#[derive(Default)]
pub struct Crumbs {
    list: Vec<Crumb>,
    /// The dirt on the last game tick, to see what was dug since.
    dirt: Vec<bool>,
    /// Slot, picture and height on screen of each rock on the last tick.
    rocks: Vec<(usize, u8, i32)>,
    seed: u32,
}

impl Crumbs {
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / 16_777_216.0
    }

    fn throw(&mut self, at: [f32; 3], size: f32, push: f32, rgb: u32) {
        if self.list.len() >= MOST {
            self.list.remove(0);
        }
        let turn = self.random() * std::f32::consts::TAU;
        let push = push * (0.4 + 0.6 * self.random());
        let speed = [turn.cos() * push, turn.sin() * push, push * (0.4 + 0.8 * self.random())];
        let left = 0.9 + 1.3 * self.random();
        self.list.push(Crumb { at, speed, size, rgb, left });
    }

    /// Compares a new game tick with the last one.
    pub fn notice(&mut self, scene: &Scene, hf: &Heightfield) {
        let field = &scene.ground[FIELD_TOP * W..(FIELD_TOP + FIELD_ROWS) * W];
        let dug: Vec<usize> = if self.dirt.len() == field.len() {
            // Only near him: more may have been dug while another view was shown.
            let near = |i: usize| {
                scene.player.is_none_or(|p| {
                    let (x, y) = ((i % W) as f32 - p.cx, (i / W + FIELD_TOP) as f32 - p.cy);
                    x.abs().max(y.abs()) < 24.0
                })
            };
            (0..field.len()).filter(|&i| self.dirt[i] && field[i] == Cell::Tunnel && near(i)).collect()
        } else {
            Vec::new()
        };
        self.dirt.clear();
        self.dirt.extend(field.iter().map(|c| *c == Cell::Dirt));
        // A whole new field isn't digging.
        if dug.len() > 200 || !scene.bg_enabled {
            self.list.clear();
        } else if !dug.is_empty() {
            for _ in 0..(dug.len() / 4).clamp(2, 9) {
                let i = dug[(self.random() * dug.len() as f32) as usize % dug.len()];
                let soil = hf.detail.as_ref().map_or(0x804020, |d| d.layer[i]);
                let speck = self.random() < 0.2;
                let rgb = if speck { hf.outside[i] } else { scale_rgb(soil, 0.72 + 0.35 * self.random()) };
                let at = [(i % W) as f32 + self.random(), (i / W) as f32 + self.random(), hf.dirt * (0.2 + 0.7 * self.random())];
                let size = [1.0, 1.0, 1.0, 2.0][(self.random() * 4.0) as usize % 4] / D as f32;
                self.throw(at, size, 11.0, rgb);
            }
        }
        let before = std::mem::take(&mut self.rocks);
        for s in scene.sprites.iter().filter(|s| is_rock(s)) {
            self.rocks.push((s.slot, s.code, s.y));
            let Some(&(_, code, y)) = before.iter().find(|r| r.0 == s.slot) else { continue };
            let (cx, cy) = s.center();
            let cy = cy - FIELD_TOP as f32;
            let base = hf.terrain_height(cx, cy);
            let split = code != s.code && s.code == 0x74;
            let count = match () {
                () if split => 24,
                // Rocking to and fro, or on its way down.
                () if s.code == 0x1F || s.y > y => u32::from(self.random() < 0.6),
                () => 0,
            };
            for _ in 0..count {
                let rgb = ROCK[(self.random() * 4.0) as usize % 4];
                let (dx, dy) = (self.random() * 14.0 - 7.0, self.random() * 10.0 - 4.0);
                let at = [cx + dx, cy + dy, base + 1.0 + 6.0 * self.random()];
                let size = (1.0 + (self.random() * if split { 3.0 } else { 2.0 }).floor()) / D as f32;
                self.throw(at, size, if split { 17.0 } else { 5.0 }, rgb);
            }
        }
    }

    /// Moves everything on by `dt` seconds.
    pub fn step(&mut self, dt: f32, hf: &Heightfield) {
        let dt = dt.min(0.05);
        for c in &mut self.list {
            c.left -= dt;
            c.speed[2] -= FALL * dt;
            let next = [0, 1, 2].map(|k| c.at[k] + c.speed[k] * dt);
            // Walls stop it; the ground bounces it a little.
            let wall = hf.terrain_height(next[0], next[1]) > next[2] + 1.0;
            if wall {
                (c.speed[0], c.speed[1]) = (-0.3 * c.speed[0], -0.3 * c.speed[1]);
                c.at[2] = next[2];
            } else {
                c.at = next;
            }
            let ground = hf.terrain_height(c.at[0], c.at[1]);
            if c.at[2] <= ground {
                c.at[2] = ground;
                c.speed = [0.45 * c.speed[0], 0.45 * c.speed[1], (-0.35 * c.speed[2]).max(0.0)];
                if c.speed[2] < 3.0 {
                    c.speed = [0.0; 3];
                }
            }
        }
        self.list.retain(|c| c.left > 0.0);
    }

    pub fn faces(&self, cam: &Camera, fog: u32) -> Vec<Face> {
        let mut out = Vec::with_capacity(self.list.len() * 6);
        let (f, _) = cam.basis();
        for c in &self.list {
            let z = (c.at[0] - cam.x) * f.0 + (c.at[1] - cam.y) * f.1;
            if z < 6.0 {
                // Too close to the eye.
                continue;
            }
            let size = c.size * (c.left / 0.35).min(1.0);
            let rgb = mix_rgb(c.rgb, fog, fog_amount(cam, z).min(1.0));
            cube_faces(&mut out, [c.at[0] - size / 2.0, c.at[1] - size / 2.0, c.at[2]], size, rgb);
        }
        out
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detail::Detail;
    use crate::modes::Surface;
    use crate::scene::synthetic_scene;

    #[test]
    fn digging_throws_crumbs_that_land_and_go_away() {
        let mut scene = synthetic_scene();
        scene.ground.clone_from(&scene.cells);
        let mut hf = Heightfield { detail: Some(Box::<Detail>::default()), ..Heightfield::new() };
        hf.build(&scene, true, 6.0);
        let mut crumbs = Crumbs::default();
        crumbs.notice(&scene, &hf);
        assert!(crumbs.is_empty());
        for y in 100..104 {
            for x in 112..118 {
                (scene.cells[y * W + x], scene.ground[y * W + x]) = (Cell::Tunnel, Cell::Tunnel);
            }
        }
        hf.build(&scene, true, 6.0);
        scene.player.as_mut().unwrap().cy = 104.0;
        crumbs.notice(&scene, &hf);
        assert!(hf.kind[(100 - FIELD_TOP) * W + 113] == Surface::Tunnel && (2..=9).contains(&crumbs.len()));
        for _ in 0..60 {
            crumbs.step(1.0 / 60.0, &hf);
            assert!(crumbs.list.iter().all(|c| c.at[2] >= 0.0));
        }
        for _ in 0..90 {
            crumbs.step(1.0 / 60.0, &hf);
        }
        assert!(crumbs.is_empty());
    }
}
