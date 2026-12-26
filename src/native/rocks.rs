//! Rocks: what holds them, and what they fall on.
use super::*;

const WOBBLES: u8 = 0x0C;
const LIES_BROKEN: u8 = 0x14;

impl World {
    pub(super) fn move_rock(&mut self, n: usize) {
        let r = self.rocks[n];
        if r.gone {
            return;
        }
        if r.breaking {
            return self.stay_broken(n);
        }
        let free = r.x != 0 && r.y < 0xF0 && self.nothing_under(&r);
        self.life.rock_falling |= free;
        let r = &mut self.rocks[n];
        r.free = free;
        r.loose |= free;
        if !r.loose {
            return;
        }
        if !r.free {
            return self.break_rock(n);
        }
        if !r.wobbling {
            (r.wobbling, r.timer) = (true, WOBBLES);
            return;
        }
        let left = r.timer;
        match left {
            0x0C | 6 => self.sprites[who::ROCKS + n].code = 0x1F,
            9 | 3 => self.sprites[who::ROCKS + n].code = 0x1E,
            0..=8 => {
                // Whoever comes up turns around.
                for m in self.monsters.iter_mut().filter(|m| m.way & 7 == UP) {
                    m.way = DOWN;
                }
            }
            _ => {}
        }
        if left == 0 {
            return self.fall(n);
        }
        if left == 1 {
            self.ask(cue::ROCK_FALLS);
        }
        self.rocks[n].timer -= 1;
    }

    /// Whether the tunnel under it is dug all the way across.
    fn nothing_under(&mut self, r: &Rock) -> bool {
        let on = four_tiles(r.x, r.y);
        let (left, right) = (self.tile(on[2] + 1), self.tile(on[3] + 1));
        if left != tile::DIRT && right != tile::DIRT {
            self.open_up(on[2]);
            self.open_up(on[3]);
        }
        let (left, right) = (self.tile(on[2] + 1), self.tile(on[3] + 1));
        matches!(left, 1 | 3 | 5..=9 | 12) && matches!(right, 0 | 2 | 4 | 8..=12)
    }

    fn open_up(&mut self, at: i32) {
        if self.tile(at - 1) == tile::DIRT {
            return;
        }
        let opened = match self.tile(at) {
            0 | 4 | 10 | 11 => 2,
            1 | 5..=7 => 3,
            8 | 9 => tile::OPEN,
            _ => return,
        };
        self.set_tile(at, opened);
    }

    fn fall(&mut self, n: usize) {
        let r = self.rocks[n];
        let me = &mut self.sprites[who::DIGGER];
        if self.life.crushed {
            me.y = me.y.wrapping_add(8).min(0xEE);
        } else if r.x.abs_diff(me.x) < 7 && me.y.wrapping_sub(r.y) < 0x12 {
            me.flip = 0;
            me.y = me.y.wrapping_sub(2);
            self.life.crushed = true;
            self.rocks[n].hit = true;
            self.ask(cue::CRUSH);
        }
        for i in 0..MONSTERS {
            let m = &mut self.monsters[i];
            if m.crushed {
                m.y = m.y.wrapping_add(8);
                continue;
            }
            if m.air == 4 || m.y.wrapping_sub(r.y) >= 0x0C {
                continue;
            }
            if m.code >= 0x3F {
                let under = if r.x < m.x { m.x - r.x < 9 } else { r.x - m.x < 0x19 };
                if !under {
                    continue;
                }
                (m.x, m.y) = (m.x.wrapping_add(8), r.y.wrapping_add(8));
                m.flatten();
            } else if r.x.abs_diff(m.x) >= 0x0C {
                continue;
            }
            m.crushed = true;
            m.air = 0;
            m.y = m.y.wrapping_sub(2);
            self.rocks[n].hit = true;
            self.life.crushing = true;
            self.ask(cue::CRUSH);
        }
        self.rocks[n].y = r.y.wrapping_add(8);
    }

    fn break_rock(&mut self, n: usize) {
        let crushed = self.life.crushed;
        let r = &mut self.rocks[n];
        (r.breaking, r.timer) = (true, LIES_BROKEN);
        if r.hit && !crushed {
            r.y = r.y.wrapping_sub(8);
        }
        self.ask(cue::SHATTER);
    }

    fn stay_broken(&mut self, n: usize) {
        let left = self.rocks[n].timer;
        if left == 0 {
            self.rocks[n] = Rock { x: 0, y: 0x90, loose: true, gone: true, ..Default::default() };
            who::CRUSH_WORTH.into_iter().for_each(|at| self.sprites[at].put(0, 0));
            self.life.rock_fell = true;
            self.life.rock_falling = false;
            return;
        }
        self.rocks[n].timer -= 1;
        if left == 4 {
            return self.count_crushed(n);
        }
        if self.life.crushing {
            return;
        }
        let code = match left {
            0x12 => 0x74,
            9 => 0x75,
            5 => BLANK,
            _ => return,
        };
        self.sprites[who::ROCKS + n].code = code;
    }

    fn count_crushed(&mut self, n: usize) {
        self.life.crushing = false;
        let mut count = 0;
        for m in self.monsters.iter_mut().filter(|m| m.crushed) {
            count += 1;
            (m.fygar, m.ghost, m.crushed, m.gone) = (false, false, false, true);
            (m.x, m.y) = (0, 0);
        }
        self.life.crushed_left = 0x3C;
        self.life.timer = 0xC8;
        self.life.crushed_flat |= self.life.crushed;
        if count == 0 {
            return;
        }
        let r = &mut self.rocks[n];
        let (x, y) = (r.x, r.y);
        (r.x, r.y) = (0, 0);
        for ((at, code), x) in who::CRUSH_WORTH.into_iter().zip([0x3E + count, 0x47]).zip([x.wrapping_sub(8), x.wrapping_add(8)]) {
            self.sprites[at] = Sprite { code, colour: 10, x, y, flip: 0 };
        }
        self.add_worth(usize::from(count) + 7);
    }
}
