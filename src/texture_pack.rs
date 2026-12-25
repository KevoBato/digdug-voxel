//! High-resolution replacement art: dumping the original art, loading packs, and a
//! simple built-in upscaler for test packs.
//!
//! A pack is a folder of PNGs named exactly like the ones `--dump-art` writes. Each may be
//! any size with the original's proportions; a missing one falls back to the original.
//! Dumps and packs made from them contain copyrighted art: keep them out of Git.
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::png::{decode, encode, Image};
use crate::rom::DigDugRoms;
use crate::video::{ARCADE_HEIGHT, ARCADE_WIDTH, TILEADDR};

pub const USAGE: &str = "\
digdug --dump-art FOLDER             write the original art as PNGs
digdug --upscale-art SOURCE FOLDER   make a 4x test pack from dumped art
digdug --texture-pack FOLDER         play the widescreen view with a pack";

/// One replaceable picture. All are stored unflipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Art {
    /// A whole playfield picture. Preferred over `Dirt`, as it upscales without seams.
    Background { map: u8, bank: u8 },
    /// 8x8 background tile and color group.
    Dirt { tile: u8, color: u8 },
    /// 8x8 one-color character: lettering, tunnel edges and open tunnel.
    Char { code: u8, color: u8 },
    /// 16x16 sprite.
    Sprite { code: u8, color: u8 },
    /// 32x32 sprite, named by the first of its four codes. Preferred over `Sprite`.
    BigSprite { code: u8, color: u8 },
}

impl Art {
    pub fn path(self) -> String {
        match self {
            Self::Background { map, bank } => format!("background/{map}_{bank}.png"),
            Self::Dirt { tile, color } => format!("dirt/{tile:02x}_{color:02x}.png"),
            Self::Char { code, color } => format!("char/{code:02x}_{color:02x}.png"),
            Self::Sprite { code, color } => format!("sprite/{code:02x}_{color:02x}.png"),
            Self::BigSprite { code, color } => format!("sprite32/{code:02x}_{color:02x}.png"),
        }
    }

    pub fn size(self) -> (usize, usize) {
        match self {
            Self::Background { .. } => (ARCADE_WIDTH, ARCADE_HEIGHT),
            Self::Dirt { .. } | Self::Char { .. } => (8, 8),
            Self::Sprite { .. } => (16, 16),
            Self::BigSprite { .. } => (32, 32),
        }
    }

    /// The original art, or `None` when it has no visible pixel.
    pub fn original(self, roms: &DigDugRoms) -> Option<Image> {
        const OPAQUE: u32 = 0xFF00_0000;
        let (w, h) = self.size();
        let dirt = |tile: u8, color: u8, x: usize, y: usize| {
            let pen = roms.bgtiles_decoded[usize::from(tile)][y][x] & 3;
            OPAQUE | roms.tile_clut_rgb[usize::from(color & 0x3F)][usize::from(pen)]
        };
        let sprite = |code: u8, color: u8, x: usize, y: usize| {
            let color = usize::from(color & 0x3F);
            let pen = usize::from(roms.sprites_decoded[usize::from(code)][y][x] & 3);
            let rgb = roms.sprite_clut_rgb[color][pen];
            if pen == 0 || roms.sprite_clut_pen[color][pen] == 0x0F || rgb == 0 { 0 } else { OPAQUE | rgb }
        };
        let pixel = |x: usize, y: usize| match self {
            Self::Background { map, bank } => {
                let cell = usize::from(TILEADDR[y / 8][x / 8]) + usize::from(map) * 0x400;
                let tile = roms.gfx4_playfield[cell];
                dirt(tile, (bank << 4) + (tile >> 4), x % 8, y % 8)
            }
            Self::Dirt { tile, color } => dirt(tile, color, x, y),
            Self::Char { code, color } => {
                let set = roms.chars_decoded[usize::from(code & 0x7F)][y][x] != 0;
                if set { OPAQUE | roms.palette_rgb[usize::from(color & 0x1F)] } else { 0 }
            }
            Self::Sprite { code, color } => sprite(code, color, x, y),
            Self::BigSprite { code, color } => {
                let part = BIG_LAYOUT[y / 16][x / 16];
                sprite(code.wrapping_add(part), color, x % 16, y % 16)
            }
        };
        let px: Vec<u32> = (0..w * h).map(|i| pixel(i % w, i / w)).collect();
        px.iter().any(|&p| p != 0).then_some(Image { w, h, px })
    }
}

/// Code offsets of a 32x32 sprite's quarters.
pub const BIG_LAYOUT: [[u8; 2]; 2] = [[2, 0], [3, 1]];

/// Palette entry of a foreground character byte.
pub fn char_color(byte: u8, alternate: bool) -> u8 {
    if alternate { byte & 0x0F } else { ((byte >> 4) & 0x0E) | ((byte >> 3) & 0x02) }
}

/// Expands a stored sprite code of `$80` or more to the first code of its 32x32 group.
pub fn big_code(raw: u8) -> u8 {
    (raw & 0xC0) | ((raw & 0x3F) << 2)
}

/// Sprite codes and color sets seen in 240,000 frames of demo and scripted play, with the
/// gaps inside each run filled in. Inclusive ranges of the code stored in sprite RAM.
const SPRITES_IN_USE: &[(u8, u8, u8)] = &[
    (0x00, 0x00, 0x09), (0x00, 0x0C, 0x0D), (0x00, 0x10, 0x11), (0x00, 0x14, 0x1D), (0x00, 0x32, 0x32),
    (0x00, 0x4C, 0x57), (0x00, 0x5F, 0x5F), (0x00, 0x64, 0x65), (0x01, 0x20, 0x23), (0x01, 0x32, 0x32),
    (0x01, 0x80, 0x82), (0x02, 0x24, 0x27), (0x02, 0x32, 0x32), (0x02, 0x83, 0x85), (0x03, 0x28, 0x2B),
    (0x03, 0x32, 0x32), (0x04, 0x1E, 0x1F), (0x04, 0x32, 0x32), (0x04, 0x74, 0x75), (0x05, 0x2C, 0x32),
    (0x06, 0x12, 0x13), (0x06, 0x38, 0x38), (0x07, 0x0A, 0x0B), (0x07, 0x0E, 0x0F), (0x08, 0x34, 0x37),
    (0x09, 0x48, 0x4B), (0x0A, 0x32, 0x32), (0x0A, 0x39, 0x47), (0x0B, 0x86, 0x8F), (0x0C, 0x24, 0x25),
    (0x0C, 0x32, 0x32), (0x0C, 0x66, 0x71), (0x19, 0x32, 0x32), (0x1A, 0xC0, 0xC1), (0x1A, 0xC4, 0xC5),
    (0x1A, 0xCB, 0xCB), (0x1B, 0xC2, 0xC3), (0x1B, 0xC6, 0xC7), (0x1C, 0xC8, 0xCD),
];

/// CPU 2's table of bonus vegetables: code, color, points and score sprite for 18 rounds.
const VEGETABLES: std::ops::Range<usize> = 0x1B57..0x1B57 + 18 * 4;

fn art_in_use(roms: &DigDugRoms) -> BTreeSet<Art> {
    let mut art = BTreeSet::new();
    for bank in 0..4 {
        for map in 0..4 {
            art.insert(Art::Background { map, bank });
        }
        for &tile in &roms.gfx4_playfield {
            art.insert(Art::Dirt { tile, color: (bank << 4) + (tile >> 4) });
        }
    }
    for byte in 0..=255 {
        for alternate in [false, true] {
            art.insert(Art::Char { code: byte & 0x7F, color: char_color(byte, alternate) });
        }
    }
    let mut add = |raw: u8, color: u8| {
        art.insert(if raw & 0x80 != 0 {
            Art::BigSprite { code: big_code(raw), color }
        } else {
            Art::Sprite { code: raw, color }
        });
    };
    for &(color, first, last) in SPRITES_IN_USE {
        (first..=last).for_each(|raw| add(raw, color));
    }
    for entry in roms.cpu1[VEGETABLES].chunks_exact(4) {
        add(entry[0], entry[1] & 0x3F);
        add(entry[3], 0);
    }
    art
}

/// Gives transparent pixels the color of a nearby visible one, so smooth upscalers do not
/// pull a dark outline into the picture.
fn bleed(image: &mut Image) {
    let (w, h) = (image.w, image.h);
    let mut known: Vec<bool> = image.px.iter().map(|p| p >> 24 != 0).collect();
    while known.contains(&false) && known.contains(&true) {
        let before = known.clone();
        for i in (0..w * h).filter(|&i| !before[i]) {
            let (x, y) = (i % w, i / w);
            let near = [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)];
            if let Some(&(_, from)) = near.iter().find(|&&(inside, j)| inside && before[j]) {
                image.px[i] = image.px[from] & 0x00FF_FFFF;
                known[i] = true;
            }
        }
    }
}

fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(fail)?;
    std::fs::write(path, data).map_err(fail)
}

pub fn dump_art(roms: &DigDugRoms, folder: &Path) -> Result<usize, String> {
    let mut files = Vec::new();
    for art in art_in_use(roms) {
        if let Some(mut image) = art.original(roms) {
            bleed(&mut image);
            write(&folder.join(art.path()), &encode(&image))?;
            files.push(format!("    {{\"file\": \"{}\", \"width\": {}, \"height\": {}}}", art.path(), image.w, image.h));
        }
    }
    let mut manifest = String::from(MANIFEST_HEAD);
    let _ = write!(manifest, "  \"files\": [\n{}\n  ]\n}}\n", files.join(",\n"));
    write(&folder.join("manifest.json"), manifest.as_bytes())?;
    Ok(files.len())
}

const MANIFEST_HEAD: &str = r#"{
  "format": "digdug-texture-pack", "version": 1,
  "rules": [
    "Replace any PNG with one of the same name, at any size with the same proportions.",
    "Transparent pixels show what is behind. Missing files use the original art.",
    "Numbers in names are hexadecimal, except background maps and banks."
  ],
  "folders": {
    "background": "<map>_<palette bank>: a whole 224x288 playfield; used instead of dirt",
    "dirt": "<tile>_<color>: 8x8 background tile",
    "char": "<code>_<color>: 8x8 lettering, tunnel edges (00-0b) and open tunnel (0c)",
    "sprite": "<code>_<color>: 16x16 sprite, not flipped",
    "sprite32": "<first code>_<color>: 32x32 sprite, not flipped; used instead of its four sprites"
  },
"#;

/// Scale2x (EPX): doubles a picture, rounding diagonal steps without new colors.
fn scale2x(source: &Image) -> Image {
    let (w, h) = (source.w, source.h);
    let at = |x: usize, y: usize| source.px[y * w + x];
    let mut px = vec![0; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let p = at(x, y);
            let (up, down) = (at(x, y.saturating_sub(1)), at(x, (y + 1).min(h - 1)));
            let (left, right) = (at(x.saturating_sub(1), y), at((x + 1).min(w - 1), y));
            let mut out = [p; 4];
            if up != down && left != right {
                if left == up { out[0] = left; }
                if up == right { out[1] = right; }
                if left == down { out[2] = left; }
                if down == right { out[3] = right; }
            }
            let i = y * 2 * w * 2 + x * 2;
            px[i..i + 2].copy_from_slice(&out[..2]);
            px[i + w * 2..i + w * 2 + 2].copy_from_slice(&out[2..]);
        }
    }
    Image { w: w * 2, h: h * 2, px }
}

fn upscale_art(source: &Path, folder: &Path) -> Result<usize, String> {
    let mut count = 0;
    for kind in ["background", "dirt", "char", "sprite", "sprite32"] {
        let Ok(entries) = std::fs::read_dir(source.join(kind)) else { continue };
        for entry in entries.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "png")) {
            let mut image = std::fs::read(entry.path()).map_err(|e| e.to_string()).and_then(|b| decode(&b))
                .map_err(|e| format!("{}: {e}", entry.path().display()))?;
            // All transparent pixels must compare equal, whatever color they carry.
            image.px.iter_mut().filter(|p| **p >> 24 == 0).for_each(|p| *p = 0);
            let mut image = scale2x(&scale2x(&image));
            bleed(&mut image);
            write(&folder.join(kind).join(entry.file_name()), &encode(&image))?;
            count += 1;
        }
    }
    if count == 0 {
        return Err(format!("{}: no dumped art found", source.display()));
    }
    Ok(count)
}

/// Resizes by averaging the source area under each output pixel. Whole-number enlargement
/// is therefore exact.
fn resize(source: &Image, w: usize, h: usize) -> Image {
    if (source.w, source.h) == (w, h) {
        return source.clone();
    }
    // For each output pixel: source index and covered length, in units of 1/output.
    let spans = |from: usize, to: usize| -> Vec<Vec<(usize, u64)>> {
        (0..to).map(|i| {
            let (start, end) = (i * from, (i + 1) * from);
            (start / to..end.div_ceil(to))
                .map(|s| (s, (end.min((s + 1) * to) - start.max(s * to)) as u64))
                .collect()
        }).collect()
    };
    let (columns, rows) = (spans(source.w, w), spans(source.h, h));
    let mut px = Vec::with_capacity(w * h);
    for row in &rows {
        for column in &columns {
            let (mut total, mut sum) = (0u64, [0u64; 4]);
            for &(y, wy) in row {
                for &(x, wx) in column {
                    let p = source.px[y * source.w + x];
                    let alpha = u64::from(p >> 24) * wx * wy;
                    total += wx * wy;
                    sum[3] += alpha;
                    for (k, shift) in [16, 8, 0].into_iter().enumerate() {
                        sum[k] += u64::from((p >> shift) & 0xFF) * alpha;
                    }
                }
            }
            let channel = |k: usize| ((sum[k] + sum[3] / 2) / sum[3].max(1)) as u32;
            let alpha = ((sum[3] + total / 2) / total) as u32;
            px.push(alpha << 24 | channel(0) << 16 | channel(1) << 8 | channel(2));
        }
    }
    Image { w, h, px }
}

/// An opened pack. Pictures are read when first needed and kept at one working scale.
pub struct TexturePack {
    folder: PathBuf,
    /// Largest enlargement found in the pack, e.g. 4 for 32x32 pictures of 8x8 tiles.
    pub scale: usize,
    pub count: usize,
    working_scale: usize,
    cache: HashMap<Art, Option<(Arc<Image>, bool)>>,
}

impl TexturePack {
    pub fn open(folder: &Path) -> Result<Self, String> {
        let mut pack =
            Self { folder: folder.into(), scale: 1, count: 0, working_scale: 0, cache: HashMap::new() };
        for (kind, base) in [("background", 224), ("dirt", 8), ("char", 8), ("sprite", 16), ("sprite32", 32)] {
            let Ok(entries) = std::fs::read_dir(folder.join(kind)) else { continue };
            for path in entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png")) {
                // The width is at a fixed place in every PNG.
                let mut head = [0u8; 24];
                let read = std::fs::File::open(&path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head));
                if read.is_ok() {
                    let width = u32::from_be_bytes([head[16], head[17], head[18], head[19]]) as usize;
                    pack.scale = pack.scale.max(width.div_ceil(base)).min(16);
                    pack.count += 1;
                }
            }
        }
        if pack.count == 0 {
            return Err(format!("{}: no texture pack found there", folder.display()));
        }
        Ok(pack)
    }

    pub fn set_working_scale(&mut self, scale: usize) {
        if self.working_scale != scale {
            self.working_scale = scale;
            self.cache.clear();
        }
    }

    /// The picture at the working scale, and whether it came from the pack.
    /// `None` when there is nothing to draw.
    pub fn get(&mut self, art: Art, roms: &DigDugRoms) -> Option<(Arc<Image>, bool)> {
        if let Some(found) = self.cache.get(&art) {
            return found.clone();
        }
        let (w, h) = art.size();
        let path = self.folder.join(art.path());
        let replacement = std::fs::read(&path).ok().and_then(|bytes| {
            let checked = decode(&bytes).and_then(|image| {
                if image.w * h == image.h * w { Ok(image) } else { Err("wrong proportions".into()) }
            });
            checked.map_err(|e| eprintln!("texture pack: {}: {e}; using the original", path.display())).ok()
        });
        let from_pack = replacement.is_some();
        let image = replacement.or_else(|| art.original(roms));
        let ready = image
            .map(|i| (Arc::new(resize(&i, w * self.working_scale, h * self.working_scale)), from_pack));
        self.cache.insert(art, ready.clone());
        ready
    }

    /// Reads everything but the large backgrounds now, to avoid hitches during play.
    pub fn preload(&mut self, roms: &DigDugRoms) {
        for art in art_in_use(roms) {
            if matches!(art, Art::Char { .. } | Art::Sprite { .. } | Art::BigSprite { .. }) {
                self.get(art, roms);
            }
        }
    }
}

/// Handles `--dump-art` and `--upscale-art`; `None` when neither was requested.
pub fn run_from_args(args: &[String]) -> Option<i32> {
    let value = |i: usize| args.get(i).filter(|v| !v.starts_with("--")).ok_or(USAGE.to_string());
    let result = if let Some(i) = args.iter().position(|a| a == "--dump-art") {
        value(i + 1).and_then(|folder| {
            let roms = DigDugRoms::load_from_extracted_dir(Path::new("roms/extracted"))?;
            Ok((dump_art(&roms, Path::new(folder))?, folder))
        })
    } else if let Some(i) = args.iter().position(|a| a == "--upscale-art") {
        value(i + 1).and_then(|source| {
            let folder = value(i + 2)?;
            if source == folder {
                return Err("the pack needs a different folder from the dumped art".into());
            }
            Ok((upscale_art(Path::new(source), Path::new(folder))?, folder))
        })
    } else {
        return None;
    };
    Some(match result {
        Ok((count, folder)) => {
            println!("Wrote {count} pictures to {folder}");
            0
        }
        Err(message) => {
            eprintln!("digdug: {message}");
            64
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprite_groups_and_character_colors_match_the_hardware() {
        assert_eq!((big_code(0x80), big_code(0x8F), big_code(0xCD)), (0x80, 0xBC, 0xF4));
        assert_eq!((char_color(0x7F, false), char_color(0x0C, false), char_color(0x8B, true)), (6, 0, 0x0B));
        assert_eq!(Art::Sprite { code: 0x2C, color: 5 }.path(), "sprite/2c_05.png");
    }

    #[test]
    fn enlarging_is_exact_and_shrinking_undoes_it() {
        let small = Image { w: 3, h: 2, px: vec![0xFF10_2030, 0, 0xFFFF_FFFF, 0xFF00_0000, 0xFF80_8080, 0x8001_0203] };
        let big = resize(&small, 12, 8);
        for (i, &p) in big.px.iter().enumerate() {
            assert_eq!(p, small.px[(i / 12 / 4) * 3 + i % 12 / 4]);
        }
        assert_eq!(resize(&big, 3, 2), small);
        // A half-covered pixel keeps its color and becomes half transparent.
        let edge = Image { w: 2, h: 1, px: vec![0xFFFF_0000, 0] };
        assert_eq!(resize(&edge, 1, 1).px, [0x80FF_0000]);
    }

    #[test]
    fn scale2x_rounds_diagonals_and_keeps_flat_areas() {
        let (a, b) = (0xFF00_0001, 0xFF00_0002);
        let flat = Image { w: 2, h: 2, px: vec![a; 4] };
        assert_eq!(scale2x(&flat).px, vec![a; 16]);
        let step = Image { w: 3, h: 3, px: vec![a, a, b, a, b, b, b, b, b] };
        let out = scale2x(&step);
        assert_eq!((out.px[2 * 6 + 2], out.px[2 * 6 + 3]), (a, b));
    }

    #[test]
    fn bleeding_colors_only_hidden_pixels() {
        let mut image = Image { w: 3, h: 1, px: vec![0xFF12_3456, 0, 0] };
        bleed(&mut image);
        assert_eq!(image.px, [0xFF12_3456, 0x0012_3456, 0x0012_3456]);
    }
}
