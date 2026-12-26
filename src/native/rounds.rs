//! Laying out a round, and everything's place in it.
use super::*;

const LIES_OF_TUNNELS: usize = 0x3168;
const PLACES_OF_MONSTERS: usize = 0x3258;
const PLACES_OF_ROCKS: usize = 0x30F0;
/// Rounds with a layout of their own. The last four come around again.
const LAYOUTS: u8 = 16;
const SHAFT: [(usize, usize); 2] = [(0x202, 0x190A), (0x222, 0x1919)];

const HARDEST: u8 = 15;
/// How long until everything hurries.
const PATIENCE: u16 = 0x1068;

/// Untouched dirt with the sky over it. The tiles start in the second column.
fn untouched(ground: &mut [u8]) {
    for (at, t) in ground.iter_mut().enumerate() {
        *t = match at % 32 {
            1 => 0x8D,
            0 | 2 => tile::SKY,
            _ => tile::DIRT,
        };
    }
    ground[1] = 0x8F;
}

impl World {
    fn layout(&self) -> usize {
        let round = self.round();
        usize::from(if round >= LAYOUTS { (round & 3) + 12 } else { round }.wrapping_sub(1))
    }

    /// The ground of whoever waits, before anyone has dug.
    pub(super) fn untouched_waiting(&mut self) {
        untouched(&mut self.waiting.tiles);
        self.waiting.tiles[0x361] = 0x8E;
        self.waiting.rocks = [Rock { y: 0x90, ..Default::default() }; ROCKS];
        self.waiting.monsters = Default::default();
    }

    pub(super) fn untouched_ground(&mut self) {
        untouched(&mut self.tiles[GROUND]);
        self.tiles[0x3C0] = 0x8E;
        self.tiles[0x3A1] = 0x8F;
        self.tiles[..0x40].fill(tile::OPEN);
    }

    pub(super) fn swap_ground(&mut self) {
        self.tiles[GROUND].swap_with_slice(&mut self.waiting.tiles);
    }

    pub(super) fn change_turns(&mut self) {
        self.turn ^= 1;
        self.swap_ground();
        std::mem::swap(&mut self.rocks, &mut self.waiting.rocks);
        std::mem::swap(&mut self.monsters, &mut self.waiting.monsters);
    }

    pub(super) fn no_monsters(&mut self) {
        self.monsters = Default::default();
        self.rocks = [Rock { y: 0x90, ..Default::default() }; ROCKS];
    }

    pub(super) fn next_round(&mut self) {
        let p = self.player();
        p.round = p.round.checked_add(1).unwrap_or(156);
        self.show_round();
    }

    pub(super) fn show_round(&mut self) {
        self.draw_round(if self.demo { self.last_round } else { self.round() });
        self.set_level();
    }

    pub(super) fn set_level(&mut self) {
        self.level = self.round().min(HARDEST);
        self.pace = self.level;
    }

    /// The tunnels everyone starts in.
    pub(super) fn dig_tunnels(&mut self) {
        let layout = self.layout();
        let long = layout == 0;
        for n in 0..8 {
            let at = word(&self.tables.main, LIES_OF_TUNNELS + 16 * layout + 2 * n);
            if at >> 8 != 0 {
                self.dig_tunnel(at & 0x3FF, n < 4, long);
            }
        }
        self.dig_tunnel(0x1D0, false, false);
        if self.demo || self.players[self.turn].walked {
            for (at, from) in SHAFT {
                self.tiles[at..at + 15].copy_from_slice(&self.tables.main[from..from + 15]);
            }
        }
    }

    fn dig_tunnel(&mut self, at: usize, vertical: bool, long: bool) {
        // Both ends, and the two sides between them.
        let (start, side, end, along, across, between) = if vertical {
            ([0, 1], [2, 3], [4, 5], 1, 32, if long { 8 } else { 4 })
        } else {
            ([10, 11], [8, 9], [6, 7], 32, 1, if long { 6 } else { 4 })
        };
        for half in 0..2 {
            let at = at + half * across;
            self.tiles[at] = start[half];
            (1..=between).for_each(|n| self.tiles[at + n * along] = side[half]);
            self.tiles[at + (between + 1) * along] = end[half];
        }
    }

    /// Puts whoever is left where the round begins.
    pub(super) fn place_everyone(&mut self) {
        let layout = 8 * self.layout();
        for (i, m) in self.monsters.iter_mut().enumerate() {
            let place = self.tables.main[PLACES_OF_MONSTERS + layout + i];
            m.gone |= place == 0;
            (m.x, m.y) = if m.gone { (0, 0) } else { ((place << 4) + 1, place & 0xF0) };
            m.fygar = i >= 4;
            (m.ghost, m.air, m.crushed, m.short) = (false, 0, false, 0);
            m.on_foot();
        }
        for (n, r) in self.rocks.iter_mut().enumerate() {
            let place = self.tables.main[PLACES_OF_ROCKS + layout + n];
            *r = if r.loose || place == 0 {
                Rock { x: 0, y: 0x60, loose: true, gone: true, ..Default::default() }
            } else {
                Rock { x: (place << 4) + 1, y: place & 0xF0, ..*r }
            };
            let s = &mut self.sprites[who::ROCKS + n];
            s.show(0x1E, 4);
            s.flip = 0;
        }
        self.write_high_score();
    }

    fn place_digger(&mut self) {
        let start = self.demo || self.players[self.turn].walked;
        self.sprites[who::MARK] = Sprite { code: 0x38, colour: 6, x: 0, y: 0, ..self.sprites[who::MARK] };
        let me = &mut self.sprites[who::DIGGER];
        me.show(2, 0);
        if start {
            me.put(0x71, 0x80);
            self.digger.in_tunnel = true;
        } else {
            me.put(0xB1, SURFACE);
        }
    }

    /// Everyone is there, and nothing has happened yet.
    pub(super) fn begin_life(&mut self) {
        self.set_level();
        self.hide_fire();
        let impatient = match self.round() {
            _ if self.title_on => 0,
            0x20.. => 2,
            0x14.. => 1,
            _ => 0,
        };
        let step = 2 - impatient;
        self.life = Life {
            hurry: PATIENCE,
            turns: std::array::from_fn(|i| 2u8.wrapping_sub(step * i as u8)),
            ready_left: self.life.ready_left,
            dying: self.life.dying,
            shown: self.life.shown,
            crushed: self.life.crushed,
            crushed_flat: self.life.crushed_flat,
            crushed_left: self.life.crushed_left,
            skip: self.life.skip,
            quickest: self.life.quickest,
            timer: self.life.timer,
            exit_timer: self.life.exit_timer,
            rock_fell: self.life.rock_fell,
            crushing: self.life.crushing,
            ..Default::default()
        };
        self.still = false;
        self.show_round();
        self.sprites[who::FIRE].iter_mut().for_each(|s| s.code = BLANK);
        [0x3C1, 0x3C2, 0x3E1, 0x3E2].into_iter().for_each(|at| self.tiles[at] = tile::DIRT);
        self.hide_veggie();
        self.veggie = Veggie { worth: self.veggie.worth, worth_code: self.veggie.worth_code, ..Default::default() };
        self.sprites[who::DIGGER].flip = 0;
        if self.monsters.iter().all(|m| m.gone) {
            self.take_life();
            (self.life.running, self.life.ready_shown) = (true, true);
        } else {
            self.place_digger();
            self.take_life();
            self.draw_lives();
        }
        self.hush(cue::EAT);
        self.may_go_on = false;
        self.backdrop = Backdrop { colours: self.backdrop.colours, ..Default::default() };
        self.digger = Digger { way: RIGHT, was: RIGHT, idle: false, turned: false, beat: 0, ..self.digger };
        self.chance = 0;
        if self.demo {
            self.title.counter = title::PLAYS;
        }
    }

    fn take_life(&mut self) {
        let p = self.player();
        p.lives = p.lives.wrapping_sub(1);
    }

    pub(super) fn set_speeds(&mut self) {
        if self.pace == 0 {
            return;
        }
        let row = 16 * if self.demo { 2 } else { usize::from(self.rules.difficulty & 3) } + usize::from(self.pace) - 1;
        let sub = &self.tables.sub;
        let of = |n: usize| std::array::from_fn(|i| sub[0x1C3E + 0x40 * (n + i) + row]);
        self.speeds = Speeds {
            ghost: sub[0x1BFE + row].saturating_add(self.round().saturating_sub(30)),
            pooka: of(0),
            fygar: of(3),
        };
    }
}
