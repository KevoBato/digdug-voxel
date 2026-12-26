//! What comes up after the second rock, and the way out of the last monster.
use super::*;

const RIPE_FOR: u16 = 600;
const EATEN_FOR: u8 = 0x46;
const VEGGIES: usize = 0x1B57;
const KINDS: u8 = 18;

impl World {
    pub(super) fn hide_veggie(&mut self) {
        self.sprites[who::VEGGIE].put(0, 0xE0);
    }

    /// The last monster runs, and the sky opens for it.
    fn open_exit(&mut self) {
        if self.life.exit_open {
            return;
        }
        if self.life.exit_due {
            self.tiles[0x3A1] = tile::SKY;
            if matches!(self.tiles[0x3A2], 0x0E | 0x0F) {
                self.tiles[0x3A2] = tile::SKY;
            }
            [0x3C1, 0x3C2, 0x3E1, 0x3E2].into_iter().for_each(|at| self.tiles[at] = tile::SKY);
            self.ask(cue::LAST_ONE);
            self.life.exit_open = true;
        } else if !self.life.escaping {
            self.life.exit_timer = 0;
            if self.monsters.iter().filter(|m| m.gone).count() == MONSTERS - 1 {
                self.life.escaping = true;
                return;
            }
        }
        if self.life.escaping {
            if self.life.exit_timer == 30 {
                self.life.exit_due = true;
            } else {
                self.life.exit_timer += 1;
            }
        }
    }

    pub(super) fn run_veggie(&mut self) {
        self.open_exit();
        let Player { mut fallen, mut ripe, .. } = *self.player();
        fallen += u8::from(std::mem::take(&mut self.life.rock_fell));
        let mut wilted = false;
        if fallen == 2 {
            fallen = 3;
            self.grow_veggie();
        } else {
            if self.veggie.out {
                ripe += 1;
                if ripe == RIPE_FOR {
                    self.hide_veggie();
                    self.veggie.out = false;
                    wilted = true;
                }
            }
            if !wilted {
                // Whoever dies keeps the count from before.
                if self.life.dying || !(self.stages.here || self.demo) {
                    return;
                }
                self.eat();
            }
        }
        let p = self.player();
        (p.fallen, p.ripe) = (fallen, ripe);
    }

    fn grow_veggie(&mut self) {
        let kind = usize::from(self.round().min(KINDS) - 1);
        let [code, colour, worth, worth_code] = std::array::from_fn(|i| self.tables.sub[VEGGIES + 4 * kind + i]);
        self.veggie = Veggie { out: true, eaten: false, timer: EATEN_FOR, worth, worth_code, ..self.veggie };
        let s = &mut self.sprites[who::VEGGIE];
        s.show(code, colour);
        s.put(0x71, 0x80);
    }

    fn eat(&mut self) {
        let (me, it) = (self.sprites[who::DIGGER], self.sprites[who::VEGGIE]);
        self.veggie.eaten |= (me.x, me.y) == (it.x, it.y);
        if !self.veggie.eaten || self.veggie.timer == 0 {
            return;
        }
        self.veggie.timer -= 1;
        match self.veggie.timer {
            0x44 => {
                self.ask(cue::EAT);
                self.veggie.points_due = true;
                self.sprites[who::WORTH[0]].show(self.veggie.worth_code, 0);
                self.sprites[who::WORTH[1]].show(0x64, 0);
                self.show_worth(it.x.wrapping_sub(8), it.x.wrapping_add(8), it.y);
                self.hide_veggie();
            }
            2 => self.show_worth(0, 0, 0),
            1 => (self.veggie.timer, self.veggie.eaten) = (0, false),
            _ => {}
        }
    }

    /// One for each round, and big ones for tens.
    pub(super) fn plant_flowers(&mut self) {
        let round = digits(self.round());
        let (mut tens, mut ones) = (usize::from(round >> 4), usize::from(round & 15));
        if tens >= 7 {
            (tens, ones) = (6, 8);
        }
        let big = [0x43A, 0x452, 0x44C, 0x446, 0x440, 0x434, 0x42E][tens];
        let sub = &self.tables.sub;
        for n in 0..3 {
            let s = &mut self.sprites[who::FLOWERS + n];
            (s.x, s.y, s.code, s.colour) = (sub[big + n], sub[0x428 + n], sub[big + 3 + n], sub[0x42B + n]);
        }
        for n in 0..9 {
            let s = &mut self.sprites[who::FLOWER_BED + n];
            s.show(sub[0x416 + ones + n], 0x19);
            s.put(0x61 + 16 * n as u8, SURFACE);
        }
    }
}
