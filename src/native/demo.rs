//! What the digger does in a tick, and playing from written down buttons.
use super::*;

impl Script {
    /// The stick stays as it was until the first line is read.
    pub(super) fn start(&mut self, at: usize, lines: u8) {
        *self = Self { at, lines, stick: self.stick, ..Default::default() };
    }

    /// False once there is nothing more.
    fn read(&mut self, sub: &[u8]) -> bool {
        if self.lines == 0 {
            return false;
        }
        if self.ticks == 0 {
            self.byte = sub[self.at];
            self.ticks = u16::from_be_bytes([sub[self.at + 1], sub[self.at + 2]]);
            self.at += 3;
            self.lines -= 1;
            if self.ticks == 0 {
                self.lines = 0;
                return false;
            }
        }
        self.ticks -= 1;
        self.stick = Stick::from_script(self.byte);
        true
    }
}

/// The walk down to the start.
const WALK_IN: (usize, u8) = (0x0487, 10);

impl World {
    pub(super) fn run_scenes(&mut self) {
        self.set_speeds();
        if self.name_due && !self.name_held {
            return self.mend_corners();
        }
        if self.title_on || self.demo {
            return self.run_title();
        }
        let p = self.players[self.turn];
        if !p.walk_begun {
            if self.sounding(cue::START) {
                self.player().walk_begun = true;
                self.script.start(WALK_IN.0, WALK_IN.1);
                self.plant_flowers();
            }
            return self.mend_corners();
        }
        self.walking_in = !p.walked;
        if p.walked {
            let there = self.life.ready_left == 0 && self.stages.here && !self.life.dying;
            if there && !self.life.ready_shown {
                self.plant_flowers();
            }
            if !there || !self.life.ready_shown {
                self.run_veggie();
                return self.mend_corners();
            }
        }
        self.play_digger();
    }

    pub(super) fn play_digger(&mut self) {
        self.run_timers();
        if self.life.dying || !(self.walking_in || self.life.begun) {
            return self.mend_corners();
        }
        if self.walking_in || self.demo {
            let tables = self.tables.clone();
            if !self.script.read(&tables.sub) {
                return;
            }
        }
        if self.hose.out {
            self.draw_digger();
        } else if self.life.crushed {
            self.sprites[who::PUMP].put(0, 0);
            self.sprites[who::DIGGER].code = 0x1C + u8::from(self.digger.way & 2 != 0);
        } else if self.hose.hooked && self.holds_on() {
            self.draw_pumping();
        } else {
            self.walk();
            self.hose.armed = false;
        }
        self.dig();
        self.run_veggie();
        let hurt = self.life.crushed || self.life.crushed_flat;
        let me = self.sprites[who::DIGGER];
        let (x, y) = if hurt || self.digger.in_tunnel { (0, 0) } else { (me.x, me.y) };
        self.sprites[who::MARK].put(x, y);
        let walks = !hurt && !self.life.dying && !self.hose.hooked && self.orders().way != NOWHERE;
        self.sounds.asked[cue::WALK] = u8::from(walks);
        self.mend_corners();
    }

    /// Walking away lets go, though not at once.
    fn holds_on(&mut self) -> bool {
        let stick = self.orders();
        if stick.way == NOWHERE || stick.held {
            self.hose.let_go = 1;
            return true;
        }
        if self.hose.let_go > 0 {
            self.hose.let_go -= 1;
            return true;
        }
        (self.hose.hooked, self.hose.cycle) = (false, 0);
        self.hide_hose();
        false
    }

    fn draw_pumping(&mut self) {
        let me = self.sprites[who::DIGGER];
        let way = if self.hose.pumping { self.digger.way } else { self.hose.way };
        let code = 8 + 4 * u8::from(way & 2 != 0) + u8::from(self.hose.pumping);
        self.sprites[who::DIGGER].code = code;
        self.sprites[who::PUMP] = Sprite { code: code + 2, colour: 7, ..me };
    }

    fn run_timers(&mut self) {
        let left = self.monsters.iter().filter(|m| !m.gone).count();
        if self.demo && left == 1 {
            self.title.counter = title::OVER;
        }
        let l = &mut self.life;
        l.quick |= l.hurry == 0x960;
        if l.hurry == 0x96 && !l.warned {
            l.warned = true;
            if !l.escaping {
                self.sounds.asked[cue::HURRY] = 1;
            }
        }
        if l.hurry == 0 {
            l.quickest = true;
        } else {
            l.hurry -= 1;
        }
        // With few of them left, it does not take that long.
        let round = self.players[self.turn].round;
        let few = 2 + usize::from(round / 4);
        if !l.few_left && left > 0 && (round >= 0x18 || left < few) {
            (l.hurry, l.few_left) = (0x104, true);
        }
    }
}
