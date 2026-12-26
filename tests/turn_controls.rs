//! First- and third-person steering against the real game, which turns Dig
//! Dug only at grid lines.
use digdug_re::hardware::*;
use digdug_re::modes::{RelativeControls, Steering};
use digdug_re::rom::DigDugRoms;
use digdug_re::scene::Scene;
use std::path::Path;

const NONE: [bool; 4] = [false; 4];
const FORWARD: [bool; 4] = [true, false, false, false];
const BACK: [bool; 4] = [false, true, false, false];
const LEFT: [bool; 4] = [false, false, true, false];
const RIGHT: [bool; 4] = [false, false, false, true];

struct Game {
    machine: DigDugMachine,
    scene: Scene,
    steering: RelativeControls,
}

impl Game {
    fn start() -> Self {
        let roms = DigDugRoms::load_from_extracted_dir(Path::new("roms/extracted"))
            .expect("install your own Dig Dug Rev 2 ROMs in roms/extracted");
        let mut game = Self { machine: DigDugMachine::new(roms), scene: Scene::new(), steering: Default::default() };
        for frame in 0..700 {
            let buttons = match frame {
                5..=10 => INPUT_COIN,
                25..=30 => INPUT_START1,
                _ => 0,
            };
            game.tick(buttons);
        }
        assert!(game.scene.in_game);
        game
    }

    fn tick(&mut self, buttons: u8) {
        self.machine.bus.buttons = buttons;
        self.machine.run_frame();
        let bus = &self.machine.bus;
        self.scene.update(&bus.shared_ram, bus.video_latch, &bus.roms);
    }

    fn facing(&self) -> u8 {
        self.scene.player.expect("Dig Dug is on the field").facing
    }

    /// Holds the stick for some ticks and returns how often he turned.
    fn hold(&mut self, held: [bool; 4], ticks: usize) -> usize {
        let mut turns = 0;
        for _ in 0..ticks {
            let before = self.facing();
            let buttons = self.steering.joystick(Steering::Behind, Some(before), held, false);
            self.tick(buttons);
            turns += usize::from(self.facing() != before);
        }
        turns
    }
}

#[test]
#[ignore = "requires user-supplied Dig Dug Rev 2 ROMs; run with --include-ignored"]
fn every_tap_makes_one_turn_wherever_dig_dug_is() {
    for tap in [2, 6, 12] {
        for walk in [3, 9, 17] {
            let mut game = Game::start();
            for (way, quarters) in [(RIGHT, 1), (RIGHT, 1), (LEFT, 3), (BACK, 2), (LEFT, 3), (RIGHT, 1)] {
                game.hold(FORWARD, walk);
                let want = (game.facing() + quarters * 2) & 6;
                let turns = game.hold(way, tap) + game.hold(NONE, 45);
                assert_eq!((turns, game.facing()), (1, want), "tap {tap}, walk {walk}");
            }
        }
    }
}

#[test]
#[ignore = "requires user-supplied Dig Dug Rev 2 ROMs; run with --include-ignored"]
fn a_held_stick_turns_once() {
    for way in [RIGHT, LEFT, BACK] {
        assert_eq!(Game::start().hold(way, 150), 1);
    }
}

#[test]
#[ignore = "requires user-supplied Dig Dug Rev 2 ROMs; run with --include-ignored"]
fn back_then_on_comes_home_without_swinging_the_camera() {
    let mut game = Game::start();
    let start = game.facing();
    game.hold(BACK, 60);
    assert_eq!((game.facing(), game.steering.view()), ((start + 4) & 6, Some(start)));
    game.hold(FORWARD, 60);
    assert_eq!((game.facing(), game.steering.view()), (start, None));
}
