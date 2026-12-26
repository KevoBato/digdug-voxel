//! Pookas and fygars.
use std::ops::Range;

use super::*;

/// How long a monster stays a ghost at least.
const SETTLE: u8 = 0x28;
/// Each fygar's fire, three sprites long.
const FIRES: [usize; 4] = [9, 0, 6, 3];

impl Monster {
    /// Whole and moving, or a ghost.
    pub fn up(&self) -> bool {
        self.air == 0 && !self.crushed
    }

    /// Big ones are drawn from another corner.
    pub(super) fn big(&self) -> bool {
        self.code >= 0x40
    }

    fn walks(&mut self, way: u8) {
        match way {
            UP => self.y = self.y.wrapping_sub(2),
            RIGHT => self.x = self.x.wrapping_add(2),
            DOWN => self.y = self.y.wrapping_add(2),
            _ => self.x = self.x.wrapping_sub(2),
        }
    }

    pub(super) fn flatten(&mut self) {
        (self.code, self.colour) = if self.fygar { (0x26, 2) } else { (0x22, 1) };
    }

    pub(super) fn on_foot(&mut self) {
        (self.code, self.colour) = if self.fygar { (0x24, 2) } else { (0x20, 1) };
    }

    fn aligned(&self) -> (bool, bool) {
        (in_column(self.x), in_row(self.y))
    }
}

/// Goes down by its speed. When it runs out, it is time to move.
fn due(timer: &mut u8, speed: u8) -> bool {
    let (left, due) = timer.overflowing_sub(speed);
    *timer = left;
    due
}

fn fits_vertical(t: u8) -> bool {
    matches!(t, 2 | 3 | 0x7E | 0x8E | 0x8F) || t & 0x7F == tile::OPEN
}

fn fits_sideways(t: u8) -> bool {
    matches!(t, 8 | 9 | 0x7E | 0x8D) || t & 0x7F == tile::OPEN
}

fn plain(way: u8) -> u8 {
    way & 7
}

impl World {
    pub(super) fn move_monster(&mut self, i: usize) {
        self.draw_monster(i);
        if self.life.dying {
            return;
        }
        let m = self.monsters[i];
        if !m.up() {
            self.deflate(i);
        } else if m.ghost {
            self.haunt(i);
        } else {
            self.roam(i);
        }
    }

    fn draw_monster(&mut self, i: usize) {
        let hooked = self.hose.who == Some(i);
        if self.monsters[i].crushed {
            self.monsters[i].flatten();
            if hooked {
                self.lose_hose();
                self.hose.left = 0;
            }
            return;
        }
        if self.monsters[i].air > 0 {
            return self.draw_pumped(i);
        }
        let m = &mut self.monsters[i];
        if m.ghost {
            m.beat = m.beat.wrapping_add(1);
            m.code = 0x28 + 2 * u8::from(m.fygar) + u8::from(m.beat & 15 < 8);
            m.colour = 3;
            return;
        }
        if self.life.dying {
            return;
        }
        match plain(m.way) {
            RIGHT => m.flip = 0,
            LEFT => m.flip = 2,
            _ => {}
        }
        if m.breathing && m.fygar {
            return;
        }
        m.beat = m.beat.wrapping_add(1);
        m.on_foot();
        m.code += u8::from(m.beat & if m.fygar { 7 } else { 15 } >= 4);
    }

    fn draw_pumped(&mut self, i: usize) {
        let m = &mut self.monsters[i];
        if m.popped {
            return;
        }
        m.colour = if m.fygar { 2 } else { 1 };
        let big = if m.fygar { 0x83 } else { 0x80 };
        match m.air {
            1 => {
                m.code = if m.fygar { 0x27 } else { 0x23 };
                if std::mem::take(&mut m.shrank) {
                    (m.x, m.y) = (m.x.wrapping_add(8), m.y.wrapping_add(4));
                }
            }
            2 => {
                m.code = big;
                if std::mem::take(&mut m.shrank) {
                    m.y = m.y.wrapping_add(4);
                } else if std::mem::take(&mut m.grew) {
                    (m.x, m.y) = (m.x.wrapping_sub(8), m.y.wrapping_sub(4));
                }
            }
            3 => {
                m.code = big + 1;
                if std::mem::take(&mut m.grew) {
                    m.y = m.y.wrapping_sub(4);
                }
            }
            _ => {
                m.code = big + 2;
                self.hide_hose();
            }
        }
    }

    /// The air goes out, or what popped goes away.
    fn deflate(&mut self, i: usize) {
        if self.monsters[i].grew {
            return;
        }
        if self.monsters[i].fygar {
            self.put_out(i);
        }
        let lasts = self.air_lasts();
        let m = &mut self.monsters[i];
        if m.air == 0 {
            return;
        }
        m.air_timer = m.air_timer.wrapping_sub(1);
        if m.air_timer == 0x0D && m.air == 4 {
            let Monster { x, y, .. } = *m;
            self.show_worth(x, x.wrapping_add(16), y.wrapping_add(7));
            let m = &mut self.monsters[i];
            (m.popped, m.gone) = (true, true);
            (m.x, m.y, m.code) = (0xF1, 0, BLANK);
            self.sprites[who::PUMP].put(0, 0);
            self.hose.hooked = false;
        }
        let m = &mut self.monsters[i];
        if m.air_timer > 0 {
            return;
        }
        m.air_timer = lasts;
        match m.air {
            1 => {
                m.air = 0;
                if self.hose.who == Some(i) {
                    self.lose_hose();
                }
            }
            4 => {
                m.air = 0;
                self.hose.popping = false;
                self.show_worth(0, 0, 0);
            }
            _ => {
                m.air -= 1;
                m.shrank = true;
            }
        }
    }

    pub(super) fn show_worth(&mut self, left: u8, right: u8, y: u8) {
        self.sprites[who::WORTH[0]].put(left, y);
        self.sprites[who::WORTH[1]].put(right, y);
    }

    pub(super) fn air_lasts(&self) -> u8 {
        self.tables.main[0x32DF + usize::from(self.pace) - 1]
    }

    /// Through the dirt, straight at the digger.
    fn haunt(&mut self, i: usize) {
        let (ghost_speed, escaping) = (self.speeds.ghost, self.life.escaping);
        let him = self.sprites[who::DIGGER];
        let m = &mut self.monsters[i];
        if m.step > 0 {
            m.step -= 1;
            m.settling &= m.step > 0;
        }
        if m.gone || !due(&mut m.timer, ghost_speed) {
            return;
        }
        if m.x == 1 {
            m.gone = true;
            return;
        }
        let up_or_down = self.chance() & 2 != 0;
        let m = &mut self.monsters[i];
        m.went_up_or_down = false;
        if !m.locked && !escaping && him.x.abs_diff(m.x) < 0x20 && him.y.abs_diff(m.y) < 0x20 {
            (m.way, m.wanted, m.locked) = (him.x, him.y, true);
        }
        let (x, y) = if escaping {
            (0x21, SURFACE)
        } else if m.locked {
            (m.way, m.wanted)
        } else {
            (him.x, him.y)
        };
        if up_or_down {
            if y != m.y {
                m.went_up_or_down = true;
                m.walks(if y > m.y { DOWN } else { UP });
            }
        } else if x != m.x {
            m.walks(if x > m.x { RIGHT } else { LEFT });
        }
        self.come_out(i);
    }

    /// Where there is a tunnel, a ghost turns solid.
    fn come_out(&mut self, i: usize) {
        for last in [false, true] {
            let m = self.monsters[i];
            let lines_up = if m.went_up_or_down { in_row(m.y) } else { in_column(m.x) };
            let dug = |&at: &i32| matches!(self.tile(at) & 0x7F, 0..=0x0F | tile::SKY);
            let clear = lines_up && !m.settling && four_tiles(m.x, m.y).iter().all(dug);
            let m = &mut self.monsters[i];
            if clear {
                m.ghost = false;
                if !m.went_up_or_down {
                    m.y = match m.y {
                        0..=0x15 => SURFACE,
                        0x16..=0x1F => 0x20,
                        y => y.wrapping_add(8) & 0xF0,
                    };
                    return;
                }
                let before = m.x & 15 < 8;
                m.x = (m.x.wrapping_add(8) & 0xF0) + 1;
                if !before {
                    return;
                }
            }
            // It tries once more, as if it had come the other way.
            if !last {
                m.went_up_or_down ^= true;
            }
        }
    }

    fn become_ghost(&mut self, i: usize) {
        let m = &mut self.monsters[i];
        (m.ghost, m.settling, m.step) = (true, true, SETTLE);
        m.way = m.way.wrapping_add(2);
        self.life.turns[i] = 3;
    }

    /// Along the tunnels.
    fn roam(&mut self, i: usize) {
        let m = &mut self.monsters[i];
        if m.x == 1 {
            m.gone = true;
            return;
        }
        (m.grew, m.shrank, m.locked) = (false, false, false);
        if m.gone {
            return;
        }
        let m = *m;
        let speed = self.roaming_speed(&m);
        if !due(&mut self.monsters[i].timer, speed) {
            return;
        }
        match m.aligned() {
            (false, false) => self.become_ghost(i),
            (true, true) => {
                if !(m.fygar && self.may_breathe(i)) {
                    self.choose_way(i);
                }
            }
            _ => self.step_monster(i),
        }
    }

    fn roaming_speed(&self, m: &Monster) -> u8 {
        let speed = if m.y == SURFACE {
            self.speeds.ghost.saturating_add(if m.fygar { 10 } else { 0 })
        } else {
            let kind = if m.fygar { self.speeds.fygar } else { self.speeds.pooka };
            kind[if self.life.quickest { 2 } else { usize::from(self.life.quick) }]
        };
        if plain(m.way) != DOWN || !(self.demo || self.level >= 4) {
            return speed;
        }
        match speed.wrapping_add(self.tables.main[0x32EE]) {
            0..=0x27 => 0xFF,
            faster => faster,
        }
    }

    fn step_monster(&mut self, i: usize) {
        let escaping = self.life.escaping;
        let m = &mut self.monsters[i];
        if m.y == SURFACE && escaping {
            m.way = LEFT;
        }
        match plain(m.way) {
            DOWN if escaping => self.become_ghost(i),
            way => m.walks(way),
        }
    }

    fn choose_way(&mut self, i: usize) {
        let sideways_first = self.chance() & 1 == 0;
        let m = self.monsters[i];
        let chosen = self.go_for_him(i, sideways_first)
            || self.go_for_him(i, !sideways_first)
            || self.want(i, m.way)
            || self.wander(i, m.way);
        if !chosen || (6..0xC0).contains(&self.life.turns[i]) {
            return self.become_ghost(i);
        }
        let m = &mut self.monsters[i];
        m.way = plain(m.wanted);
        self.step_monster(i);
    }

    /// Closer to the digger, or to the way out.
    fn go_for_him(&mut self, i: usize, sideways: bool) -> bool {
        let him = self.sprites[who::DIGGER];
        let m = self.monsters[i];
        let (mut goal, exit, me) = if sideways { (him.x, 0, m.x) } else { (him.y, SURFACE, m.y) };
        if !m.fygar {
            if self.life.escaping {
                goal = exit;
            }
            if goal == me {
                return false;
            }
        }
        let way = match (sideways, goal >= me) {
            (true, true) => RIGHT,
            (true, false) => LEFT,
            (false, true) => DOWN,
            (false, false) => UP,
        };
        self.monsters[i].wanted = way;
        plain(m.way.wrapping_add(4)) != way && self.is_open(&m, way)
    }

    fn want(&mut self, i: usize, way: u8) -> bool {
        self.monsters[i].wanted = way;
        let m = self.monsters[i];
        self.is_open(&m, way)
    }

    /// To a side, or back.
    fn wander(&mut self, i: usize, way: u8) -> bool {
        if self.chance() & 15 < 10 {
            if self.want(i, way.wrapping_sub(2)) {
                self.life.turns[i] = 3;
                return true;
            }
            if self.want(i, way.wrapping_add(2)) {
                self.life.turns[i] = self.life.turns[i].wrapping_add(1);
                return true;
            }
        }
        let back = self.want(i, way.wrapping_add(4));
        if back {
            self.life.turns[i] = self.life.turns[i].wrapping_add(1);
        }
        back
    }

    /// Whether a tunnel goes on that way.
    fn is_open(&self, m: &Monster, way: u8) -> bool {
        let on = four_tiles(m.x, m.y);
        let (edge, beyond, fits): (_, _, fn(u8) -> bool) = match plain(way) {
            UP => ([on[0], on[1]], -1, fits_vertical),
            RIGHT => ([on[1], on[3]], -32, fits_sideways),
            DOWN if self.life.escaping => return false,
            DOWN => ([on[2], on[3]], 1, fits_vertical),
            _ => ([on[0], on[2]], 32, fits_sideways),
        };
        edge.iter().all(|&at| fits(self.tile(at)) && fits(self.tile(at + beyond)))
    }

    fn fire_of(i: usize) -> Range<usize> {
        let first = who::FIRE.start + FIRES[i & 3];
        first..first + 3
    }

    fn put_out(&mut self, i: usize) {
        self.sprites[Self::fire_of(i)].iter_mut().for_each(|s| s.put(0, 0x50));
    }

    /// Whether the fygar stays where it is, to breathe fire.
    fn may_breathe(&mut self, i: usize) -> bool {
        let m = &mut self.monsters[i];
        if matches!(m.code, 0x2A | 0x2B) {
            return false;
        }
        if m.code == 0x27 {
            m.code = 0x24;
        }
        if m.way & 2 == 0 || !(0x22..0xD1).contains(&m.x) {
            return false;
        }
        let m = *m;
        let Some(short) = self.fire_falls_short(&m) else { return false };
        self.monsters[i].short = short;
        if short == 3 {
            return false;
        }
        if m.breathing {
            self.breathe(i);
            return true;
        }
        let him = self.sprites[who::DIGGER];
        let mut often = self.tables.main[0x32D0 + usize::from(self.level.wrapping_sub(1) & 15)];
        if him.x.abs_diff(m.x) < 0x3C && him.y.abs_diff(m.y) < 0x3C {
            often <<= 2;
        }
        if self.chance() >= often {
            return false;
        }
        let m = &mut self.monsters[i];
        (m.breathing, m.step) = (true, 0x0E);
        true
    }

    /// How much of its fire there is no room for.
    fn fire_falls_short(&self, m: &Monster) -> Option<u8> {
        let on = four_tiles(m.x, m.y);
        let (mut a, mut b, step) = match plain(m.way) {
            RIGHT => (on[0], on[2], -64),
            LEFT => (on[1], on[3], 64),
            _ => return None,
        };
        let open = |at| matches!(self.tile(at), 2 | 3 | 8 | 9 | 0x0C | 0x7E | 0x8C | 0x8D);
        let mut short = 3;
        while short > 0 {
            (a, b) = (a + step, b + step);
            if !open(a) || !open(b) {
                break;
            }
            short -= 1;
        }
        Some(short)
    }

    fn breathe(&mut self, i: usize) {
        let m = &mut self.monsters[i];
        m.step = m.step.wrapping_sub(1);
        let (right, fire) = (plain(m.way) == RIGHT, Self::fire_of(i));
        for (n, s) in self.sprites[fire.clone()].iter_mut().enumerate() {
            let far = 16 * (n as u8 + 1);
            s.put(if right { m.x.wrapping_add(far) } else { m.x.wrapping_sub(far) }, m.y);
            s.flip = if right { 0 } else { 2 };
        }
        let long: &[u8] = match (m.short, m.step) {
            (_, 5 | 9 | 13) => {
                m.colour = 12;
                return self.put_out(i);
            }
            (_, 7 | 11) => {
                m.colour = 2;
                return self.put_out(i);
            }
            (0, 1 | 2) => &[0x2F, 0x30, 0x31],
            (0, 3) | (1, 2 | 3) => &[0x2D, 0x2E],
            (0 | 1, 4) | (2.., 3 | 4) => &[0x2C],
            (0, 0) | (1, 1) | (2.., 2) => {
                m.breathing = false;
                self.put_out(i);
                &[]
            }
            _ => return,
        };
        for (n, s) in self.sprites[fire.clone()].iter_mut().enumerate() {
            match long.get(n) {
                Some(&code) => s.show(code, 5),
                None => s.code = BLANK,
            }
        }
        let tip = self.sprites[fire.start + if long.is_empty() { 2 } else { long.len() - 1 }];
        let him = self.sprites[who::DIGGER];
        if him.x.abs_diff(tip.x) < 11 && him.y.abs_diff(tip.y) < 11 {
            self.life.burnt = true;
            self.die(None);
        }
        if long.len() == 1 {
            self.ask(cue::FIRE);
        }
    }
}
