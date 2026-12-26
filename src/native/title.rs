//! What is on while nobody plays: the title, how to pump, a demo and the best
//! scores.
use super::*;

/// The scenes, by number. After the last it starts over.
const WALKING: u8 = 0;
const LOGO_DROPS: u8 = 1;
const CREDITS: u8 = 2;
const PUMPING: u8 = 3;
const NOTHING: u8 = 6;
pub(super) const DEMO: u8 = 7;
const BEST: u8 = 8;
const CLEARING: u8 = 9;

/// What `counter` says during the demo.
pub(super) const WAITS: u8 = 0x10;
pub(super) const PLAYS: u8 = 0x80;
pub(super) const OVER: u8 = 0x90;

const DEMOS: [usize; 2] = [0x15E3, 0x166D];
const DEMO_LINES: u8 = 0x7E;
/// The digger, the pooka, the fygar and four flowers.
const WALKS: [usize; 7] = [0x0BF6, 0x0C48, 0x0C2C, 0x0C04, 0x0C0E, 0x0C18, 0x0C22];
const LOGO_PLACES: usize = 0x05A2;

const POOKA: usize = who::MONSTERS;
const FYGAR: usize = who::MONSTERS + 4;
const FIRE: usize = who::FIRE.start;
/// Words in five sprites: how much it was worth.
const WORDS: usize = 0x3A;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Walk {
    at: usize,
    left: u8,
    doing: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Title {
    pub step: u8,
    pub set_up: bool,
    pub counter: u8,
    clock: u16,
    timer: u8,
    walks: [Walk; 7],
    pooka_beat: u8,
    fygar_beat: u8,
    /// The next column the curtain falls in.
    curtain: usize,
    demos: u8,
    /// The round the game ended in, which the demo does not keep.
    pub round: u8,
    other_round: u8,
    left: u8,
}

impl Sprite {
    fn left(&mut self) {
        self.x = self.x.wrapping_sub(2);
    }

    fn down(&mut self, by: u8) {
        self.y = self.y.wrapping_add(by);
    }
}

impl World {
    fn scene(&mut self, step: u8) {
        self.title.step = step;
        self.title.set_up = false;
    }

    pub(super) fn run_title(&mut self) {
        self.may_go_on = false;
        if !self.title_on {
            (self.demo, self.title_begun) = (false, false);
            return;
        }
        self.demo = true;
        if !std::mem::replace(&mut self.title_begun, true) {
            return self.scene(WALKING);
        }
        let begins = !std::mem::replace(&mut self.title.set_up, true);
        match (self.title.step, begins) {
            (WALKING, true) => self.begin_walking(),
            (WALKING, false) => self.walk_on(),
            (LOGO_DROPS, true) => self.show_logo_on_black(),
            (LOGO_DROPS, false) => self.drop_logo(),
            (CREDITS, true) => self.hide_walkers(),
            (CREDITS, false) => self.write_title_credits(),
            (PUMPING, true) => {
                self.sprites.iter_mut().for_each(|s| s.flip = 0);
                self.title.clock = 0;
            }
            (PUMPING, false) => self.show_pumping(),
            (NOTHING, true) => self.show_nothing(),
            (NOTHING, false) => self.scene(DEMO),
            (DEMO, true) => self.prepare_demo(),
            (DEMO, false) => match self.title.counter {
                PLAYS => self.play_digger(),
                OVER => {
                    self.scene(BEST);
                    self.show_nothing();
                }
                _ => {}
            },
            (BEST, true) => self.show_best(),
            (BEST, false) => {
                self.title.left = self.title.left.wrapping_sub(1);
                if self.title.left == 0 {
                    self.scene(CLEARING);
                }
            }
            (_, true) => self.tiles[GROUND].fill(tile::DIRT),
            (_, false) => self.scene(WALKING),
        }
    }

    fn put_logo(&mut self) {
        for (n, s) in self.sprites[who::LOGO].iter_mut().enumerate() {
            let at = LOGO_PLACES + 2 * n;
            *s = Sprite { code: 0x86 + n as u8, colour: 11, x: self.tables.sub[at], y: self.tables.sub[at + 1], flip: 0 };
        }
    }

    fn begin_walking(&mut self) {
        self.sprites.iter_mut().for_each(|s| s.put(0, 0));
        self.backdrop.map = 3;
        self.backdrop.black = false;
        self.backdrop.colours = 0;
        self.tiles[0x10..0x20].fill(tile::DIRT);
        self.tiles[0x30..0x40].fill(tile::DIRT);
        for n in 0..6 {
            self.tiles[0x1B - n] = self.tables.sub[0x059C + n];
        }
        self.tiles[0x13] = 0x10;
        self.tiles[GROUND].fill(tile::DIRT);
        self.title.walks = WALKS.map(|at| Walk { at, ..Default::default() });
        // The pooka's steps start from the last button of the demo.
        (self.title.timer, self.title.pooka_beat) = (1, self.script.byte);
        self.put_logo();

        // Everyone waits at the edge.
        let me = &mut self.sprites;
        me[who::MARK].put(0xF1, 0x10);
        me[who::DIGGER] = Sprite { code: 2, colour: 0, x: 0xF1, y: 0x10, flip: 2 };
        me[POOKA] = Sprite { code: 0x20, colour: 1, x: 0xF1, y: 0x10, flip: 2 };
        me[FYGAR] = Sprite { code: 0x24, colour: 2, x: 0xF1, y: 0x10, flip: 2 };
        for s in &mut me[FIRE..FIRE + 3] {
            (s.colour, s.flip) = (5, 2);
        }
        for n in 0..4 {
            me[who::FLOWERS + n] = Sprite { code: 0x48 + n as u8, colour: 9, x: 0xF1, y: 0x10, flip: 0 };
        }
        for n in 0..12 {
            let (sub, at, look) = (&self.tables.sub, 0x06DD + 2 * n, 0x06F5 + 2 * n);
            me[who::FLOWER_BED + n] = Sprite { code: sub[look], colour: sub[look + 1], x: sub[at], y: sub[at + 1], flip: 0 };
        }
        self.darken_bar();
    }

    /// What this one does next, and for how long.
    fn follow(&mut self, which: usize) -> u8 {
        let walk = &mut self.title.walks[which];
        if walk.left == 0 {
            (walk.doing, walk.left) = (self.tables.sub[walk.at], self.tables.sub[walk.at + 1]);
            walk.at += 2;
            if which == 0 && walk.left == 9 {
                [0x82, 0x83, 0xA2, 0xA3].into_iter().for_each(|at| self.tiles[at] = tile::SURFACE_OPEN);
            }
        }
        walk.left = walk.left.wrapping_sub(1);
        walk.doing
    }

    fn walk_on(&mut self) {
        let (timer, due) = self.title.timer.overflowing_sub(self.tables.sub[0x0C4E]);
        self.title.timer = timer;
        if !due {
            return;
        }
        let doing = self.follow(0);
        self.walk_digger(doing);
        let Sprite { x, y, .. } = self.sprites[who::DIGGER];
        let on_top = y == 0x10;
        let mark = &mut self.sprites[who::MARK];
        mark.show(0x38, 6);
        if on_top {
            mark.put(0, 0);
        } else {
            mark.put(x, y);
            self.dig();
        }

        let doing = self.follow(1);
        self.title.pooka_beat = self.title.pooka_beat.wrapping_add(1);
        let pooka = &mut self.sprites[POOKA];
        pooka.code = if self.title.pooka_beat & 7 < 2 { 0x20 } else { 0x21 };
        if doing & 0xF0 != 0 {
            pooka.left();
        }
        let doing = self.follow(2);
        self.walk_fygar(doing);
        for n in 0..4 {
            if self.follow(3 + n) & 0xF0 != 0 {
                self.sprites[who::FLOWERS + n].left();
            }
        }
    }

    fn walk_digger(&mut self, doing: u8) {
        match doing & 0xF0 {
            0x20 => return self.scene(LOGO_DROPS),
            0x10 => {}
            _ => return,
        }
        self.digger.was = self.digger.way;
        let me = &mut self.sprites[who::DIGGER];
        let way = match doing & 3 {
            0 => {
                me.y = me.y.wrapping_sub(2);
                (me.code, me.flip) = (0, 0);
                self.tiles[0x08B] = 4;
                UP
            }
            1 => {
                me.x = me.x.wrapping_add(2);
                (me.code, me.flip) = (2, 0);
                self.tiles[0x36B] = 5;
                RIGHT
            }
            2 => {
                me.y = me.y.wrapping_add(2);
                (me.code, me.flip) = (0, 1);
                [0x342, 0x343, 0x362, 0x363].into_iter().for_each(|at| self.tiles[at] = tile::SURFACE_OPEN);
                DOWN
            }
            _ => {
                me.left();
                (me.code, me.flip) = (2, 2);
                LEFT
            }
        };
        (self.digger.way, self.digger.idle, self.digger.turned) = (way, false, false);
        self.title.counter = self.title.counter.wrapping_add(1);
        me.code += if me.y == 0x10 { 4 } else { 0 } + u8::from(self.title.counter & 1 == 0);
    }

    fn walk_fygar(&mut self, doing: u8) {
        self.title.fygar_beat = self.title.fygar_beat.wrapping_add(1);
        let s = &mut self.sprites[FYGAR];
        s.code = 0x24 + u8::from(self.title.fygar_beat & 4 == 0);
        match doing & 0xF0 {
            0 => {}
            0x10 => s.left(),
            0x30 => s.colour = if doing & 1 == 0 { 2 } else { 12 },
            _ => {
                self.aim_fire();
                match doing & 15 {
                    0 => {
                        self.show_fire([BLANK; 3]);
                        self.put_out_fire();
                    }
                    1 => self.show_fire([0x2C, BLANK, BLANK]),
                    2 => self.show_fire([0x2D, 0x2E, BLANK]),
                    _ => self.show_fire([0x2F, 0x30, 0x31]),
                }
            }
        }
    }

    fn aim_fire(&mut self) {
        let Sprite { x, y, .. } = self.sprites[FYGAR];
        for n in 0..3 {
            self.sprites[FIRE + n].put(x.wrapping_sub(16 * (n as u8 + 1)), y);
        }
    }

    fn show_fire(&mut self, codes: [u8; 3]) {
        self.sprites[FIRE..].iter_mut().zip(codes).for_each(|(s, code)| s.code = code);
    }

    fn put_out_fire(&mut self) {
        self.sprites[FIRE..FIRE + 3].iter_mut().for_each(|s| s.put(0, 0));
    }

    fn show_logo_on_black(&mut self) {
        self.backdrop.black = true;
        for at in GROUND {
            let (row, column) = (at % 32, at / 32);
            self.tiles[at] = match row {
                0..=3 => tile::SURFACE_OPEN,
                4..=11 if (4..28).contains(&column) => tile::DIRT,
                _ => 0x7D,
            };
        }
        self.title.counter = 0;
    }

    fn drop_logo(&mut self) {
        self.title.counter = self.title.counter.wrapping_add(1);
        let t = self.title.counter;
        let me = &mut self.sprites;
        match t {
            0..=4 => me[who::LOGO].iter_mut().for_each(|s| s.down(4)),
            5..=8 => [POOKA, FYGAR].into_iter().for_each(|at| me[at].down(4)),
            9 => (me[POOKA].code, me[FYGAR].code) = (0x23, 0x27),
            _ => {}
        }
        if (5..0x37).contains(&t) {
            me[who::FLOWERS..who::FLOWERS + 4].iter_mut().for_each(|s| s.down(4));
        }
        // The logo bounces once.
        if t & 1 != 0 {
            match t {
                6..=0x16 => me[who::LOGO].iter_mut().for_each(|s| s.down(0xFF)),
                0x1A..=0x28 => me[who::LOGO].iter_mut().for_each(|s| s.down(1)),
                _ => {}
            }
        }
        if t == 0x72 {
            self.scene(CREDITS);
        }
    }

    fn hide_walkers(&mut self) {
        self.title.counter = 0;
        for at in [POOKA, FYGAR, who::DIGGER, who::MARK] {
            self.sprites[at].put(0, 0);
        }
        for s in &mut self.sprites[who::FLOWER_BED..who::FLOWER_BED + 12] {
            *s = Sprite { code: BLANK, colour: BLANK, x: 0, y: 0, flip: s.flip };
        }
        self.title.curtain = 0x5F;
    }

    fn write_title_line(&mut self, at: usize, words: usize, long: usize) {
        for n in 0..long {
            self.tiles[at + 32 * n] = self.tables.sub[words + n];
        }
    }

    fn write_title_credits(&mut self) {
        self.title.counter = self.title.counter.wrapping_add(1);
        if self.title.counter & 1 == 0 {
            return;
        }
        if self.title.curtain != 0x3F {
            self.still = true;
            (0..28).for_each(|n| self.tiles[self.title.curtain + 32 * n] = tile::DIRT);
            self.title.curtain -= 1;
        }
        match self.title.counter {
            0x07 => {
                for at in who::FLOWERS..who::FLOWERS + 4 {
                    self.sprites[at].put(0, 0);
                    self.shown[at].put(0, 0);
                }
                self.write_title_line(0x19C, 0x0A72, 7);
            }
            0x0B => self.write_title_line(0x0FA, 0x0A8B, 17),
            0x15 => self.write_title_line(0x0D5, 0x0AAE, 18),
            0x23 => self.write_title_line(0x16E, 0x0AD2, 9),
            0x61 => {
                self.still = false;
                self.sprites[POOKA] = Sprite { code: 0x20, colour: 1, x: 0x52, y: 0x90, flip: 0 };
                self.sprites[FYGAR] = Sprite { code: 0x24, colour: 2, x: 0xB2, y: 0x90, flip: 2 };
            }
            0x77 | 0x87 => self.sprites[FYGAR].colour = 12,
            0x7F | 0x8F => self.sprites[FYGAR].colour = 2,
            0x97 => {
                self.sprites[FYGAR].colour = 12;
                self.aim_fire();
                self.show_fire([0x2C, BLANK, BLANK]);
            }
            0x9D => self.show_fire([0x2D, 0x2E, BLANK]),
            0xA3 => self.show_fire([0x2F, 0x30, 0x31]),
            0xB3 => {
                self.sprites[FYGAR].colour = 2;
                self.put_out_fire();
            }
            0xFF => self.scene(PUMPING),
            _ => {}
        }
    }

    /// First the pooka on the left, then the fygar on the right.
    fn show_pumping(&mut self) {
        self.title.clock += 1;
        let t = self.title.clock;
        let hose = who::HOSE.start;
        match t {
            0x002 => {
                self.sprites[who::DIGGER] = Sprite { code: 6, colour: 0, x: 0x82, y: 0x90, flip: 2 };
                let end = &mut self.sprites[hose + 3];
                end.show(0x13, 6);
                end.put(0x82, 0x90);
            }
            0x03E => self.ready_hose(2),
            0x03F..=0x051 | 0x1AA..=0x1BD => {
                let (from, left) = match t {
                    0x03F..=0x046 => (2, true),
                    0x047..=0x04E => (1, true),
                    0x04F..=0x051 => (0, true),
                    0x1AA..=0x1B1 => (2, false),
                    0x1B2..=0x1B9 => (1, false),
                    _ => (0, false),
                };
                for s in &mut self.sprites[hose + from..hose + 3] {
                    s.x = if left { s.x.wrapping_sub(2) } else { s.x.wrapping_add(2) };
                }
            }
            0x052 => self.pump_step(false, POOKA, Some(0x23), 0, 0),
            0x072 => self.pump_step(true, POOKA, Some(0x80), 8, 4),
            0x082 | 0x0A2 | 0x1F2 | 0x212 => self.sprites[who::DIGGER].code = 0x0C,
            0x092 => self.pump_step(true, POOKA, Some(0x81), 0, 3),
            0x0B2 => self.pop_title(POOKA),
            0x0C2 => self.show_words(POOKA, 0x37, 0x51, 0x1877),
            0x16D | 0x2DE => self.sprites[WORDS..WORDS + 5].iter_mut().for_each(|s| s.put(0, 0)),
            0x1A9 => self.ready_hose(0),
            0x1BE => self.pump_step(false, FYGAR, Some(0x27), 0, 0),
            0x1E2 => self.pump_step(true, FYGAR, Some(0x83), 8, 4),
            0x202 => self.pump_step(true, FYGAR, Some(0x84), 0, 3),
            0x222 => self.pop_title(FYGAR),
            0x232 => self.show_words(FYGAR, 0x97, 0xB1, 0x1951),
            0x31A => self.scene(NOTHING),
            _ => {}
        }
    }

    fn ready_hose(&mut self, flip: u8) {
        self.sprites[who::DIGGER].code = 0x11;
        for (s, code) in self.sprites[who::HOSE].iter_mut().zip([0x37, 0x37, 0x36]) {
            *s = Sprite { code, colour: 8, x: 0x82, y: 0x90, flip };
        }
    }

    fn pump_step(&mut self, pushes: bool, whom: usize, code: Option<u8>, left: u8, up: u8) {
        self.sprites[who::DIGGER].code = 0x0C + u8::from(pushes);
        let s = &mut self.sprites[whom];
        s.code = code.unwrap_or(s.code);
        s.put(s.x.wrapping_sub(left), s.y.wrapping_sub(up));
    }

    fn pop_title(&mut self, whom: usize) {
        self.sprites[who::DIGGER].code = 0x0D;
        self.sprites[whom].code += 1;
        self.sprites[who::HOSE].iter_mut().take(3).for_each(|s| s.put(0, 0));
    }

    fn show_words(&mut self, instead_of: usize, x: u8, last: u8, looks: usize) {
        self.sprites[instead_of].code = BLANK;
        self.sprites[instead_of].put(0, 0);
        for n in 0..5 {
            let s = &mut self.sprites[WORDS + n];
            s.put(if n == 4 { last } else { x + 16 * n as u8 }, 0x90);
            s.show(self.tables.sub[looks + 2 * n], self.tables.sub[looks + 2 * n + 1]);
        }
        self.sprites[who::DIGGER].code = 6;
        self.sprites[who::DIGGER].flip = 0;
        self.sprites[who::PUMP].flip = 0;
    }

    fn show_nothing(&mut self) {
        self.sprites = Sprites::default_sprites();
        self.plain_backdrop();
    }

    fn prepare_demo(&mut self) {
        let t = &mut self.title;
        (t.round, t.other_round) = (self.players[0].round, self.players[1].round);
        t.counter = WAITS;
        t.demos = t.demos.wrapping_add(1);
        let demo = DEMOS[usize::from(t.demos & 1)];
        self.script.start(demo, DEMO_LINES);
    }

    fn show_best(&mut self) {
        (self.players[0].round, self.players[1].round) = (self.title.round, self.title.other_round);
        self.tiles[GROUND].fill(tile::OPEN);
        self.sprites.iter_mut().for_each(|s| *s = Sprite { code: BLANK, flip: s.flip, ..Default::default() });
        self.darken_bar();
        self.put_logo();
        self.write_title_line(0x12B, 0x0850, 14);
        self.backdrop.black = true;
        self.title.left = 0xFF;
        self.draw_best = true;
    }
}
