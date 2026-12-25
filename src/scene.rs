//! A layered view of one arcade frame, used by the widescreen, voxel and
//! first-person modes. It only reads shared RAM, the video latch and decoded
//! ROM art, exactly like `video::render_arcade_frame`, so the original game
//! logic is untouched.

use crate::rom::DigDugRoms;
use crate::video::{ARCADE_HEIGHT, ARCADE_WIDTH, TILEADDR};

pub const W: usize = ARCADE_WIDTH;
pub const H: usize = ARCADE_HEIGHT;
/// First screen row below the score HUD (tile rows 0-1).
pub const FIELD_TOP: usize = 16;
/// First screen row of the lives/round HUD (tile rows 34-35).
pub const FIELD_BOTTOM: usize = H - 16;
/// Tile rows 2-4 are the sky/surface band; dirt starts at tile row 5.
pub const SKY_BOTTOM: usize = 40;
/// Rows of the playable world (screen rows FIELD_TOP..FIELD_BOTTOM).
pub const FIELD_ROWS: usize = FIELD_BOTTOM - FIELD_TOP;

/// Hardware sprite slot holding Dig Dug's body (shadow position $98A2/$98A3).
pub const PLAYER_SPRITE: usize = 17;
/// Sprite slots used for rocks and for Pookas/Fygars (seen in real-ROM runs).
pub const ROCK_SLOTS: std::ops::RangeInclusive<usize> = 30..=37;
pub const ENEMY_SLOTS: std::ops::RangeInclusive<usize> = 50..=57;
/// Dig Dug's pump hose. (Fygar's fire is slots 18-28 and must stay visible.)
pub const HOSE_SLOTS: std::ops::RangeInclusive<usize> = 1..=3;
/// Colour given to eyes, which the arcade leaves see-through.
pub const EYE_BLACK: u32 = 0xFF05_0505;

/// Foreground tile codes inside the dirt rows.
pub const TILE_SOLID_DIRT: u8 = 0x7F;
pub const TILE_OPEN_TUNNEL: u8 = 0x0C;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Undug earth.
    Dirt,
    /// Dug tunnel floor.
    Tunnel,
    /// The open surface band at the top of the field.
    Sky,
    /// A coloured foreground character pixel (READY, PLAYER 1, title text...).
    Text,
    /// Background drawing is switched off (title and attract text screens).
    Blank,
}

/// One hardware sprite, decoded into its own small image.
#[derive(Clone, Debug)]
pub struct SpriteImage {
    pub slot: usize,
    /// The hardware's own picture number for this sprite.
    pub code: u8,
    /// Screen position of the image's top-left pixel.
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    /// The hardware's left-right mirror flag.
    pub flip_x: bool,
    /// `0` is transparent; otherwise `0xFF00_0000 | rgb`.
    pub pixels: Vec<u32>,
}

impl SpriteImage {
    /// Cuts away fully transparent rows and columns, so a 32x32 sprite whose
    /// art sits in one corner stands where its art is.
    pub fn trimmed(self) -> Self {
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0, 0);
        for y in 0..self.h {
            for x in 0..self.w {
                if self.pixels[y * self.w + x] != 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
        if x1 <= x0 || y1 <= y0 {
            return self;
        }
        let (w, h) = (x1 - x0, y1 - y0);
        let mut pixels = Vec::with_capacity(w * h);
        for y in y0..y1 {
            pixels.extend_from_slice(&self.pixels[y * self.w + x0..y * self.w + x1]);
        }
        Self {
            slot: self.slot,
            code: self.code,
            x: self.x + x0 as i32,
            y: self.y + y0 as i32,
            w,
            h,
            flip_x: self.flip_x,
            pixels,
        }
    }

    /// True for the pictures that spell PLAYER 1, READY and GAME OVER.
    /// ($69, in the middle of them, is the surface flower.)
    pub fn is_message(&self) -> bool {
        matches!(self.code, 0x66..=0x68 | 0x6A..=0x71)
    }

    /// Fills holes closed in by the sprite's own art. The arcade leaves eyes
    /// transparent because the tunnel behind them is black; in 3D you would
    /// see the scenery through them. Gaps open to the edge stay clear.
    pub fn with_solid_eyes(mut self) -> Self {
        let (w, h) = (self.w, self.h);
        let mut outside = vec![false; w * h];
        let mut todo: Vec<(usize, usize)> = (0..w)
            .flat_map(|x| [(x, 0), (x, h - 1)])
            .chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]))
            .collect();
        while let Some((x, y)) = todo.pop() {
            let i = y * w + x;
            if outside[i] || self.pixels[i] != 0 {
                continue;
            }
            outside[i] = true;
            if x > 0 {
                todo.push((x - 1, y));
            }
            if y > 0 {
                todo.push((x, y - 1));
            }
            if x + 1 < w {
                todo.push((x + 1, y));
            }
            if y + 1 < h {
                todo.push((x, y + 1));
            }
        }
        for (p, out) in self.pixels.iter_mut().zip(outside) {
            if *p == 0 && !out {
                *p = EYE_BLACK;
            }
        }
        self
    }

    /// Dig Dug's up/down pictures lie on their side, head to the left. This
    /// stands them up for views that turn with him; others are unchanged.
    pub fn upright_player(&self) -> Self {
        if !matches!(self.code, 0x00 | 0x01 | 0x04 | 0x05 | 0x08 | 0x09 | 0x10) {
            return self.clone();
        }
        let (w, h) = (self.h, self.w);
        let mut pixels = vec![0; w * h];
        for y in 0..self.h {
            for x in 0..self.w {
                pixels[x * w + (w - 1 - y)] = self.pixels[y * self.w + x];
            }
        }
        let (cx, cy) = self.center();
        Self {
            slot: self.slot,
            code: self.code,
            x: (cx - w as f32 / 2.0).round() as i32,
            y: (cy - h as f32 / 2.0).round() as i32,
            w,
            h,
            flip_x: self.flip_x,
            pixels,
        }
    }

    pub fn center(&self) -> (f32, f32) {
        (
            self.x as f32 + self.w as f32 / 2.0,
            self.y as f32 + self.h as f32 / 2.0,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerView {
    /// Centre of Dig Dug in screen pixels.
    pub cx: f32,
    pub cy: f32,
    /// Facing latch low nibble: 0 up, 2 right, 4 down, 6 left.
    pub facing: u8,
    pub harpoon: bool,
}

/// High-resolution art for the 3D views, filled in by `hd3d` when a texture
/// pack is in use. Pictures are `k` times the arcade size.
#[derive(Clone, Debug)]
pub struct HdArt {
    pub k: usize,
    /// The whole 224x288 background (dirt and sky) at `k` times the size.
    pub bg: std::sync::Arc<Vec<u32>>,
    /// One entry per `Scene::sprites` item: its trimmed image at `k` times
    /// the size (`w * k` by `h * k`), or `None` to use the original.
    pub sprites: Vec<Option<Vec<u32>>>,
}

pub struct Scene {
    /// Counts `update` calls, so renderers can tell when the scene changed.
    pub generation: u64,
    /// Replacement art from a texture pack, if one is loaded.
    pub hd: Option<HdArt>,
    /// Background (dirt/sky) colour of every screen pixel.
    pub bg: Vec<u32>,
    /// Foreground character pixel colour, `0` when the pixel is not set.
    pub fg: Vec<u32>,
    pub cells: Vec<Cell>,
    /// The surface under each pixel with message letters ignored. Letters
    /// that briefly cover dirt rows keep the dirt or tunnel seen before them.
    pub ground: Vec<Cell>,
    pub sprites: Vec<SpriteImage>,
    /// All sprites composited, `0` where no sprite pixel is drawn.
    pub sprite_layer: Vec<u32>,
    /// Which sprite slot drew each pixel of `sprite_layer` (255 = none).
    pub sprite_owner: Vec<u8>,
    pub bg_enabled: bool,
    pub in_game: bool,
    pub player: Option<PlayerView>,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

const OPAQUE: u32 = 0xFF00_0000;

fn is_dark(rgb: u32) -> bool {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    r.max(g).max(b) < 0x30
}

impl Scene {
    pub fn new() -> Self {
        Self {
            generation: 0,
            hd: None,
            bg: vec![0; W * H],
            fg: vec![0; W * H],
            cells: vec![Cell::Blank; W * H],
            ground: vec![Cell::Dirt; W * H],
            sprites: Vec::with_capacity(64),
            sprite_layer: vec![0; W * H],
            sprite_owner: vec![255; W * H],
            bg_enabled: true,
            in_game: false,
            player: None,
        }
    }

    pub fn cell(&self, x: usize, y: usize) -> Cell {
        self.cells[y * W + x]
    }

    /// Rebuilds the layers from the machine's shared RAM ($8000..$9FFF).
    pub fn update(&mut self, shared_ram: &[u8; 0x2000], video_latch: u8, roms: &DigDugRoms) {
        let r = |addr: u16| shared_ram[(addr - 0x8000) as usize];
        self.hd = None;
        self.generation = self.generation.wrapping_add(1);
        self.extract_tiles(shared_ram, video_latch, roms);
        self.extract_sprites(shared_ram, roms);
        self.in_game = (r(0x8400) & 0x40) != 0;
        let attract = (r(0x8657) & 0x02) != 0;
        // Low nibble 0/2/4/6 = up/right/down/left; 8 is neutral, which keeps
        // the last real facing so the first-person camera doesn't snap to up.
        let latch = r(0x85AE) & 0x0F;
        let facing = if matches!(latch, 0 | 2 | 4 | 6) {
            latch
        } else {
            self.player.map(|p| p.facing).unwrap_or(4)
        };
        let harpoon = (r(0x8401) & 0x08) != 0 || (r(0x8403) & 0x04) != 0;
        // Position from the shadow sprite table ($98A2/$98A3), which the
        // renderer turns into a top-left of (x - 16, y + 16). It is read
        // directly because the drawn sprite can lag a frame behind, and X
        // reads 0 between lives, when there is no player to follow.
        let x = r(0x98A2);
        let y = r(0x98A3);
        self.player = if (self.in_game || attract) && x != 0 {
            Some(PlayerView {
                cx: x as f32 - 16.0 + 8.0,
                cy: y as f32 + 16.0 + 8.0,
                facing,
                harpoon,
            })
        } else {
            None
        };
    }

    fn extract_tiles(&mut self, shared_ram: &[u8; 0x2000], video_latch: u8, roms: &DigDugRoms) {
        let bg_select = (video_latch & 0x03) as usize;
        let tx_color_mode = (video_latch & 0x04) != 0;
        let bg_disable = (video_latch & 0x08) != 0;
        let bg_color_bank = (video_latch & 0x30) as usize;
        self.bg_enabled = !bg_disable;

        for row in 0..36 {
            for col in 0..28 {
                let vram_addr = TILEADDR[row][col] as usize;
                let bg_chr = roms.gfx4_playfield[vram_addr + bg_select * 0x400] as usize;
                let bg_color_group = if bg_disable {
                    0x0F
                } else {
                    (bg_chr >> 4) & 0x0F
                };
                let bg_colors = &roms.tile_clut_rgb[(bg_color_bank + bg_color_group) & 0x3F];
                let bg_tile = &roms.bgtiles_decoded[bg_chr];

                let fg_code = shared_ram[vram_addr];
                let fg_chr = fg_code as usize;
                let fg_tile = &roms.chars_decoded[fg_chr & 0x7F];
                let fg_pal_idx = if tx_color_mode {
                    fg_chr & 0x0F
                } else {
                    ((fg_chr >> 4) & 0x0E) | ((fg_chr >> 3) & 0x02)
                };
                let fg_rgb = roms.palette_rgb[fg_pal_idx & 0x1F];

                for py in 0..8 {
                    for px in 0..8 {
                        let y = row * 8 + py;
                        let x = col * 8 + px;
                        let i = y * W + x;
                        self.bg[i] = if bg_disable {
                            0
                        } else {
                            bg_colors[(bg_tile[py][px] & 3) as usize]
                        };
                        let fg_set = fg_tile[py][px] != 0;
                        self.fg[i] = if fg_set { OPAQUE | fg_rgb } else { 0 };
                        let (cell, ground) =
                            classify(y, fg_code, fg_set, fg_rgb, bg_disable, self.ground[i]);
                        self.cells[i] = cell;
                        self.ground[i] = ground;
                    }
                }
            }
        }
    }

    fn extract_sprites(&mut self, shared_ram: &[u8; 0x2000], roms: &DigDugRoms) {
        self.sprites.clear();
        self.sprite_layer.fill(0);
        self.sprite_owner.fill(255);
        for idx in 0..64 {
            let off = idx * 2;
            let attr_hi = shared_ram[0x1B80 + off + 1];
            if (attr_hi & 0x02) != 0 {
                continue;
            }
            let raw_code = shared_ram[0x0B80 + off];
            let color = (shared_ram[0x0B80 + off + 1] & 0x3F) as usize;
            let mut flags = shared_ram[0x1B80 + off];
            let base_x = (shared_ram[0x1380 + off] as i32) - 16;
            let mut base_y = (shared_ram[0x1380 + off + 1] as i32) - 40 + 1;
            if base_y < 16 {
                base_y += 256;
            }
            let mut code = raw_code as usize;
            if (raw_code & 0x80) != 0 {
                flags |= 0x0C;
                code = ((code & 0xC0) | ((code & !0xC0) << 2)) & 0xFF;
            }
            let subs = sub_sprites(base_x, base_y, code, flags);
            let flip_bits = (flags & 0x03) as usize;
            let clut_rgb = &roms.sprite_clut_rgb[color];
            let clut_pen = &roms.sprite_clut_pen[color];
            if clut_rgb[0] != 0 && clut_pen[0] != 0x0F {
                continue;
            }

            let min_x = subs.iter().map(|s| s.0).min().unwrap_or(base_x);
            let min_y = subs.iter().map(|s| s.1).min().unwrap_or(base_y);
            let max_x = subs.iter().map(|s| s.0 + 16).max().unwrap_or(base_x + 16);
            let max_y = subs.iter().map(|s| s.1 + 16).max().unwrap_or(base_y + 16);
            let (w, h) = ((max_x - min_x) as usize, (max_y - min_y) as usize);
            let mut img = SpriteImage {
                slot: idx,
                code: raw_code,
                x: min_x,
                y: min_y,
                w,
                h,
                flip_x: flags & 2 != 0,
                pixels: vec![0; w * h],
            };
            let mut any = false;

            for &(sx, sy, sub_code) in &subs {
                if sy <= -16 || sy >= H as i32 || sx <= -16 || sx >= W as i32 {
                    continue;
                }
                let bitmap = &roms.sprites_decoded[flip_bits * 256 + (sub_code & 0xFF)];
                for py in 0..16 {
                    for px in 0..16 {
                        let pen = (bitmap[py][px] & 3) as usize;
                        if pen == 0 || clut_pen[pen] == 0x0F || clut_rgb[pen] == 0 {
                            continue;
                        }
                        let rgb = OPAQUE | clut_rgb[pen];
                        let lx = (sx - min_x) as usize + px;
                        let ly = (sy - min_y) as usize + py;
                        img.pixels[ly * w + lx] = rgb;
                        any = true;
                        let dx = sx + px as i32;
                        let dy = sy + py as i32;
                        if dy >= FIELD_TOP as i32
                            && dy < FIELD_BOTTOM as i32
                            && dx >= 0
                            && dx < W as i32
                        {
                            let i = dy as usize * W + dx as usize;
                            self.sprite_layer[i] = rgb;
                            self.sprite_owner[i] = idx as u8;
                        }
                    }
                }
            }
            if any {
                let img = img.trimmed();
                let has_eyes = idx == PLAYER_SPRITE || ENEMY_SLOTS.contains(&idx);
                self.sprites.push(if has_eyes { img.with_solid_eyes() } else { img });
            }
        }
    }
}

/// Returns the pixel's class and the ground under it. `prev_ground` is the
/// ground remembered from earlier frames, kept under message letters.
fn classify(
    y: usize,
    fg_code: u8,
    fg_set: bool,
    fg_rgb: u32,
    bg_disable: bool,
    prev_ground: Cell,
) -> (Cell, Cell) {
    let bright = fg_set && !is_dark(fg_rgb);
    if bg_disable {
        return (if bright { Cell::Text } else { Cell::Blank }, prev_ground);
    }
    let ground = if y < SKY_BOTTOM {
        Cell::Sky
    } else {
        // Bit 7 is a flag; edge tiles also appear as $80-$8B.
        match fg_code & 0x7F {
            TILE_SOLID_DIRT => Cell::Dirt,
            TILE_OPEN_TUNNEL => Cell::Tunnel,
            0x00..=0x0B if fg_set => Cell::Tunnel,
            0x00..=0x0B => Cell::Dirt,
            // Any other code in the dirt rows is a message letter.
            _ if matches!(prev_ground, Cell::Dirt | Cell::Tunnel) => prev_ground,
            _ => Cell::Dirt,
        }
    };
    (if bright { Cell::Text } else { ground }, ground)
}

/// Same sub-sprite layout as `video::render_arcade_frame` (Galagino/MAME order).
fn sub_sprites(base_x: i32, base_y: i32, code: usize, flags: u8) -> Vec<(i32, i32, usize)> {
    let double_x = (flags & 0x08) != 0;
    let double_y = (flags & 0x04) != 0;
    let hflip = (flags & 0x02) != 0;
    let vflip = (flags & 0x01) != 0;
    let mut subs: Vec<(i32, i32, usize)> = Vec::with_capacity(4);
    let mut c00 = code;
    if double_x {
        c00 = (c00 + 2) & 0xFF;
    }
    subs.push((base_x, base_y, c00));
    if double_x {
        subs.push((base_x + 16, base_y, code));
        if hflip {
            let n = subs.len();
            let tmp = subs[n - 1].2;
            subs[n - 1].2 = subs[n - 2].2;
            subs[n - 2].2 = tmp;
        }
    }
    if double_y {
        subs.push((base_x, base_y + 16, (code + 3) & 0xFF));
    }
    if double_x && double_y {
        subs.push((base_x + 16, base_y + 16, (code + 1) & 0xFF));
        let n = subs.len();
        if hflip {
            let tmp = subs[n - 1].2;
            subs[n - 1].2 = subs[n - 2].2;
            subs[n - 2].2 = tmp;
        }
        if vflip {
            subs.swap(0, 2);
            subs.swap(1, 3);
            let y0 = subs[2].1;
            let y2 = subs[0].1;
            subs[0].1 = y0;
            subs[1].1 = y0;
            subs[2].1 = y2;
            subs[3].1 = y2;
        }
    }
    subs
}

/// Builds a scene by hand, for tests and previews that run without ROMs.
#[doc(hidden)]
pub fn synthetic_scene() -> Scene {
    let mut s = Scene::new();
    let strata = [0xE8B040u32, 0xD07818, 0xB04810, 0x882808];
    for y in 0..H {
        for x in 0..W {
            let i = y * W + x;
            if y < FIELD_TOP || y >= FIELD_BOTTOM {
                s.cells[i] = Cell::Blank;
                continue;
            }
            if y < SKY_BOTTOM {
                s.bg[i] = 0x2040C0;
                s.cells[i] = Cell::Sky;
                continue;
            }
            let band = ((y - SKY_BOTTOM) * 4 / (FIELD_BOTTOM - SKY_BOTTOM)).min(3);
            let speck = ((x * 7 + y * 13) % 11 == 0) as u32;
            s.bg[i] = if speck == 1 {
                strata[band] / 2
            } else {
                strata[band]
            };
            s.cells[i] = Cell::Dirt;
        }
    }
    let mut dig = |x0: usize, y0: usize, x1: usize, y1: usize| {
        for y in y0..y1 {
            for x in x0..x1 {
                s.cells[y * W + x] = Cell::Tunnel;
                s.fg[y * W + x] = OPAQUE;
            }
        }
    };
    // Start shaft from the surface, plus the classic pre-dug enemy tunnels.
    dig(96, 24, 112, 152);
    dig(32, 152, 192, 168);
    dig(32, 88, 48, 152);
    dig(160, 200, 176, 264);
    dig(48, 232, 160, 248);
    let mut blob = |slot: usize, x: i32, y: i32, rgb: u32| {
        let mut img = SpriteImage {
            slot,
            code: 0x02,
            x,
            y,
            w: 16,
            h: 16,
            flip_x: false,
            pixels: vec![0; 256],
        };
        for py in 0..16 {
            for px in 0..16 {
                let dx = px as i32 - 8;
                let dy = py as i32 - 8;
                if dx * dx + dy * dy <= 42 {
                    let c = if (dx == -2 || dx == 3) && dy == -2 {
                        OPAQUE | 0xFFFFFF
                    } else {
                        OPAQUE | rgb
                    };
                    img.pixels[py * 16 + px] = c;
                    let i = (y + py as i32) as usize * W + (x + px as i32) as usize;
                    s.sprite_layer[i] = c;
                    s.sprite_owner[i] = slot as u8;
                }
            }
        }
        s.sprites.push(img);
    };
    blob(PLAYER_SPRITE, 96, 136, 0xF0F0F0);
    blob(1, 60, 152, 0xE02020);
    blob(2, 160, 232, 0x20C040);
    blob(3, 140, 60, 0xA0A0A0);
    s.in_game = true;
    s.player = Some(PlayerView {
        cx: 104.0,
        cy: 144.0,
        facing: 4,
        harpoon: false,
    });
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirt_rows_classify_by_tile_code() {
        let d = Cell::Dirt;
        assert_eq!(
            classify(100, TILE_SOLID_DIRT, false, 0, false, d),
            (Cell::Dirt, Cell::Dirt)
        );
        assert_eq!(
            classify(100, TILE_OPEN_TUNNEL, true, 0, false, d),
            (Cell::Tunnel, Cell::Tunnel)
        );
        assert_eq!(
            classify(100, 0x03, true, 0, false, d),
            (Cell::Tunnel, Cell::Tunnel)
        );
        assert_eq!(
            classify(100, 0x03, false, 0, false, d),
            (Cell::Dirt, Cell::Dirt)
        );
        assert_eq!(
            classify(20, TILE_SOLID_DIRT, false, 0, false, d),
            (Cell::Sky, Cell::Sky)
        );
        assert_eq!(classify(100, 0x52, false, 0xFFFFFF, true, d).0, Cell::Blank);
        // Flagged edge tile ($8B) is still a tunnel edge, not a letter.
        assert_eq!(
            classify(100, 0x8B, true, 0, false, d),
            (Cell::Tunnel, Cell::Tunnel)
        );
        assert_eq!(
            classify(100, 0x8C, false, 0, false, d),
            (Cell::Tunnel, Cell::Tunnel)
        );
    }

    #[test]
    fn message_letters_in_dirt_rows_keep_the_ground_seen_before_them() {
        let t = Cell::Tunnel;
        assert_eq!(
            classify(100, 0x52, true, 0xFFFFFF, false, t),
            (Cell::Text, Cell::Tunnel)
        );
        assert_eq!(
            classify(100, 0x52, false, 0xFFFFFF, false, t),
            (Cell::Tunnel, Cell::Tunnel)
        );
        let d = Cell::Dirt;
        assert_eq!(
            classify(100, 0x52, false, 0xFFFFFF, false, d),
            (Cell::Dirt, Cell::Dirt)
        );
    }

    #[test]
    fn double_sized_sprites_cover_a_32_pixel_square() {
        let subs = sub_sprites(10, 20, 0x40, 0x0C);
        assert_eq!(subs.len(), 4);
        let min_x = subs.iter().map(|s| s.0).min().unwrap();
        let max_y = subs.iter().map(|s| s.1 + 16).max().unwrap();
        assert_eq!((min_x, max_y), (10, 52));
    }

    #[test]
    fn trimming_keeps_only_the_drawn_part_of_a_sprite() {
        let mut pixels = vec![0u32; 32 * 32];
        pixels[20 * 32 + 5] = 1;
        pixels[25 * 32 + 9] = 1;
        let img = SpriteImage {
            slot: 3,
            code: 0,
            x: 100,
            y: 50,
            w: 32,
            h: 32,
            flip_x: false,
            pixels,
        }
        .trimmed();
        assert_eq!((img.x, img.y, img.w, img.h), (105, 70, 5, 6));
        assert_eq!(img.pixels[0], 1);
    }

    fn art(code: u8, rows: &[&str]) -> SpriteImage {
        SpriteImage {
            slot: PLAYER_SPRITE,
            code,
            x: 0,
            y: 0,
            w: rows[0].len(),
            h: rows.len(),
            flip_x: false,
            pixels: rows
                .iter()
                .flat_map(|r| r.bytes().map(|b| if b == b'.' { 0 } else { b as u32 }))
                .collect(),
        }
    }

    #[test]
    fn eyes_become_solid_but_open_gaps_stay_clear() {
        let s = art(2, &[".####", "#.#..", "#####"]).with_solid_eyes();
        assert_eq!(s.pixels[5 + 1], EYE_BLACK);
        assert_eq!((s.pixels[0], s.pixels[5 + 3], s.pixels[5 + 4]), (0, 0, 0));
    }

    #[test]
    fn sideways_player_pictures_stand_up_with_the_head_on_top() {
        // H = head at the left, F = feet at the right.
        let s = art(0x00, &["H.F", "H.F"]).upright_player();
        assert_eq!((s.w, s.h), (2, 3));
        assert_eq!((s.pixels[0], s.pixels[5]), (b'H' as u32, b'F' as u32));
        assert_eq!(art(0x02, &["H.F"]).upright_player().w, 3);
    }

    #[test]
    fn synthetic_scene_has_a_player_and_tunnels() {
        let s = synthetic_scene();
        assert!(s.player.is_some());
        assert_eq!(s.cell(100, 100), Cell::Tunnel);
        assert_eq!(s.cell(10, 100), Cell::Dirt);
        assert_eq!(s.cell(10, 20), Cell::Sky);
    }
}
