//! Plays the phone version by touch, at an iPhone 11's sizes. Pictures go to
//! `screenshots/` for looking at.
#![cfg(windows)]
use std::path::Path;

use digdug_re::gpu::Gpu;
use digdug_re::mobile::{Game, Input};
use digdug_re::modes::ViewMode;
use digdug_re::pad;
use digdug_re::rom::DigDugRoms;
use digdug_re::video::save_png;
use minifb::{Window, WindowOptions};

const DT: f32 = 1.0 / 60.0;

fn play(game: &mut Game, gpu: &mut Gpu, input: Input, frames: usize, size: (usize, usize)) {
    for _ in 0..frames {
        game.update(&input, DT, size);
        game.draw(gpu);
    }
}

#[test]
#[ignore = "needs local ROMs, a desktop and a graphics card"]
fn a_game_can_be_played_by_touch() {
    let roms = DigDugRoms::load_from_extracted_dir(Path::new("roms/extracted")).unwrap();
    let folder = std::env::temp_dir().join(format!("digdug-mobile-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all("screenshots").unwrap();
    let options = WindowOptions { borderless: true, none: true, title: false, ..Default::default() };
    // The whole screen on its side, and the part above the controls upright.
    for (name, size, insets) in [("wide", (1792, 828), [88, 0, 88, 42]), ("tall", (828, 1064), [0; 4])] {
        let mut window = Window::new("Dig Dug phone test", size.0, size.1, options).unwrap();
        window.update();
        let mut gpu = Gpu::new(&window).unwrap();
        let mut game = Game::new(roms.clone(), &folder);
        let mut synth = game.synth();
        let idle = Input { insets, ..Input::default() };
        let press = |buttons| Input { pad: pad::PadState { buttons, ..Default::default() }, ..idle };
        let mut shot = |game: &mut Game, gpu: &mut Gpu, what: &str| {
            game.draw(gpu);
            let picture = gpu.read_back(size.0, size.1);
            gpu.present();
            let lit = picture.iter().filter(|p| **p != 0).count();
            assert!(lit > picture.len() / 50, "{name} {what} is nearly black");
            let file = format!("screenshots/phone_{name}_{what}.png");
            save_png(Path::new(&file), &picture, size.0, size.1).unwrap();
        };

        play(&mut game, &mut gpu, idle, 60, size);
        shot(&mut game, &mut gpu, "title");
        assert!(!game.playing());
        // The pump button starts a game from the title.
        play(&mut game, &mut gpu, press(pad::A), 5, size);
        play(&mut game, &mut gpu, idle, 540, size);
        assert!(game.playing());
        let mut sound = [0i16; 2000];
        synth.fill(&mut sound);
        assert!(sound.iter().any(|s| *s != 0), "no sound");
        let mut drag = idle;
        drag.pad.left = (0.9, 0.1);
        play(&mut game, &mut gpu, drag, 40, size);
        for view in ["classic", "widescreen", "voxel", "first_person", "third_person"] {
            play(&mut game, &mut gpu, idle, 2, size);
            shot(&mut game, &mut gpu, view);
            play(&mut game, &mut gpu, press(pad::RB), 1, size);
        }
        assert_eq!(game.settings().view, ViewMode::Classic);

        play(&mut game, &mut gpu, idle, 1, size);
        play(&mut game, &mut gpu, press(pad::BACK), 1, size);
        assert!(game.menu_open());
        shot(&mut game, &mut gpu, "menu");
        // A tap beside the menu closes it; leaving the app opens it again.
        play(&mut game, &mut gpu, Input { tap: Some((1, 1)), ..idle }, 1, size);
        assert!(!game.menu_open());
        game.pause();
        assert!(game.menu_open() && game.playing());
        drop(gpu);
    }
    let _ = std::fs::remove_dir_all(&folder);
}
