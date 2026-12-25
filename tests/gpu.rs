//! The graphics card must draw the same game as the processor.
use std::path::Path;

use digdug_re::gpu::Gpu;
use digdug_re::hardware::DigDugMachine;
use digdug_re::modes::{ModeRenderer, ViewMode, VoxelCamera};
use digdug_re::rom::DigDugRoms;
use digdug_re::scene::Scene;
use digdug_re::video::{render_arcade_frame, ARCADE_HEIGHT, ARCADE_WIDTH};
use minifb::{Window, WindowOptions};

#[test]
#[ignore = "needs local ROMs, a desktop and a graphics card"]
fn graphics_card_pictures_match_the_processor() {
    let roms = DigDugRoms::load_from_extracted_dir(Path::new("roms/extracted")).unwrap();
    let mut machine = DigDugMachine::new_unbooted(roms);
    let mut scene = Scene::new();
    let mut arcade = Box::new([0u32; ARCADE_WIDTH * ARCADE_HEIGHT]);
    let (w, h) = (640, 360);
    let options = WindowOptions { borderless: true, none: true, title: false, topmost: true, ..Default::default() };
    let mut window = Window::new("Dig Dug graphics test", w, h, options).unwrap();
    window.update();
    let mut gpu = match Gpu::new(&window) {
        Ok(gpu) => gpu,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    let mut expected = vec![0u32; w * h];
    for f in 0..=1500usize {
        machine.bus.buttons = match f {
            205..=210 => 0x40,
            225..=230 => 0x20,
            _ => 0,
        };
        machine.run_frame();
        if ![100, 700, 1500].contains(&f) {
            continue;
        }
        scene.update(&machine.bus.shared_ram, machine.bus.video_latch, &machine.bus.roms);
        render_arcade_frame(&machine.bus.shared_ram, machine.bus.video_latch, &machine.bus.roms, &mut arcade);
        for (mode, camera) in [
            (ViewMode::Voxel, VoxelCamera::Overview),
            (ViewMode::Voxel, VoxelCamera::Follow),
            (ViewMode::ThirdPerson, VoxelCamera::Overview),
        ] {
            for detailed in [false, true] {
                let mut r = ModeRenderer::new(mode);
                r.voxel_camera = camera;
                r.detailed = detailed;
                r.set_output_size(w, h);
                r.render(&scene, &arcade[..], &mut expected);
                let mut r = ModeRenderer::new(mode);
                r.voxel_camera = camera;
                r.detailed = detailed;
                r.set_output_size(w, h);
                let (terrain, plan) = r.plan_for_gpu(&scene, None, 1.0, 1.0 / 60.0);
                gpu.draw_3d(terrain, &plan, &arcade[..]);
                let drawn = gpu.read_back(w, h);
                gpu.present();
                window.update();
                let far = |a: u32, b: u32| [16, 8, 0].iter().any(|s| ((a >> s) & 255).abs_diff((b >> s) & 255) > 24);
                let different = expected.iter().zip(&drawn).filter(|(a, b)| far(**a, **b)).count();
                // The card leaves out far-off bumps, which the processor keeps.
                // Speckles and edges land up to a pixel apart; anything more is wrong.
                assert!(different * 100 < w * h * if detailed { 14 } else { 8 }, "frame {f} {mode:?} {camera:?} {detailed}: {different} pixels differ");
            }
        }
    }
}
