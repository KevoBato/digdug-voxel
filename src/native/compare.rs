//! The state as the arcade machine keeps it in memory, to check this game
//! against the original with. Only for tests.
use super::*;
use score::digits_of;

fn bits(all: &[(u8, bool)]) -> u8 {
    all.iter().map(|&(bit, on)| u8::from(on) << bit).sum()
}

/// Two digits to a byte, the last ones first.
fn score_bytes(score: u32) -> [u8; 3] {
    let d = digits_of(score);
    [d[0] | d[1] << 4, d[2] | d[3] << 4, d[4] | d[5] << 4]
}

/// Something changed by hand, to see what is hard to get to.
#[derive(Clone, Copy, Debug)]
pub enum Nudge {
    Round(u8),
    Score(u32),
    Lives(u8),
    /// Until everything hurries.
    Hurry(u16),
}

impl World {
    /// Changes it for whoever plays. Gives where the original keeps it.
    pub fn nudge(&mut self, n: Nudge) -> Vec<(u16, u8)> {
        let turn = self.turn as u16;
        match n {
            Nudge::Round(round) => {
                self.player().round = round;
                vec![(0x840D + turn, round)]
            }
            Nudge::Score(score) => {
                self.player().score = score;
                (0..3).map(|i| (0x8414 + 3 * turn + i, score_bytes(score)[usize::from(i)])).collect()
            }
            Nudge::Lives(lives) => {
                self.player().lives = lives;
                vec![(0x840A + turn, lives)]
            }
            Nudge::Hurry(left) => {
                self.life.hurry = left;
                let [low, high] = left.to_le_bytes();
                vec![(0x8625, low), (0x8626, high)]
            }
        }
    }

    /// Where the original keeps the rules.
    pub fn rules_memory(&self) -> Vec<(u16, u8)> {
        let r = &self.rules;
        let digits = |points: u32| [(points / 1000 % 10) as u8, (points / 10_000 % 10) as u8];
        let ([a, b], [c, d]) = (digits(r.first_bonus), digits(r.next_bonus));
        let switches = 0x24 | r.difficulty >> 1 | (r.difficulty & 1) << 1 | u8::from(!r.go_on) << 3 | u8::from(r.silent_demo) << 4;
        vec![(0x8409, r.lives), (0x85AA, a), (0x85AB, b), (0x85AC, c), (0x85AD, d), (0x87C0, r.bonuses as u8), (0x87CF, switches), (0x898D, r.difficulty)]
    }

    /// Addresses, which bits count, what the original has there and its name.
    pub fn as_memory(&self) -> Vec<(u16, u8, u8, String)> {
        let mut out = Vec::new();
        let mut put = |at: u16, mask: u8, byte: u8, name: String| out.push((at, mask, byte & mask, name));
        for (i, t) in self.tiles.iter().enumerate().take(0x3FF) {
            put(0x8000 + i as u16, 0xFF, *t, format!("tile {i:03X}"));
        }
        for (i, s) in self.sprites.iter().enumerate() {
            let at = 2 * i as u16;
            put(0x9800 + at, 0xFF, s.code, format!("sprite {i:02X} code"));
            put(0x9801 + at, 0xFF, s.colour, format!("sprite {i:02X} colour"));
            put(0x9880 + at, 0xFF, s.x, format!("sprite {i:02X} x"));
            put(0x9881 + at, 0xFF, s.y, format!("sprite {i:02X} y"));
            put(0x9900 + at, 0xFF, s.flip, format!("sprite {i:02X} flip"));
        }
        for (i, on) in self.sounds.asked.iter().enumerate() {
            put(0x9A80 + i as u16, 0xFF, *on, format!("sound {i:02X}"));
        }
        let s = &self.stages;
        put(0x8400, 0xFB, bits(&[(0, self.two_players), (1, self.turn == 1), (3, s.game), (4, s.things), (5, s.here), (6, self.playing), (7, s.ground)]), "stages".into());
        put(0x8423, 0xFF, self.clock as u8, "clock".into());
        put(0x85F4, 0xFF, self.chance as u8, "chance".into());
        put(0x85F5, 0xFF, (self.chance >> 8) as u8, "chance high".into());
        for (i, p) in self.players.iter().enumerate() {
            let i = i as u16;
            put(0x840A + i, 0xFF, p.lives, format!("lives {i}"));
            put(0x840D + i, 0xFF, p.round, format!("round {i}"));
            for (n, b) in score_bytes(p.score).into_iter().enumerate() {
                put(0x8414 + 3 * i + n as u16, 0xFF, b, format!("score {i}.{n}"));
            }
        }
        for (i, e) in self.best.iter().rev().enumerate() {
            let at = 0x89A0 + 3 * i as u16;
            for (n, b) in score_bytes(e.score).into_iter().rev().enumerate() {
                put(at + n as u16, 0xFF, b, format!("best {i} score"));
                put(at + 16 + n as u16, 0xFF, e.name[n], format!("best {i} name"));
            }
            put(0x89C0 + i as u16, 0xFF, e.round, format!("best {i} round"));
        }
        put(0x840F, 0xFF, self.level, "level".into());
        put(0x8410, 0xFF, self.pace, "pace".into());
        put(0x8657, 0x43, bits(&[(0, self.title_on), (1, self.demo), (6, self.title_begun)]), "title".into());
        put(0x8646, 0x8B, bits(&[(0, self.life.crushed), (1, self.life.crushed_flat), (3, self.life.quickest), (7, self.life.skip)]), "crushed".into());
        put(0x8401, 0xBE, bits(&[(1, self.start_shown), (2, self.digger.rock_ahead), (3, self.hose.out), (4, self.digger.in_tunnel), (5, self.life.ready_shown), (7, self.life.dying)]), "8401".into());
        put(0x8403, 0x0C, bits(&[(2, self.hose.hooked), (3, self.hose.pumping)]), "hose".into());
        put(0x87F0, 0x6B, bits(&[(0, self.life.escaping), (1, self.life.rock_falling), (3, self.still), (5, self.veggie.out), (6, self.veggie.eaten)]), "87F0".into());
        put(0x896C, 0x0B, bits(&[(0, self.life.exit_due), (1, self.life.exit_open), (3, self.life.running)]), "exit".into());
        put(0x87CC, 0x07, bits(&[(0, self.draw_best), (1, self.name_due), (2, self.name_held)]), "names".into());
        put(0x85AE, 0x0F, self.digger.way, "way".into());
        if self.stages.here || self.demo {
            for (i, turns) in self.life.turns.iter().enumerate() {
                put(0x864B + i as u16, 0xFF, *turns, format!("turns {i}"));
            }
        }
        for (i, m) in self.monsters.iter().enumerate() {
            let at = 0x8525 + 16 * i as u16;
            put(at + 3, 0x80, u8::from(m.gone) << 7, format!("monster {i} gone"));
            if m.gone {
                continue;
            }
            let air = if m.air == 0 { 0 } else { 2u8 << m.air };
            put(at, 0xBF, bits(&[(0, m.fygar), (1, m.ghost), (7, m.crushed)]) | air, format!("monster {i} state"));
            put(at + 1, 0x43, bits(&[(0, m.settling), (1, m.went_up_or_down), (6, m.breathing)]), format!("monster {i} +1"));
            put(at + 3, 0x40, u8::from(m.locked) << 6, format!("monster {i} locked"));
            let all = [(4, m.x, "x"), (5, m.y, "y"), (6, m.code, "code"), (7, m.colour, "colour"), (8, m.short, "short"), (9, m.timer, "timer"),
                (10, m.beat, "beat"), (11, m.step, "step"), (12, m.air_timer, "air timer"), (13, m.flip, "flip"), (14, m.way, "way"), (15, m.wanted, "wanted")];
            for (n, byte, name) in all {
                put(at + n, 0xFF, byte, format!("monster {i} {name}"));
            }
        }
        for (i, r) in self.rocks.iter().enumerate() {
            let at = 0x8465 + 8 * i as u16;
            put(at, 0xFF, r.x, format!("rock {i} x"));
            put(at + 1, 0xFF, r.y, format!("rock {i} y"));
            put(at + 2, 0x11, bits(&[(0, r.loose), (4, r.gone)]), format!("rock {i} gone"));
            if !r.gone {
                put(at + 2, 0x0E, bits(&[(1, r.free), (2, r.wobbling), (3, r.breaking)]), format!("rock {i} state"));
                put(at + 4, 0xFF, r.timer, format!("rock {i} timer"));
            }
        }
        out
    }

    /// The backdrop as the machine's latch has it.
    pub fn latch(&self) -> u8 {
        self.backdrop.map & 3 | u8::from(self.backdrop.black) << 3 | self.backdrop.colours << 4
    }
}
