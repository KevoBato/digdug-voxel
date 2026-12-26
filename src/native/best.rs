//! The best scores, and putting a name to one.
use super::*;
use score::digits_of;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Entry {
    pub score: u32,
    /// Letters, as tiles.
    pub name: [u8; 3],
    pub round: u8,
}

/// What everyone begins with.
const FIRST: usize = 0x1EDE;

const NO_LETTER: u8 = 0x37;
const FIRST_LETTER: u8 = 0x1A;
/// Where the letters and the big number go.
const NAME: usize = 0x12F;
const BIG_SCORE: usize = 0x36D;
const LETTER_FOR: u8 = 0x28;
const NAME_FOR: u8 = 0xF0;

/// The best one comes first. The table has it last.
pub(super) fn first(tables: &Tables) -> [Entry; 5] {
    let t = &tables.sub[FIRST..];
    std::array::from_fn(|place| {
        let n = 4 - place;
        let mut score = [t[3 * n], t[3 * n + 1], t[3 * n + 2]];
        score.reverse();
        let name = [t[0x10 + 3 * n], t[0x11 + 3 * n], t[0x12 + 3 * n]];
        Entry { score: score::from_digits(&score), name, round: t[0x20 + n] }
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Part {
    #[default]
    Idle,
    /// The big number blinks while the tune for the best score plays.
    Cheer,
    CheerEnd(u8),
    Pause(Pause),
    Letters,
    Farewell(Pause),
    LastNotes,
}

/// Waits for full seconds or so.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pause {
    left: u8,
    due: bool,
}

impl Pause {
    fn over(&mut self, clock: u16) -> bool {
        let now = clock & 0x3F == 0;
        if self.due && !now {
            self.due = false;
            self.left -= 1;
        }
        self.due |= now && self.left > 0;
        self.left == 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Naming {
    part: Part,
    /// From 0. There are only five.
    place: usize,
    letter: usize,
    at: usize,
    score: u32,
    round: u8,
    credits: u8,
    letter_left: u8,
    name_left: u8,
    way: u8,
    /// They count up to nothing before the letter changes again.
    next: u8,
    back: u8,
}

/// A letter as the words in the ROM have it.
fn letter_tile(letter: u8) -> Option<u8> {
    Some(match letter {
        b'0'..=b'9' => letter - b'0',
        0x3A..=b'Y' => letter - 0x37,
        b' ' => 0x27,
        b'!' => 0x24,
        b'.' => 0x25,
        b'\'' => 0x26,
        _ => return None,
    })
}

impl World {
    pub(super) fn run_naming(&mut self) {
        if self.name_due && !self.name_held && self.naming.part == Part::Idle {
            self.hide_all_sprites();
            self.begin_naming();
        }
        // Once begun it goes on to its end.
        self.go_on_naming();
        if !self.name_due && std::mem::take(&mut self.draw_best) {
            self.draw_table(None);
        }
    }

    fn begin_naming(&mut self) {
        let Player { score, round, .. } = *self.player();
        let n = &mut self.naming;
        (n.score, n.round, n.credits) = (score, round, self.controls.credits);
        n.place = self.best.iter().filter(|e| e.score >= score).count();
        match n.place {
            0 => {
                self.clear_for_names();
                self.write_texts(0x3777, 4);
                self.ask(cue::BEST);
                self.naming.part = Part::Cheer;
            }
            1..=4 => self.ask_name(),
            _ => self.end_naming(),
        }
    }

    fn end_naming(&mut self) {
        self.naming.part = Part::Idle;
        self.backdrop.black = false;
        self.name_due = false;
    }

    fn go_on_naming(&mut self) {
        loop {
            let left = self.naming.credits != self.controls.credits;
            let before = self.naming.part;
            match before {
                Part::Idle => return,
                Part::Cheer => self.cheer(),
                Part::CheerEnd(at) if self.clock as u8 == at => self.ask_name(),
                Part::Pause(mut pause) => {
                    let over = pause.over(self.clock);
                    self.naming.part = if over { Part::Letters } else { Part::Pause(pause) };
                    if !over {
                        return;
                    }
                    if left {
                        self.lock_all();
                    } else {
                        return;
                    }
                }
                Part::Letters if left => self.lock_all(),
                Part::Letters => {
                    self.choose_letter();
                    if self.naming.part == Part::Letters {
                        return;
                    }
                }
                Part::Farewell(mut pause) => {
                    let over = pause.over(self.clock);
                    self.naming.part = if over { Part::LastNotes } else { Part::Farewell(pause) };
                }
                Part::LastNotes if !self.sounding(cue::NAMING) => self.end_naming(),
                _ => {}
            }
            if std::mem::discriminant(&self.naming.part) == std::mem::discriminant(&before) {
                return;
            }
        }
    }

    fn cheer(&mut self) {
        match self.clock & 31 {
            0 => self.draw_big_score(),
            16 => self.clear_big_score(),
            _ => {}
        }
        if !self.sounding(cue::BEST) {
            self.draw_big_score();
            self.naming.part = Part::CheerEnd((self.clock as u8).wrapping_add(60));
        }
    }

    fn ask_name(&mut self) {
        let Naming { place, score, round, .. } = self.naming;
        self.best[place..].rotate_right(1);
        self.best[place] = Entry { score, name: [NO_LETTER; 3], round };
        self.clear_for_names();
        self.write_texts(0x372D, 3);
        self.write_number(0x32F, score, 0);
        self.write_two_digits(0x32F - 11 * 32, round, 0);
        let n = &mut self.naming;
        (n.at, n.letter, n.letter_left, n.name_left) = (NAME, 0, LETTER_FOR, NAME_FOR);
        self.draw_table(Some(place));
        if self.naming.credits != self.controls.credits {
            return self.lock_all();
        }
        self.sounds.asked[cue::NAMING] = 0xFF;
        self.naming.part = Part::Pause(Pause { left: 2, due: false });
    }

    fn choose_letter(&mut self) {
        if self.clock & 15 == 0 {
            self.tiles[self.naming.at] ^= 0x80;
            if self.clock & 31 == 0 {
                let n = &mut self.naming;
                n.letter_left = n.letter_left.wrapping_sub(1);
                if n.letter_left != 0 {
                    n.name_left = n.name_left.wrapping_sub(1);
                }
                if n.letter_left == 0 || n.name_left == 0 {
                    return self.lock_all();
                }
            }
        }
        let stick = self.controls.stick;
        if stick.fire {
            return self.lock_letter();
        }
        let n = &mut self.naming;
        let (turned, right) = (stick.way != std::mem::replace(&mut n.way, stick.way), stick.way == RIGHT);
        if !right && stick.way != LEFT {
            return;
        }
        let count = if right { &mut n.next } else { &mut n.back };
        *count = if turned { 0xFE } else { count.wrapping_add(1) };
        if *count != 0 {
            return;
        }
        *count = 0xF0;
        n.letter_left = LETTER_FOR;
        let t = &mut self.tiles[n.at];
        // The signs between the letters are left out.
        *t = if right { t.wrapping_add(1) } else { t.wrapping_sub(1) };
        *t = match (*t & 0x3F, right) {
            (0x38.., true) => FIRST_LETTER,
            (0x34.., true) => t.wrapping_add(1),
            (0x19, false) => NO_LETTER,
            (0x34.., false) => t.wrapping_sub(1),
            _ => *t,
        };
        self.draw_table(Some(self.naming.place));
    }

    fn lock_letter(&mut self) {
        let Naming { at, letter, place, .. } = self.naming;
        self.tiles[at] &= 0x7F;
        self.best[place].name[letter] = self.tiles[at];
        let n = &mut self.naming;
        (n.at, n.letter, n.letter_left) = (at - 32, letter + 1, LETTER_FOR);
        self.draw_table(Some(place));
        if letter < 2 {
            return;
        }
        // Whoever puts in a credit does not have to wait.
        if self.naming.credits != self.controls.credits {
            if self.sounding(cue::NAMING) {
                self.ask(cue::NAMING);
            }
            return self.end_naming();
        }
        self.ask(cue::NAMING);
        self.naming.part = Part::Farewell(Pause { left: 4, due: false });
    }

    fn lock_all(&mut self) {
        while self.naming.letter < 3 {
            self.lock_letter();
        }
    }

    fn clear_for_names(&mut self) {
        self.tiles[0x40..].fill(NO_LETTER);
        self.backdrop.black = true;
        self.shown = Sprites::default_sprites();
    }

    fn write_texts(&mut self, mut from: usize, count: usize) {
        for _ in 0..count {
            let main = &self.tables.main;
            let (colour, long, mut at) = (main[from], usize::from(main[from + 1]), word(main, from + 2) & 0x3FF);
            for n in 0..long {
                if let Some(letter) = letter_tile(self.tables.main[from + 4 + n]) {
                    self.tiles[at] = letter.wrapping_add(colour);
                    at = at.wrapping_sub(32) & 0x3FF;
                }
            }
            from += 4 + long;
        }
    }

    fn write_number(&mut self, at: usize, number: u32, colour: u8) {
        let digits = digits_of(number);
        let long = digits.iter().rposition(|&d| d != 0).unwrap_or(0);
        for (n, digit) in digits.into_iter().enumerate() {
            self.tiles[at - 32 * (5 - n)] = colour | if n <= long { 0x10 + digit } else { NO_LETTER };
        }
    }

    fn write_two_digits(&mut self, at: usize, number: u8, colour: u8) {
        let tens = number / 10 & 15;
        self.tiles[at] = colour | if tens == 0 { NO_LETTER } else { 0x10 + tens };
        self.tiles[at - 32] = colour | 0x10 + number % 10;
    }

    /// One of the places may be marked.
    fn draw_table(&mut self, marked: Option<usize>) {
        self.write_texts(0x3763, 1);
        for place in 0..5 {
            let colour = if marked == Some(place) { 0x40 } else { 0 };
            let row = 0x35D - 2 * (4 - place);
            let label = word(&self.tables.main, 0x368D + 2 * (place + 1));
            for n in 0..3 {
                self.tiles[row - 32 * n] = self.tables.main[label + n] | colour;
            }
            let Entry { score, name, round } = self.best[place];
            self.write_number(row - 32 * 5, score, colour);
            self.write_two_digits(row - 32 * 15, round, colour);
            for (n, letter) in name.into_iter().enumerate() {
                self.tiles[row - 32 * (19 + n)] = letter | colour;
            }
        }
    }

    fn draw_big_score(&mut self) {
        let mut at = BIG_SCORE;
        let mut any = false;
        for digit in digits_of(self.naming.score).into_iter().rev() {
            any |= digit != 0;
            if !any {
                at -= 2 * 32;
                continue;
            }
            let shape = word(&self.tables.main, 0x37CA + 2 * usize::from(digit));
            for column in 0..4 {
                self.tiles[at..at + 4].copy_from_slice(&self.tables.main[shape + 4 * column..][..4]);
                at -= 32;
            }
        }
    }

    fn clear_big_score(&mut self) {
        for column in 0..24 {
            let at = BIG_SCORE - 32 * column;
            self.tiles[at..at + 4].fill(0x40);
        }
    }
}
