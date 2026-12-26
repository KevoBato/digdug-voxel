//! The game with what is around it: buttons, credits, sound and pictures.
use std::sync::Arc;

use crate::native::sound::Voice;
use crate::native::{Controls, Rules, Stick, Tables, World, DOWN, LEFT, NOWHERE, RIGHT, UP};
use crate::rom::DigDugRoms;

pub const INPUT_UP: u8 = 0x01;
pub const INPUT_RIGHT: u8 = 0x02;
pub const INPUT_DOWN: u8 = 0x04;
pub const INPUT_LEFT: u8 = 0x08;
pub const INPUT_FIRE: u8 = 0x10;
pub const INPUT_START1: u8 = 0x20;
pub const INPUT_COIN: u8 = 0x40;
pub const INPUT_START2: u8 = 0x80;

const MOST_CREDITS: u8 = 99;

#[derive(Clone)]
pub struct Session {
    pub world: World,
    pub roms: Arc<DigDugRoms>,
    /// What is held down, as `INPUT_` bits.
    pub buttons: u8,
    pub credits: u8,
    pub ticks: u64,
    /// What to play in each half of the last tick.
    pub voices: [[Voice; 3]; 2],
    held: u8,
}

fn stick(buttons: u8, pressed: u8) -> Stick {
    let ways = [(INPUT_UP, UP), (INPUT_RIGHT, RIGHT), (INPUT_DOWN, DOWN), (INPUT_LEFT, LEFT)];
    let way = ways.iter().find(|(button, _)| buttons & button != 0).map_or(NOWHERE, |(_, way)| *way);
    Stick { way, fire: pressed & INPUT_FIRE != 0, held: buttons & INPUT_FIRE != 0 }
}

impl Session {
    pub fn new(roms: DigDugRoms) -> Self {
        let world = World::new(Arc::new(Tables::new(&roms)), Rules::default());
        Self { world, roms: Arc::new(roms), buttons: 0, credits: 0, ticks: 0, voices: Default::default(), held: 0 }
    }

    /// Back to the title. The best scores stay.
    pub fn restart(&mut self, rules: Rules) {
        self.world = self.world.restarted(rules);
        (self.credits, self.held, self.voices) = (0, 0, Default::default());
    }

    /// Goes on by a sixtieth of a second.
    pub fn tick(&mut self) {
        let pressed = self.buttons & !std::mem::replace(&mut self.held, self.buttons);
        if pressed & INPUT_COIN != 0 && self.credits < MOST_CREDITS {
            self.credits += 1;
        }
        if !self.world.playing {
            let price = match pressed {
                p if p & INPUT_START1 != 0 => 1,
                p if p & INPUT_START2 != 0 => 2,
                _ => 0,
            };
            if self.credits >= price {
                self.credits -= price;
            }
        }
        self.world.tick(Controls { credits: self.credits, stick: stick(self.buttons, pressed) });
        for voices in &mut self.voices {
            self.world.play_sounds();
            *voices = self.world.sounds.voices;
        }
        self.ticks += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stick_goes_one_way_at_a_time() {
        assert_eq!(stick(0, 0), Stick::default());
        assert_eq!(stick(INPUT_UP | INPUT_LEFT, 0).way, UP);
        assert_eq!(stick(INPUT_LEFT | INPUT_DOWN, 0).way, DOWN);
        let s = stick(INPUT_LEFT | INPUT_FIRE, INPUT_FIRE);
        assert_eq!(s, Stick { way: LEFT, fire: true, held: true });
        assert!(!stick(INPUT_FIRE, 0).fire);
    }

    #[test]
    #[ignore = "requires user-supplied Dig Dug Rev 2 ROMs; run with --include-ignored"]
    fn coins_start_games_and_a_restart_keeps_the_best_scores() {
        let roms = DigDugRoms::load_from_extracted_dir(std::path::Path::new("roms/extracted")).unwrap();
        let mut s = Session::new(roms);
        let press = |s: &mut Session, buttons| {
            for held in [buttons, buttons, 0, 0] {
                s.buttons = held;
                s.tick();
            }
        };
        press(&mut s, INPUT_START1);
        assert!(!s.world.playing);
        press(&mut s, INPUT_COIN);
        // One coin is not enough for two.
        press(&mut s, INPUT_START2);
        assert!(!s.world.playing && s.credits == 1);
        press(&mut s, INPUT_COIN);
        press(&mut s, INPUT_COIN);
        press(&mut s, INPUT_START2);
        assert!(s.world.playing && s.credits == 1);
        // Not in the middle of a game.
        press(&mut s, INPUT_START1);
        assert_eq!(s.credits, 1);
        s.world.best[0].score = 54_320;
        s.restart(Rules { lives: 5, ..Rules::default() });
        assert!(!s.world.playing && s.credits == 0);
        assert_eq!((s.world.best_score, s.world.rules.lives), (54_320, 5));
    }
}
