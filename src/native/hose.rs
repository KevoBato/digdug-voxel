//! The hose, and pumping.
use super::*;

/// How long the hose is on its way.
const REACH: u8 = 0x32;
const DEMO_REACH: u8 = 0x36;
/// The digger only gets it ready until this is left.
const READY: u8 = 0x32;

fn fits(vertical: bool, t: u8) -> bool {
    let along = if vertical { [2, 3] } else { [8, 9] };
    along.contains(&t) || matches!(t, tile::SKY | 0x8D) || t & 0x7F == tile::OPEN
}

impl World {
    /// The button already counts in the tick the walk down ends.
    fn trigger(&self) -> Stick {
        if self.demo { self.script.stick } else { self.controls.stick }
    }

    pub(super) fn lose_hose(&mut self) {
        self.hide_hose();
        self.hose.hooked = false;
        self.hose.out = false;
    }

    fn take_back_hose(&mut self) {
        self.hide_hose();
        self.hose.out = false;
        self.hose.left = 0;
    }

    pub(super) fn use_hose(&mut self) {
        if self.life.dying {
            self.take_back_hose();
        } else if self.hose.hooked {
            self.pump();
        } else if !self.hose.out {
            if self.trigger().fire {
                self.shoot();
            }
        } else if self.hose.left > READY {
            self.hose.left -= 1;
        } else {
            self.reach();
        }
    }

    fn shoot(&mut self) {
        let me = self.sprites[who::DIGGER];
        let h = &mut self.hose;
        h.out = true;
        h.left = if self.demo { DEMO_REACH } else { REACH };
        h.way = self.digger.way;
        h.who = None;
        let looks = if h.way & 2 != 0 { 0x0FBB } else { 0x0FC3 };
        for n in 0..4 {
            let look = looks + 2 * n;
            let (code, colour) = (self.tables.main[look], self.tables.main[look + 1]);
            self.sprites[who::HOSE.start + n] = Sprite { code, colour, ..me };
        }
        self.ask(cue::SHOOT);
    }

    fn reach(&mut self) {
        if self.hose.left < 6 {
            return self.take_back_hose();
        }
        let tip = self.sprites[who::HOSE.start + 2];
        if tip.y < SURFACE {
            return self.take_back_hose();
        }
        let on = four_tiles(tip.x, tip.y);
        let edge = match self.hose.way {
            UP => [on[0], on[1]],
            RIGHT => [on[1], on[3]],
            DOWN => [on[2], on[3]],
            _ => [on[0], on[2]],
        };
        let (vertical, near) = (self.hose.way & 2 == 0, self.hose.left >= 0x2C);
        let free = |&at: &i32| {
            let t = self.tile(at);
            if near { t != tile::DIRT } else { fits(vertical, t) }
        };
        if !edge.iter().all(free) {
            return self.take_back_hose();
        }
        self.hose.popping = false;
        self.draw_out_hose();
        if self.sprites[who::HOSE.start + 2].y >= 0xF2 {
            return self.take_back_hose();
        }
        self.hit_with_hose();
    }

    fn draw_out_hose(&mut self) {
        let h = &mut self.hose;
        h.left = h.left.saturating_sub(2);
        for (n, from) in [0x12, 0x22, 0xFF].into_iter().enumerate() {
            if h.left >= from {
                continue;
            }
            let s = &mut self.sprites[who::HOSE.start + n];
            match h.way {
                UP => s.y = s.y.wrapping_sub(2),
                RIGHT => s.x = s.x.wrapping_add(2),
                DOWN => s.y = s.y.wrapping_add(2),
                _ => s.x = s.x.wrapping_sub(2),
            }
        }
    }

    fn hit_with_hose(&mut self) {
        let tip = self.sprites[who::HOSE.start + 2];
        let way = self.hose.way;
        let Some(i) = self.monsters.iter().position(|m| !m.crushed && !m.gone && touches(tip, way, m)) else {
            return;
        };
        self.hose.who = Some(i);
        self.hose.hooked = true;
        self.hose.out = false;
        self.hose.pumping = false;
        self.pump_up();
        self.draw_out_hose();
        self.draw_out_hose();
    }

    fn pump(&mut self) {
        if self.hose.popping {
            return;
        }
        let held = self.trigger().held;
        if !self.hose.armed {
            (self.hose.pumping, self.hose.armed, self.hose.cycle) = (false, held, 0);
            return;
        }
        self.hose.cycle += 1;
        match self.hose.cycle & 31 {
            0..=8 | 0x12 => self.hose.pumping = false,
            9 => {
                self.hose.pumping = true;
                self.pump_up();
            }
            0x0A..=0x11 => {}
            part => {
                if part == 31 {
                    self.hose.cycle = 0;
                }
                if !held {
                    self.hose.armed = false;
                }
            }
        }
    }

    fn pump_up(&mut self) {
        let Some(i) = self.hose.who else { return };
        let lasts = self.air_lasts();
        self.monsters[i].air_timer = lasts;
        if self.monsters[i].shrank {
            return;
        }
        self.ask(cue::PUMP);
        let m = &mut self.monsters[i];
        if m.crushed || m.air == 4 {
            return;
        }
        m.air += 1;
        m.grew |= matches!(m.air, 2 | 3);
        if m.air < 4 {
            return;
        }
        m.gone = true;
        m.air_timer = 0x16;
        let m = *m;
        self.ask(cue::POP);
        self.hose.popping = true;
        if m.fygar && self.pace < 10 {
            self.pace += 1;
        }
        // Deeper is worth more, and so is a fygar from the side.
        let y = if m.y >= 0x20 { m.y - 8 } else { m.y };
        let depth = usize::from(y >> 6);
        let (worth, code) = if m.fygar && self.digger.way & 2 != 0 {
            (depth + 5, [0x3B, 0x3D, 0x3E, 0x3F][depth])
        } else {
            (depth + 1, 0x39 + depth as u8)
        };
        self.add_worth(worth);
        self.name_worth(code);
        self.sprites[who::WORTH[0]].y = 1;
    }

    /// The numbers for it, wherever they are.
    pub(super) fn name_worth(&mut self, code: u8) {
        for (at, code) in who::WORTH.into_iter().zip([code, 0x47]) {
            let s = &mut self.sprites[at];
            s.show(code, 10);
            s.flip = 0;
        }
    }
}

/// Whether the tip is in the monster, seen the way it goes.
fn touches(tip: Sprite, way: u8, m: &Monster) -> bool {
    let vertical = way & 2 == 0;
    let backwards = matches!(way, DOWN | RIGHT);
    let (dx, dy) = (tip.x.wrapping_sub(m.x), tip.y.wrapping_sub(m.y));
    let (across, along) = if vertical { (dx, dy) } else { (dy, dx) };
    if m.big() {
        let across = across.wrapping_add(if vertical { 3 } else { 7 });
        let along = if backwards { along.wrapping_add(16) } else { along };
        across < 0x12 && along.wrapping_sub(if vertical { 3 } else { 7 }) < 0x12
    } else {
        let along = if backwards { !along } else { along };
        across.wrapping_add(8) < 0x0C && along.wrapping_sub(2) < 0x0C
    }
}
