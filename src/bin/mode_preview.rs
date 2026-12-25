//! Renders every view mode from a hand-made scene (no ROMs needed) to PNG
//! files, for checking the renderers: `cargo run --release --bin mode_preview`.
use digdug_re::modes::{ModeRenderer, ViewMode, VoxelCamera};
use digdug_re::scene::{synthetic_scene, H, W};
use digdug_re::video::save_png;
use std::path::Path;

fn main() {
    let scene = synthetic_scene();
    // A flat stand-in for the classic frame.
    let mut arcade = vec![0u32; W * H];
    for (i, px) in arcade.iter_mut().enumerate() {
        let (x, y) = (i % W, i / W);
        *px = if scene.sprite_layer[i] != 0 {
            scene.sprite_layer[i]
        } else if scene.fg[i] != 0 && y >= 16 {
            0
        } else {
            scene.bg[i]
        } & 0xFFFFFF;
        let _ = x;
    }
    let out_dir = Path::new("screenshots");
    std::fs::create_dir_all(out_dir).unwrap();
    let mut buf = vec![0u32; 1280 * 720];
    let shots: [(&str, ViewMode, VoxelCamera, f32); 6] = [
        (
            "preview_classic",
            ViewMode::Classic,
            VoxelCamera::Overview,
            0.0,
        ),
        (
            "preview_widescreen",
            ViewMode::Widescreen,
            VoxelCamera::Overview,
            0.0,
        ),
        (
            "preview_voxel_overview",
            ViewMode::Voxel,
            VoxelCamera::Overview,
            0.0,
        ),
        (
            "preview_voxel_follow",
            ViewMode::Voxel,
            VoxelCamera::Follow,
            0.0,
        ),
        (
            "preview_voxel_orbit",
            ViewMode::Voxel,
            VoxelCamera::Overview,
            0.6,
        ),
        (
            "preview_first_person",
            ViewMode::FirstPerson,
            VoxelCamera::Overview,
            0.0,
        ),
    ];
    for (name, mode, cam, yaw) in shots {
        let mut r = ModeRenderer::new(mode);
        r.voxel_camera = cam;
        r.orbit_yaw = yaw;
        r.set_output_size(1280, 720);
        let (w, h) = r.render(&scene, &arcade, &mut buf);
        let path = out_dir.join(format!("{name}.png"));
        save_png(&path, &buf[..w * h], w, h).unwrap();
        println!("wrote {}", path.display());
    }
}
