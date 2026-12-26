//! The graphics card must draw the same game as the processor.
use std::path::Path;

use digdug_re::gpu::Gpu;
use digdug_re::hardware::DigDugMachine;
use digdug_re::modes::{counter_overlays, ModeRenderer, Overlay, ViewMode, VoxelCamera};
use digdug_re::rom::DigDugRoms;
use digdug_re::scene::{synthetic_scene, PlayerView, Scene, SpriteImage};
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
                // Frame 100 is the test grid at power-on: nothing but thin white lines,
                // where half a pixel already counts as different.
                let limit = match (detailed, f) {
                    (false, _) => 8,
                    (true, 100) => 22,
                    (true, _) => 14,
                };
                assert!(different * 100 < w * h * limit, "frame {f} {mode:?} {camera:?} {detailed}: {different} pixels differ");
            }
        }
    }
}

/// A made-up level with a rock and an enemy, and the card to draw it with.
/// None where there is no card to test.
fn test_card(name: &str, (w, h): (usize, usize)) -> Option<(Gpu, Window, Scene)> {
    let options = WindowOptions { borderless: true, none: true, title: false, topmost: true, ..Default::default() };
    let mut window = Window::new(name, w, h, options).unwrap();
    window.update();
    let gpu = match Gpu::new(&window) {
        Ok(gpu) => gpu,
        Err(e) => {
            eprintln!("skipped: {e}");
            return None;
        }
    };
    let mut scene = synthetic_scene();
    scene.ground.clone_from(&scene.cells);
    let rock = SpriteImage { slot: 30, code: 0x1E, x: 130, y: 100, ..scene.sprites[3].clone() };
    scene.sprites.push(rock);
    Some((gpu, window, scene))
}

fn far(a: u32, b: u32) -> bool {
    [16, 8, 0].iter().any(|s| ((a >> s) & 255).abs_diff((b >> s) & 255) > 24)
}

const VIEWS: [(ViewMode, VoxelCamera); 4] = [
    (ViewMode::Voxel, VoxelCamera::Overview),
    (ViewMode::Voxel, VoxelCamera::Follow),
    (ViewMode::ThirdPerson, VoxelCamera::Overview),
    (ViewMode::FirstPerson, VoxelCamera::Overview),
];

/// Switching to the plain dirt a second time once drew no dirt at all.
#[test]
#[ignore = "needs a desktop and a graphics card"]
fn dirt_stays_when_the_look_and_the_view_change_back_and_forth() {
    let (w, h) = (640, 360);
    let Some((mut gpu, mut window, mut scene)) = test_card("Dig Dug look test", (w, h)) else { return };
    let arcade = vec![0x404040u32; ARCADE_WIDTH * ARCADE_HEIGHT];
    let mut expected = vec![0u32; w * h];
    let mut r = ModeRenderer::new(ViewMode::Voxel);
    r.set_output_size(w, h);
    let mut check = |r: &mut ModeRenderer, scene: &Scene, step: &str| {
        // Until the camera has turned to where a new one would start.
        for frame in 0..16 {
            let (terrain, plan) = r.plan_for_gpu(scene, None, 1.0, 1.0);
            gpu.draw_3d(terrain, &plan, &arcade);
            let drawn = gpu.read_back(w, h);
            gpu.present();
            window.update();
            if frame < 14 {
                continue;
            }
            // What the processor draws from nothing.
            let mut fresh = ModeRenderer::new(r.mode);
            fresh.voxel_camera = r.voxel_camera;
            fresh.detailed = r.detailed;
            fresh.curve = r.curve;
            fresh.set_output_size(w, h);
            fresh.render(scene, &arcade, &mut expected);
            let different = expected.iter().zip(&drawn).filter(|(a, b)| far(**a, **b)).count();
            assert!(different * 100 < w * h * 14, "{step}: {different} pixels differ");
        }
    };
    // N over and over in each view, and N between views.
    for (mode, camera) in VIEWS {
        (r.mode, r.voxel_camera) = (mode, camera);
        for detailed in [true, false, true, false, true, false] {
            r.detailed = detailed;
            check(&mut r, &scene, &format!("{mode:?} {camera:?}, detailed {detailed}"));
            // Curved, and flat again.
            for curve in [1, 3, 0] {
                r.curve = curve;
                check(&mut r, &scene, &format!("{mode:?} {camera:?}, detailed {detailed}, curve {curve}"));
            }
        }
    }
    for step in 0..12usize {
        (r.mode, r.voxel_camera) = VIEWS[step % 4];
        r.detailed = step % 3 != 0;
        r.curve = step as u32 / 2 % 4;
        // Digging too, sometimes while the other look is on.
        for y in 150..160 {
            let i = y * ARCADE_WIDTH + 192 + step;
            (scene.cells[i], scene.ground[i]) = (digdug_re::scene::Cell::Tunnel, digdug_re::scene::Cell::Tunnel);
        }
        scene.generation += 1;
        let step = format!("step {step}, {:?}, detailed {}", r.mode, r.detailed);
        check(&mut r, &scene, &step);
    }
}

/// The score, map and frame rate are on every frame, in every view and look.
#[test]
#[ignore = "needs a desktop and a graphics card"]
fn every_frame_has_the_score_map_and_frame_rate() {
    let (w, h) = (1280, 720);
    let Some((mut gpu, mut window, mut scene)) = test_card("Dig Dug score test", (w, h)) else { return };
    let arcade = vec![0xE0E0E0u32; ARCADE_WIDTH * ARCADE_HEIGHT];
    let mut r = ModeRenderer::new(ViewMode::Voxel);
    r.set_output_size(w, h);
    for frame in 0..240usize {
        (r.mode, r.voxel_camera) = VIEWS[frame / 60];
        r.detailed = frame / 15 % 2 == 0;
        if frame % 4 == 0 {
            scene.generation += 1;
            let x = 40.0 + frame as f32 / 2.0;
            scene.player = Some(PlayerView { cx: x, cy: 160.0, facing: 2, harpoon: false });
        }
        let (terrain, mut plan) = r.plan_for_gpu(&scene, None, 1.0, 1.0 / 240.0);
        counter_overlays(&mut plan.overlays, "1262 FPS", 8, 600, 2, 0x60FF60);
        gpu.draw_3d(terrain, &plan, &arcade);
        let drawn = gpu.read_back(w, h);
        gpu.present();
        window.update();
        let at = |x: i32, y: i32| drawn[y as usize * w + x as usize];
        // The arcade picture is one bright colour here, so the score and the
        // map show as that.
        let (mut strips, mut maps) = (0, 0);
        for o in &plan.overlays {
            match *o {
                Overlay::Strip { x, y, .. } => {
                    assert!(!far(at(x + 3, y + 3), 0xE0E0E0), "frame {frame}: no score");
                    strips += 1;
                }
                Overlay::Map { x, y, w: mw, h: mh } => {
                    assert!(!far(at(x + mw / 2, y + mh / 2), 0xE0E0E0), "frame {frame}: no map");
                    assert!(!far(at(x - 1, y + mh / 2), 0x606070), "frame {frame}: no frame around the map");
                    maps += 1;
                }
                Overlay::Fill { x, y, rgb: 0x60FF60, .. } => {
                    assert!(!far(at(x, y), 0x60FF60), "frame {frame}: no frame rate");
                }
                _ => {}
            }
        }
        assert_eq!((strips, maps), (2, 1));
    }
}
