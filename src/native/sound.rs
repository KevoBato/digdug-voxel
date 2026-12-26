//! Tunes and noises: what is asked for, and the notes of what is playing.
use std::ops::Range;

/// Sounds, by the places the notes have them in.
pub mod cue {
    pub const COIN: usize = 0x00;
    pub const START: usize = 0x01;
    pub const BEST: usize = 0x02;
    pub const GAME_OVER: usize = 0x03;
    pub const CAUGHT: usize = 0x04;
    pub const DYING: usize = 0x05;
    pub const LAST_ONE: usize = 0x06;
    pub const SPARE_LIFE: usize = 0x07;
    pub const ROUND_WON: usize = 0x08;
    pub const HURRY: usize = 0x09;
    pub const CRUSH: usize = 0x0A;
    pub const POP: usize = 0x0B;
    pub const SHATTER: usize = 0x0C;
    pub const ROCK_FALLS: usize = 0x0D;
    pub const FIRE: usize = 0x0E;
    pub const SHOOT: usize = 0x0F;
    pub const PUMP: usize = 0x10;
    pub const WALK: usize = 0x11;
    pub const MONSTERS: usize = 0x12;
    pub const EAT: usize = 0x13;
    pub const NAMING: usize = 0x14;
    pub const COUNT: usize = 0x16;
}

/// Where the tables are among the notes.
const STARTS: usize = 0x0700;
const PARTS: usize = 0x0754;
const WAVES: usize = 0x0793;
const PITCHES: usize = 0x07BD;
const TEMPOS: usize = 0x07E7;
const FADES: usize = 0x0826;
/// The twelve notes of the highest octave, in three tunings.
const TUNINGS: [usize; 3] = [0x0631, 0x064B, 0x0665];

/// How many melodies there are in all the sounds together.
const LINES: usize = 47;
const END: u8 = 0xFF;
const REST: u8 = 0xC0;
/// The walking tune, whose tempo other sounds change.
const WALK: usize = 0x11;

/// These silence everything else. The first that is asked for is played.
const LOUDEST: [usize; 8] = [0x01, 0x08, 0x02, 0x03, 0x14, 0x07, 0x04, 0x05];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voice {
    pub pitch: u16,
    pub volume: u8,
    pub wave: u8,
}

/// What the game is doing, as far as it changes what is heard.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mood {
    pub demo: bool,
    pub silent_demo: bool,
    pub hit: bool,
    pub dying: bool,
    pub hurry: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sounds {
    /// What is asked for. Coins count up here, everything else is a flag.
    pub asked: [u8; cue::COUNT],
    pub playing: [bool; cue::COUNT],
    /// Coins that came in since the last time.
    pub coins: u8,
    pub voices: [Voice; 3],
    pub(crate) lines: [Line; LINES],
    pub(crate) tempos: [u8; 21],
    /// Goes down once the walking has stopped, before the slower tune.
    pub(crate) pause: u8,
}

/// A melody: how long its note has sounded, and where in the notes it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Line {
    pub ticks: u8,
    pub at: u8,
}

impl Sounds {
    pub fn new(notes: &[u8]) -> Self {
        let mut tempos = [0; 21];
        tempos.copy_from_slice(&notes[TEMPOS..TEMPOS + 21]);
        Self {
            asked: [0; cue::COUNT],
            playing: [false; cue::COUNT],
            coins: 0,
            voices: Default::default(),
            lines: [Line::default(); LINES],
            tempos,
            pause: 0,
        }
    }

    /// Plays on for a 120th of a second.
    pub fn play(&mut self, notes: &[u8], mood: Mood) {
        for voice in &mut self.voices {
            (voice.pitch, voice.volume) = (0, 0);
        }
        if mood.demo && mood.silent_demo {
            self.asked = [0; cue::COUNT];
            self.playing[..0x12].fill(false);
            return;
        }
        if mood.demo {
            for of in [0..0x0A, 0x0E..0x0F, 0x10..0x13, 0x14..0x15] {
                self.forget(of);
            }
            self.background(notes, mood);
        } else {
            self.asked[cue::COIN] = self.asked[cue::COIN].wrapping_add(std::mem::take(&mut self.coins));
            if !self.loudest(notes) {
                self.background(notes, mood);
            }
        }
        if self.asked[cue::COIN] != 0 {
            self.effect(notes, cue::COIN);
        }
    }

    /// Plays a sound that leaves no room for the background, if there is one.
    fn loudest(&mut self, notes: &[u8]) -> bool {
        if let Some(&sound) = LOUDEST.iter().find(|s| self.asked[**s] != 0) {
            self.effect(notes, sound);
            return true;
        }
        if self.asked[WALK] != 0 {
            self.effect(notes, WALK);
            self.pause = 80;
            return false;
        }
        self.pause = self.pause.wrapping_sub(1);
        if self.pause == 0 {
            self.pause = 1;
            if self.asked[0x12] != 0 {
                self.effect(notes, 0x12);
            }
        }
        false
    }

    fn background(&mut self, notes: &[u8], mood: Mood) {
        let _ = self.tune(notes, 0x0F) || self.tune(notes, 0x10);
        if !self.tune(notes, 0x0A) {
            if let Some(sound) = (0x0B..=0x0D).find(|s| self.asked[*s] != 0) {
                self.effect(notes, sound);
            }
        }
        self.tune(notes, 0x0E);

        let mut roared = false;
        if self.asked[0x09] != 0 {
            if mood.hit {
                self.forget(0x09..0x0A);
            } else {
                self.effect(notes, 0x09);
                roared = true;
            }
        }
        if !roared && self.asked[0x06] != 0 {
            if mood.hit || mood.dying {
                self.forget(0x06..0x07);
            } else {
                self.effect(notes, 0x06);
            }
        }
        if self.asked[0x13] != 0 {
            if mood.demo || mood.hurry {
                self.effect(notes, 0x13);
            } else {
                self.forget(0x13..0x14);
            }
        }
    }

    fn forget(&mut self, sounds: Range<usize>) {
        self.asked[sounds.clone()].fill(0);
        self.playing[sounds].fill(false);
    }

    /// A tune begins again each time it is asked for, and then goes on by
    /// itself. Says whether it is playing.
    fn tune(&mut self, notes: &[u8], sound: usize) -> bool {
        let begins = std::mem::take(&mut self.asked[sound]) != 0;
        if begins {
            self.playing[sound] = true;
            self.rewind(notes, sound);
        } else if !self.playing[sound] {
            return false;
        }
        if self.advance(notes, sound) {
            self.playing[sound] = false;
            self.after(sound);
        }
        true
    }

    /// An effect plays for as long as it is asked for, or once.
    fn effect(&mut self, notes: &[u8], sound: usize) {
        if !self.playing[sound] {
            self.playing[sound] = true;
            self.rewind(notes, sound);
        }
        if self.advance(notes, sound) {
            self.playing[sound] = false;
            if matches!(sound, cue::COIN | 0x14) {
                self.asked[sound] = self.asked[sound].wrapping_sub(1);
            } else {
                self.asked[sound] = 0;
                self.after(sound);
            }
        }
    }

    /// Its first melody, how many it has, and the voice for the first.
    fn parts(notes: &[u8], sound: usize) -> [usize; 3] {
        [0, 1, 2].map(|i| usize::from(notes[PARTS + sound * 3 + i]))
    }

    fn rewind(&mut self, notes: &[u8], sound: usize) {
        let [first, count, _] = Self::parts(notes, sound);
        self.lines[first..first + count].fill(Line::default());
    }

    /// Says whether any of its melodies came to an end.
    fn advance(&mut self, notes: &[u8], sound: usize) -> bool {
        let [first, count, voice] = Self::parts(notes, sound);
        (0..count).fold(false, |ended, i| self.sing(notes, sound, first + i, voice + i) || ended)
    }

    fn sing(&mut self, notes: &[u8], sound: usize, line: usize, voice: usize) -> bool {
        let now = &mut self.lines[line];
        now.ticks = now.ticks.wrapping_add(1);
        let ticks = now.ticks;
        let start = usize::from(notes[STARTS + line * 2]) | usize::from(notes[STARTS + line * 2 + 1]) << 8;
        let at = start + usize::from(now.at);
        let (note, length) = (notes[at & 0xFFF], notes[(at + 1) & 0xFFF]);
        let voice = &mut self.voices[voice.min(2)];
        if note == END {
            voice.volume = 0;
            return true;
        }
        let tuning = TUNINGS[usize::from(notes[PITCHES + line]).min(2)] + usize::from(note >> 4) * 2;
        voice.pitch = u16::from_le_bytes([notes[tuning], notes[tuning + 1]]) >> (note & 15);
        voice.volume = if note == REST { 0 } else { loudness(line, ticks, notes[FADES + line]) };
        voice.wave = notes[WAVES + line] & 15;
        if ticks == self.tempos[sound].wrapping_mul(length) {
            *now = Line { ticks: 0, at: now.at.wrapping_add(2) };
        }
        false
    }

    /// What the end of a sound does to the others.
    fn after(&mut self, sound: usize) {
        match sound {
            0x01 => self.forget(0x14..0x15),
            0x0C => self.forget(0x0D..0x0E),
            0x0E => self.forget(0x0A..0x0E),
            0x13 => self.forget(0x0A..0x11),
            0x04..=0x09 => {
                if matches!(sound, 4 | 5 | 8) {
                    self.forget(0x06..0x07);
                    self.forget(0x09..0x0A);
                }
                if matches!(sound, 4 | 5 | 7 | 8) {
                    self.forget(0x13..0x14);
                }
                match sound {
                    0x05 | 0x08 => self.tempos[WALK] = 16,
                    0x06 => self.tempos[WALK] = 10,
                    0x09 => self.tempos[WALK] = 12,
                    _ => {}
                }
                self.forget(0x0A..0x13);
            }
            _ => {}
        }
    }
}

/// How loud a note is after `ticks`: most swell or strike, hold, and fade.
fn loudness(line: usize, ticks: u8, fade: u8) -> u8 {
    match line {
        4 => {}
        5 if ticks < 6 => return ticks * 2,
        _ if line != 5 && ticks < 6 => return 15 - ticks,
        _ => {}
    }
    if fade == 0 || ticks < fade {
        return 10;
    }
    10u8.saturating_sub(ticks - fade)
}
