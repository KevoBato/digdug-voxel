//! Texture-pack art for the voxel and first-person views.
//!
//! Uses the same packs as the widescreen HD view (`texture_pack`). The
//! background comes from the pack's whole-playfield picture (or its dirt
//! tiles), and every sprite is rebuilt from the pack's 16x16 or 32x32
//! pictures, then cut to the same box as the scene's original sprite image.
use std::sync::Arc;

use crate::hardware::DigDugMachine;
use crate::png::Image;
use crate::rom::DigDugRoms;
use crate::scene::{HdArt, Scene, H, W};
use crate::texture_pack::{big_code, Art, TexturePack, BIG_LAYOUT};
use crate::video::TILEADDR;

/// Most enlargement used in 3D; more would only cost memory and time.
pub const MAX_K: usize = 4;

/// Updates the 3D scene from the machine after a game tick.
pub fn refresh_scene(scene: &mut Scene, machine: &DigDugMachine, hd3d: Option<&mut Hd3d>) {
    scene.update(
        &machine.bus.shared_ram,
        machine.bus.video_latch,
        &machine.bus.roms,
    );
    if let Some(hd) = hd3d {
        hd.apply(
            scene,
            &machine.bus.shared_ram,
            machine.bus.video_latch,
            &machine.bus.roms,
        );
    }
}

pub struct Hd3d {
    pack: TexturePack,
    k: usize,
    bg: Arc<Vec<u32>>,
    bg_key: Option<u8>,
}

/// Alpha of 128 or more counts as drawn; cut-outs have hard edges.
fn opaque(p: u32) -> bool {
    (p >> 24) >= 0x80
}

impl Hd3d {
    pub fn new(mut pack: TexturePack) -> Self {
        let k = pack.scale.clamp(1, MAX_K);
        pack.set_working_scale(k);
        Self {
            pack,
            k,
            bg: Arc::new(Vec::new()),
            bg_key: None,
        }
    }

    pub fn scale(&self) -> usize {
        self.k
    }

    /// Adds high-resolution art to a scene that was just updated from RAM.
    pub fn apply(
        &mut self,
        scene: &mut Scene,
        ram: &[u8; 0x2000],
        video_latch: u8,
        roms: &DigDugRoms,
    ) {
        self.update_background(video_latch, roms);
        let sprites = scene
            .sprites
            .iter()
            .map(|s| self.sprite(ram, roms, s.slot, s.x, s.y, s.w, s.h))
            .collect();
        scene.hd = Some(HdArt {
            k: self.k,
            bg: self.bg.clone(),
            sprites,
        });
    }

    fn update_background(&mut self, latch: u8, roms: &DigDugRoms) {
        let key = latch & 0x3B;
        if self.bg_key == Some(key) {
            return;
        }
        self.bg_key = Some(key);
        let k = self.k;
        let (bw, bh) = (W * k, H * k);
        let mut bg = vec![0u32; bw * bh];
        if latch & 0x08 == 0 {
            let (map, bank) = (latch & 3, (latch >> 4) & 3);
            let mut place = |image: &Image, x: usize, y: usize| {
                for (i, line) in image.px.chunks_exact(image.w).enumerate() {
                    if y + i >= bh {
                        break;
                    }
                    for (j, &p) in line.iter().enumerate() {
                        if x + j < bw && opaque(p) {
                            bg[(y + i) * bw + x + j] = p & 0xFF_FFFF;
                        }
                    }
                }
            };
            match self.pack.get(Art::Background { map, bank }, roms) {
                Some((image, true)) => place(&image, 0, 0),
                _ => {
                    for (row, cells) in TILEADDR.iter().enumerate() {
                        for (col, &cell) in cells.iter().enumerate() {
                            let tile =
                                roms.gfx4_playfield[usize::from(cell) + usize::from(map) * 0x400];
                            let art = Art::Dirt {
                                tile,
                                color: (bank << 4) + (tile >> 4),
                            };
                            if let Some((image, _)) = self.pack.get(art, roms) {
                                place(&image, col * 8 * k, row * 8 * k);
                            }
                        }
                    }
                }
            }
        }
        self.bg = Arc::new(bg);
    }

    /// Rebuilds one hardware sprite at `k` times the size, the same way the
    /// widescreen HD view does, and cuts out the box (x, y, w, h).
    #[allow(clippy::too_many_arguments)]
    fn sprite(
        &mut self,
        ram: &[u8; 0x2000],
        roms: &DigDugRoms,
        slot: usize,
        bx: i32,
        by: i32,
        w: usize,
        h: usize,
    ) -> Option<Vec<u32>> {
        let at = slot * 2;
        let raw = ram[0x0B80 + at];
        let color = ram[0x0B81 + at] & 0x3F;
        let flags = ram[0x1B80 + at];
        let big = raw & 0x80 != 0;
        let code = if big { big_code(raw) } else { raw };
        let (double_x, double_y) = (big || flags & 8 != 0, big || flags & 4 != 0);
        let (flip_x, flip_y) = (flags & 2 != 0, flags & 1 != 0);
        let x = i32::from(ram[0x1380 + at]) - 16;
        let mut y = i32::from(ram[0x1381 + at]) - 39;
        if y < 16 {
            y += 256;
        }
        let k = self.k as i32;
        let (cw, ch) = (w * self.k, h * self.k);
        let mut out = vec![0u32; cw * ch];
        let mut any = false;
        let mut draw = |image: &Image, px: i32, py: i32| {
            let (iw, ih) = (image.w as i32, image.h as i32);
            // Offset of this picture inside the cut-out box, in HD pixels.
            let (ox, oy) = ((px - bx) * k, (py - by) * k);
            for yy in 0..ih {
                let ty = oy + yy;
                if ty < 0 || ty >= ch as i32 {
                    continue;
                }
                let sy = if flip_y { ih - 1 - yy } else { yy };
                for xx in 0..iw {
                    let tx = ox + xx;
                    if tx < 0 || tx >= cw as i32 {
                        continue;
                    }
                    let sx = if flip_x { iw - 1 - xx } else { xx };
                    let p = image.px[(sy * iw + sx) as usize];
                    if opaque(p) {
                        out[ty as usize * cw + tx as usize] = 0xFF00_0000 | (p & 0xFF_FFFF);
                        any = true;
                    }
                }
            }
        };
        if big {
            if let Some((image, true)) = self.pack.get(Art::BigSprite { code, color }, roms) {
                draw(&image, x, y);
                return any.then_some(out);
            }
        }
        for part_y in 0..1 + usize::from(double_y) {
            for part_x in 0..1 + usize::from(double_x) {
                let from_x = if flip_x && double_x {
                    1 - part_x
                } else {
                    part_x
                };
                let from_y = if flip_y && double_x && double_y {
                    1 - part_y
                } else {
                    part_y
                };
                let offset = if double_x {
                    BIG_LAYOUT[from_y][from_x]
                } else {
                    [0, 3][from_y]
                };
                let art = Art::Sprite {
                    code: code.wrapping_add(offset),
                    color,
                };
                if let Some((image, _)) = self.pack.get(art, roms) {
                    draw(&image, x + part_x as i32 * 16, y + part_y as i32 * 16);
                }
            }
        }
        any.then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::png::encode;

    /// ROM data with every picture blank, so only pack pictures show.
    fn blank_roms() -> DigDugRoms {
        DigDugRoms {
            cpu0: vec![0; 0x4000],
            cpu1: vec![0; 0x4000],
            cpu2: vec![0; 0x4000],
            gfx1_chars_raw: vec![],
            gfx2_sprites_raw: vec![],
            gfx3_bgtiles_raw: vec![],
            gfx4_playfield: vec![0; 0x1000],
            palette_rgb: [0; 32],
            sprite_clut_rgb: [[0; 4]; 64],
            sprite_clut_pen: [[0x0F; 4]; 64],
            tile_clut_rgb: [[0; 4]; 64],
            sound_wavetable: [[0; 32]; 8],
            chars_decoded: vec![[[0; 8]; 8]; 128],
            bgtiles_decoded: vec![[[0; 8]; 8]; 256],
            sprites_decoded: vec![[[0; 16]; 16]; 4 * 256],
        }
    }

    #[test]
    fn sprites_and_background_come_from_the_pack_at_its_scale() {
        let folder = std::env::temp_dir().join(format!("digdug-hd3d-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("sprite")).unwrap();
        std::fs::create_dir_all(folder.join("background")).unwrap();
        // A 4x sprite: left half red, right half blue.
        let px = (0..64 * 64)
            .map(|i| {
                if i % 64 < 32 {
                    0xFFFF_0000
                } else {
                    0xFF00_00FF
                }
            })
            .collect();
        std::fs::write(
            folder.join("sprite/05_03.png"),
            encode(&Image { w: 64, h: 64, px }),
        )
        .unwrap();
        let bg = vec![0xFF11_2233; 896 * 1152];
        std::fs::write(
            folder.join("background/0_0.png"),
            encode(&Image {
                w: 896,
                h: 1152,
                px: bg,
            }),
        )
        .unwrap();

        let mut hd = Hd3d::new(TexturePack::open(&folder).unwrap());
        assert_eq!(hd.scale(), 4);
        let roms = blank_roms();
        let mut ram = [0u8; 0x2000];
        let at = 17 * 2;
        ram[0x0B80 + at] = 0x05;
        ram[0x0B81 + at] = 0x03;
        ram[0x1380 + at] = 100; // screen x = 84
        ram[0x1381 + at] = 160; // screen y = 121
        let mut scene = Scene::new();
        scene.sprites.push(crate::scene::SpriteImage {
            code: 0,
            slot: 17,
            x: 84,
            y: 121,
            w: 16,
            h: 16,
            flip_x: false,
            pixels: vec![1; 256],
        });
        hd.apply(&mut scene, &ram, 0, &roms);
        let art = scene.hd.as_ref().unwrap();
        assert_eq!(art.k, 4);
        assert_eq!(art.bg[0], 0x11_2233);
        let sprite = art.sprites[0].as_ref().unwrap();
        assert_eq!(sprite.len(), 64 * 64);
        assert_eq!(sprite[0] & 0xFF_FFFF, 0xFF_0000);
        assert_eq!(sprite[63] & 0xFF_FFFF, 0x00_00FF);

        // Horizontally flipped, the halves swap.
        ram[0x1B80 + at] = 0x02;
        hd.apply(&mut scene, &ram, 0, &roms);
        let sprite = scene.hd.as_ref().unwrap().sprites[0].clone().unwrap();
        assert_eq!(sprite[0] & 0xFF_FFFF, 0x00_00FF);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
