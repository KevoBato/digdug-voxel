//! Points, spare lives, and the numbers at the top and the bottom.
use super::*;

const WORTHS: usize = 0x302B;
const LIFE_LIMIT: u32 = 900_000;

/// Two digits in each byte, the last ones first.
pub(super) fn from_digits(bytes: &[u8]) -> u32 {
    bytes.iter().rev().fold(0, |n, b| n * 100 + u32::from(b >> 4) * 10 + u32::from(b & 15))
}

/// The digits of a number, the last one first.
pub(super) fn digits_of(mut n: u32) -> [u8; 6] {
    std::array::from_fn(|_| {
        let digit = (n % 10) as u8;
        n /= 10;
        digit
    })
}

impl World {
    pub(super) fn add_worth(&mut self, which: usize) {
        let at = WORTHS + 3 * which;
        self.add_points(from_digits(&self.tables.main[at..at + 3]));
    }

    pub(super) fn add_points(&mut self, points: u32) {
        if self.demo || self.sounding(cue::START) {
            return;
        }
        let p = self.player();
        p.score = (p.score + points) % 1_000_000;
        self.best_score = self.best_score.max(self.player().score);
    }

    pub(super) fn give_spare_lives(&mut self) {
        let Rules { first_bonus, next_bonus, bonuses, .. } = self.rules;
        if self.player().score >= LIFE_LIMIT || self.title_on || bonuses == Bonuses::Never {
            return;
        }
        let p = self.player();
        if !p.had_bonus {
            if p.score < first_bonus {
                return;
            }
            p.had_bonus = true;
        } else {
            if p.had_both || bonuses == Bonuses::First || p.score < p.next_bonus {
                return;
            }
            p.next_bonus = (p.next_bonus + next_bonus) % 1_000_000;
            p.had_both |= bonuses == Bonuses::Two;
        }
        p.lives = p.lives.wrapping_add(1);
        self.ask(cue::SPARE_LIFE);
        self.draw_lives();
    }

    /// At the bottom, up to nine of them.
    pub(super) fn draw_lives(&mut self) {
        self.tiles[0x0C..0x20].fill(tile::OPEN);
        self.tiles[0x2C..0x40].fill(tile::OPEN);
        for n in 0..usize::from(self.player().lives.min(9)) {
            let at = 0x1D - 2 * n;
            [at, at - 1, at + 0x1F, at + 0x20].into_iter().for_each(|at| self.tiles[at] = tile::DIRT);
        }
    }

    pub(super) fn draw_round(&mut self, round: u8) {
        let round = digits(round);
        self.tiles[0x23] = 0x10 + (round & 15);
        self.tiles[0x24] = if round >> 4 == 0 { tile::DIRT } else { 0x10 + (round >> 4) };
        self.write_bar(0x08, 0x3068, 7);
    }

    pub(super) fn draw_scores(&mut self) {
        self.write_high_score();
        self.write_players();
        self.draw_best_score();
        if self.two_players {
            self.draw_score(0x3E9, self.players[1].score);
        }
        self.draw_score(0x3FC, self.players[0].score);
    }

    pub(super) fn write_high_score(&mut self) {
        self.write_bar(0x3D4, 0x1445, 10);
    }

    pub(super) fn write_one_up(&mut self) {
        self.write_bar(0x3DA, 0x1465, 3);
    }

    pub(super) fn write_two_up(&mut self) {
        self.write_bar(0x3C7, 0x1468, 3);
    }

    /// The bar is black while the best scores are up.
    fn nothing(&self) -> u8 {
        if self.name_due && !self.name_held { tile::OPEN } else { tile::SURFACE_OPEN }
    }

    /// Whoever plays blinks.
    fn write_players(&mut self) {
        let nothing = self.nothing();
        let on = self.clock & 0x20 != 0;
        let (one, two) = (on || self.two_players && self.turn == 1, self.two_players && (on || self.turn == 0));
        self.tiles[0x3D8..=0x3DA].fill(nothing);
        self.tiles[0x3C5..=0x3C7].fill(nothing);
        if one {
            self.write_one_up();
        }
        if two {
            self.write_two_up();
        }
    }

    pub(super) fn draw_best_score(&mut self) {
        self.draw_score(0x3F2, self.best_score);
    }

    fn draw_score(&mut self, at: usize, score: u32) {
        let nothing = self.nothing();
        let digits = digits_of(score);
        let long = digits.iter().rposition(|&d| d != 0).map_or(0, |n| n + 1).max(2);
        for (n, digit) in digits.into_iter().enumerate() {
            self.tiles[at - 5 + n] = if n < long { digit + 0x10 } else { nothing };
        }
    }
}
