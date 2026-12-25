//! Draws a made-up level (no ROMs needed) in every 3D view, to look at the
//! dirt, the rocks and the light, and times them:
//! `cargo run --release --example terrain_preview -- FOLDER [plain|detailed]`
use std::path::Path;
use std::time::Instant;

use digdug_re::modes::{ModeRenderer, ViewMode, VoxelCamera};
use digdug_re::scene::{Cell, PlayerView, Scene, SpriteImage, FIELD_BOTTOM, FIELD_TOP, H, PLAYER_SPRITE, SKY_BOTTOM, W};
use digdug_re::video::save_png;

fn hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h ^ h >> 13
}

/// A level laid out like the game's: four layers of dirt with specks, dug
/// tunnels with bumpy edges, a few rocks and plain balls for characters.
pub fn level() -> Scene {
    let mut s = Scene::new();
    let layers = [(0xFFB800u32, 0xDE6800u32), (0xDE6800, 0xFFB800), (0xB82100, 0xDE6800), (0x970000, 0xB82100)];
    let borders = [94, 152, 208];
    for y in 0..H {
        for x in 0..W {
            let i = y * W + x;
            (s.bg[i], s.cells[i]) = match y {
                _ if !(FIELD_TOP..FIELD_BOTTOM).contains(&y) => (0, Cell::Blank),
                _ if y < SKY_BOTTOM => (0x000097, Cell::Sky),
                _ => {
                    let wave = (x as i32 / 4 + x as i32 / 8 % 3) % 3;
                    let layer = borders.iter().filter(|b| y as i32 >= **b + wave).count();
                    let (dirt, speck) = layers[layer];
                    // Specks two pixels wide, one or two in every 8x4 block.
                    let (bx, by) = (x as i32 / 8, y as i32 / 4);
                    let h = hash(bx, by);
                    let at = |n: u32| (bx * 8 + (n % 7) as i32, by * 4 + (n / 7 % 4) as i32);
                    let on = [h % 28, (h >> 8) % 28].iter().any(|n| {
                        let (sx, sy) = at(*n);
                        y as i32 == sy && (sx..sx + 2).contains(&(x as i32))
                    });
                    (if on { speck } else { dirt }, Cell::Dirt)
                }
            };
            s.ground[i] = s.cells[i];
        }
    }
    let bump = [0, 1, 1, 0, -1, 0, 1, 0i32];
    let mut dig = |x0: i32, y0: i32, x1: i32, y1: i32| {
        for y in y0 - 1..y1 + 1 {
            for x in x0 - 1..x1 + 1 {
                let (l, r) = (x0 - bump[(y & 7) as usize], x1 + bump[(y + 3 & 7) as usize]);
                let (t, b) = (y0 - bump[(x & 7) as usize], y1 + bump[(x + 3 & 7) as usize]);
                // Round corners.
                let corner = ((x - l).min(r - 1 - x)) + ((y - t).min(b - 1 - y));
                if x >= l && x < r && y >= t && y < b && corner >= 3 && y >= SKY_BOTTOM as i32 {
                    let i = y as usize * W + x as usize;
                    (s.cells[i], s.ground[i], s.fg[i]) = (Cell::Tunnel, Cell::Tunnel, 0xFF00_0000);
                }
            }
        }
    };
    dig(97, 30, 111, 160);
    dig(97, 146, 172, 160);
    dig(20, 72, 34, 136);
    dig(148, 72, 204, 86);
    dig(36, 194, 92, 208);
    dig(150, 180, 164, 246);
    let mut put = |slot: usize, code: u8, x: i32, y: i32, rgb: Option<u32>| {
        let mut pixels = vec![0xFF97_4700; 256];
        if let Some(rgb) = rgb {
            for (i, p) in pixels.iter_mut().enumerate() {
                let (dx, dy) = (i as i32 % 16 - 8, i as i32 / 16 - 8);
                *p = if dx * dx + dy * dy <= 26 { 0xFF00_0000 | rgb } else { 0 };
            }
        }
        s.sprites.push(SpriteImage { slot, code, x, y, w: 16, h: 16, flip_x: false, pixels });
    };
    put(PLAYER_SPRITE, 0xFE, 140, 145, Some(0xE8E8E8));
    put(50, 0xFE, 170, 71, Some(0x30A0A0));
    put(51, 0xFE, 60, 193, Some(0x30A0A0));
    put(30, 0x1E, 66, 104, None);
    put(31, 0x1E, 172, 158, None);
    put(32, 0x1E, 48, 160, None);
    put(33, 0x74, 100, 128, None);
    put(34, 0x75, 98, 100, None);
    s.in_game = true;
    s.player = Some(PlayerView { cx: 148.0, cy: 153.0, facing: 2, harpoon: false });
    s
}

/// Name, view, camera, zoom, and where the player is and faces.
pub const SHOTS: [(&str, ViewMode, VoxelCamera, f32, (f32, f32, u8)); 7] = [
    ("whole", ViewMode::Voxel, VoxelCamera::Overview, 1.0, (148.0, 153.0, 2)),
    ("follow", ViewMode::Voxel, VoxelCamera::Follow, 1.0, (148.0, 153.0, 2)),
    ("rock-close", ViewMode::Voxel, VoxelCamera::Follow, 0.6, (84.0, 116.0, 2)),
    ("rocks-broken", ViewMode::Voxel, VoxelCamera::Follow, 0.6, (104.0, 130.0, 4)),
    ("third-person", ViewMode::ThirdPerson, VoxelCamera::Overview, 1.0, (150.0, 153.0, 6)),
    ("first-person", ViewMode::FirstPerson, VoxelCamera::Overview, 1.0, (112.0, 153.0, 2)),
    ("first-person-up", ViewMode::FirstPerson, VoxelCamera::Overview, 1.0, (104.0, 90.0, 0)),
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = Path::new(args.get(1).map_or("screenshots", |s| s));
    std::fs::create_dir_all(dir).unwrap();
    let mut scene = level();
    let arcade: Vec<u32> = scene.bg.iter().zip(&scene.cells).map(|(b, c)| if *c == Cell::Tunnel { 0 } else { *b }).collect();
    let (w, h) = (1920, 1080);
    let mut out = vec![0u32; w * h];
    for (name, mode, camera, zoom, (x, y, facing)) in SHOTS {
        let p = &mut scene.sprites[0];
        // Out of the way when the rocks are what matters.
        let hidden = name.starts_with("rock");
        (p.x, p.y) = if hidden { (-200, 60) } else { (x as i32 - 8, y as i32 - 8) };
        scene.player = Some(PlayerView { cx: x, cy: y, facing, harpoon: false });
        let mut r = ModeRenderer::new(mode);
        r.voxel_camera = camera;
        r.set_zoom(zoom);
        r.show_hud = false;
        r.detailed = args.get(2).map_or(true, |s| s != "plain");
        r.set_output_size(w, h);
        let first = Instant::now();
        r.render(&scene, &arcade, &mut out);
        let first = first.elapsed().as_secs_f32() * 1000.0;
        let start = Instant::now();
        for _ in 0..5 {
            r.render(&scene, &arcade, &mut out);
        }
        println!("{name}: {:.1} ms a frame on the processor (the first {first:.0} ms)", start.elapsed().as_secs_f32() * 200.0);
        save_png(&dir.join(format!("{name}.png")), &out, w, h).unwrap();
    }
}
