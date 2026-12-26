//! Soft shadows and glows that move with the characters, over the detailed
//! dirt of the 3D views. The terrain's own shade is part of `detail`.
use crate::modes::{fog_amount, Camera};

/// Most shadows and glows one frame has.
pub const MAX_SHADES: usize = 20;
pub const MAX_GLOWS: usize = 6;

/// The soft shadow something standing at `at` throws along `throw`.
#[derive(Clone, Copy, Debug)]
pub struct Shade {
    pub at: [f32; 3],
    pub throw: [f32; 2],
    pub radius: f32,
    pub strength: f32,
}

impl Shade {
    /// The part of the screen the shadow can reach: left, top, right, bottom.
    fn on_screen(&self, cam: &Camera, w: usize, h: usize) -> [f32; 4] {
        let ((fx, fy), (rx, ry)) = cam.basis();
        let focal = cam.focal(w);
        let mut r = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
        let end = [self.at[0] + self.throw[0], self.at[1] + self.throw[1]];
        for x in [self.at[0].min(end[0]) - self.radius, self.at[0].max(end[0]) + self.radius] {
            for y in [self.at[1].min(end[1]) - self.radius, self.at[1].max(end[1]) + self.radius] {
                for up in [-0.5, self.at[2] + 2.8] {
                    let (dx, dy) = (x - cam.x, y - cam.y);
                    let z = dx * fx + dy * fy;
                    if z < 0.5 {
                        return [0.0, 0.0, w as f32, h as f32];
                    }
                    let sx = w as f32 / 2.0 + (dx * rx + dy * ry) * focal / z;
                    let sy = cam.horizon + (cam.above(z) - up) * focal / z;
                    r = [r[0].min(sx), r[1].min(sy), r[2].max(sx), r[3].max(sy)];
                }
            }
        }
        r
    }
}

/// Light around a point. `over` is how much of it reaches the top of the
/// dirt, rather than only the tunnel it is in.
#[derive(Clone, Copy, Debug)]
pub struct Glow {
    pub at: [f32; 3],
    pub radius: f32,
    pub rgb: [f32; 3],
    pub over: f32,
}

/// Everything that lights one frame's ground.
#[derive(Clone, Debug)]
pub struct Lights {
    /// Brightness where no glow reaches.
    pub ambient: f32,
    pub shades: Vec<Shade>,
    pub glows: Vec<Glow>,
}

impl Default for Lights {
    fn default() -> Self {
        Self { ambient: 1.0, shades: Vec::new(), glows: Vec::new() }
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Lights {
    /// How red, green and blue change at a point. The terrain shader in
    /// `gpu` does the same sum.
    pub fn at(&self, p: [f32; 3], dirt: f32) -> [f32; 3] {
        let mut dim = self.ambient;
        for s in &self.shades {
            let (x, y) = (p[0] - s.at[0], p[1] - s.at[1]);
            let long = s.throw[0] * s.throw[0] + s.throw[1] * s.throw[1];
            let t = ((x * s.throw[0] + y * s.throw[1]) / long.max(0.01)).clamp(0.0, 1.0);
            let (x, y, r) = (x - s.throw[0] * t, y - s.throw[1] * t, s.radius * (1.0 - 0.3 * t));
            let far = (x * x + y * y) / (r * r);
            if far < 1.0 {
                let far = far.sqrt();
                let above = ((p[2] - s.at[2] - 0.8) / 2.0).clamp(0.0, 1.0);
                dim *= 1.0 - s.strength * (1.0 - smooth((far - 0.25) / 0.75)) * (1.0 - above) * (1.0 - 0.45 * t);
            }
        }
        let mut light = [dim; 3];
        for g in &self.glows {
            let d = [0, 1, 2].map(|k| p[k] - g.at[k]);
            let near = 1.0 - (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) / (g.radius * g.radius);
            if near > 0.0 {
                let top = smooth((p[2] - dirt + 1.2) / 1.2);
                let much = near * near * (1.0 + (g.over - 1.0) * top);
                for (l, c) in light.iter_mut().zip(g.rgb) {
                    *l += c * much;
                }
            }
        }
        light
    }

    /// How fire lights a figure standing at `p`. Dig Dug's own light leaves
    /// characters and rocks as they are.
    pub fn on_figure(&self, p: [f32; 3]) -> [f32; 3] {
        let glows = self.glows.iter().filter(|g| g.over > 0.0).copied().collect();
        Self { glows, ..Self::default() }.at(p, f32::INFINITY)
    }

    /// Lights a finished terrain picture on the processor. `depth` is stored
    /// column by column and says how far away each pixel is.
    pub fn paint(&self, cam: &Camera, dirt: f32, out: &mut [u32], depth: &[f32], w: usize, h: usize) {
        if self.ambient == 1.0 && self.shades.is_empty() && self.glows.is_empty() {
            return;
        }
        let ((fx, fy), (rx, ry)) = cam.basis();
        let focal = cam.focal(w);
        let shades: Vec<([f32; 4], Shade)> = self.shades.iter().map(|s| (s.on_screen(cam, w, h), *s)).collect();
        let shades = &shades;
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
        let band = h.div_ceil(threads * 4);
        let bands = std::sync::Mutex::new(out[..w * h].chunks_mut(band * w).enumerate());
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| loop {
                    let Some((b, rows)) = bands.lock().expect("lighting").next() else { break };
                    let mut here = Self { shades: Vec::new(), ..self.clone() };
                    let lines = rows.len() / w;
                    let (y0, y1) = ((b * band) as f32, (b * band + lines) as f32);
                    // Narrow strips, because depth is stored down each column.
                    for x0 in (0..w).step_by(32) {
                        let x1 = (x0 + 32).min(w);
                        here.shades.clear();
                        let inside = |r: &[f32; 4]| r[1] <= y1 && y0 <= r[3] && r[0] <= x1 as f32 && x0 as f32 <= r[2];
                        here.shades.extend(shades.iter().filter(|(r, _)| inside(r)).map(|s| s.1));
                        if here.shades.is_empty() && self.glows.is_empty() && self.ambient == 1.0 {
                            continue;
                        }
                        for x in x0..x1 {
                            let side = (x as f32 + 0.5 - w as f32 / 2.0) / focal;
                            let (wx, wy) = (fx + rx * side, fy + ry * side);
                            for i in 0..lines {
                                let y = b * band + i;
                                let z = depth[x * h + y];
                                if !z.is_finite() {
                                    continue;
                                }
                                let down = (y as f32 + 0.5 - cam.horizon) * z / focal;
                                let light = here.at([cam.x + wx * z, cam.y + wy * z, cam.above(z) - down], dirt);
                                if light == [1.0; 3] {
                                    continue;
                                }
                                let clear = if z > cam.fog_start { 1.0 - fog_amount(cam, z).min(1.0) } else { 1.0 };
                                let pixel = &mut rows[i * w + x];
                                let part = |k: usize, s: u32| {
                                    let v = (*pixel >> s & 0xFF) as f32 * (1.0 + (light[k] - 1.0) * clear);
                                    (v.min(255.0) as u32) << s
                                };
                                *pixel = part(0, 16) | part(1, 8) | part(2, 0);
                            }
                        }
                    }
                });
            }
        });
    }
}
