//! The game itself. Nothing here imitates the arcade board: the ROM set is
//! read only for its pictures, tables, words and notes.
mod best;
#[cfg(feature = "check")]
pub mod compare;
mod demo;
mod digger;
mod flow;
mod hits;
mod hose;
mod monsters;
mod rocks;
mod rounds;
mod score;
pub mod sound;
mod title;
mod veggie;
pub mod watch;

use std::sync::Arc;

use crate::rom::DigDugRoms;
pub use best::Entry;
use best::Naming;
use sound::{cue, Mood, Sounds};

/// Ways to go. Monsters may hold others, which count as `LEFT`.
pub const UP: u8 = 0;
pub const RIGHT: u8 = 2;
pub const DOWN: u8 = 4;
pub const LEFT: u8 = 6;
pub const NOWHERE: u8 = 8;

/// The row the surface is on.
pub const SURFACE: u8 = 8;

/// Places in `World::sprites`.
pub mod who {
    use std::ops::Range;
    /// Shows where it digs.
    pub const MARK: usize = 0x00;
    pub const HOSE: Range<usize> = 0x01..0x05;
    pub const FLOWER_BED: usize = 0x05;
    pub const VEGGIE: usize = 0x0F;
    pub const PUMP: usize = 0x10;
    pub const DIGGER: usize = 0x11;
    pub const FIRE: Range<usize> = 0x12..0x1E;
    pub const ROCKS: usize = 0x1E;
    pub const LOGO: Range<usize> = 0x20..0x2A;
    pub const FLOWERS: usize = 0x2A;
    /// "READY!"
    pub const READY: usize = 0x2F;
    pub const MONSTERS: usize = 0x32;
    pub const GAME_OVER: usize = 0x38;
    /// What crushing was worth, in two halves.
    pub const CRUSH_WORTH: [usize; 2] = [0x3A, 0x3C];
    /// What popping or a veggie was worth.
    pub const WORTH: [usize; 2] = [0x3B, 0x3F];
    pub const PLAYER_WORD: usize = 0x3D;
    pub const PLAYER_NUMBER: usize = 0x3C;
}

/// A sprite code with nothing in it.
pub const BLANK: u8 = 0x32;

/// Letters and dirt share the tiles. Tiles with 128 added are another colour.
pub mod tile {
    pub const DIRT: u8 = 0x7F;
    pub const SKY: u8 = 0x7E;
    /// Dug both ways.
    pub const OPEN: u8 = 0x0C;
    /// The same, up at the surface.
    pub const SURFACE_OPEN: u8 = 0x8C;
}

/// The parts of the ROM set the game reads.
pub struct Tables {
    /// Words, rounds and what things are worth.
    pub main: Vec<u8>,
    /// Difficulty, veggies, the title and the demo.
    pub sub: Vec<u8>,
    pub notes: Vec<u8>,
}

impl Tables {
    pub fn new(roms: &DigDugRoms) -> Self {
        Self { main: roms.cpu0.clone(), sub: roms.cpu1.clone(), notes: roms.cpu2.clone() }
    }
}

fn word(table: &[u8], at: usize) -> usize {
    usize::from(table[at]) | usize::from(table[at + 1]) << 8
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sprite {
    pub code: u8,
    pub colour: u8,
    pub x: u8,
    pub y: u8,
    /// 1 upside down, 2 left to right.
    pub flip: u8,
}

impl Sprite {
    fn put(&mut self, x: u8, y: u8) {
        (self.x, self.y) = (x, y);
    }

    /// Where its top left corner is on the screen. What goes out at the top
    /// comes back at the bottom.
    pub fn place(&self) -> (i32, i32) {
        let y = i32::from(self.y.wrapping_add(0x37)) - 39;
        (i32::from(self.x) - 16, if y < 16 { y + 256 } else { y })
    }

    fn show(&mut self, code: u8, colour: u8) {
        (self.code, self.colour) = (code, colour);
    }
}

/// What a stick and its button do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stick {
    pub way: u8,
    /// Just pressed.
    pub fire: bool,
    pub held: bool,
}

impl Default for Stick {
    fn default() -> Self {
        Self { way: NOWHERE, fire: false, held: false }
    }
}

impl Stick {
    /// As the demo has them written down.
    fn from_script(byte: u8) -> Self {
        Self { way: byte & 15, fire: byte & 16 == 0, held: byte & 32 == 0 }
    }
}

/// What comes in from outside.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    pub credits: u8,
    pub stick: Stick,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub lives: u8,
    /// 0 to 3.
    pub difficulty: u8,
    /// Points for the first spare life, and between the ones after it.
    pub first_bonus: u32,
    pub next_bonus: u32,
    pub bonuses: Bonuses,
    /// A new game may start at the round the last one ended at.
    pub go_on: bool,
    pub silent_demo: bool,
    /// Ticks before a game begins.
    pub pause: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Bonuses {
    Never = 0,
    First = 1,
    Two = 2,
    Always = 3,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            lives: 3,
            difficulty: 0,
            first_bonus: 20_000,
            next_bonus: 60_000,
            bonuses: Bonuses::Two,
            go_on: true,
            silent_demo: false,
            pause: 18,
        }
    }
}

/// What each player keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Player {
    pub score: u32,
    pub lives: u8,
    pub round: u8,
    pub out: bool,
    had_bonus: bool,
    had_both: bool,
    next_bonus: u32,
    /// The walk down to the start has begun, and is over.
    walk_begun: bool,
    walked: bool,
    /// Rocks that fell this round, and how long the veggie has been out.
    fallen: u8,
    ripe: u16,
}

pub const MONSTERS: usize = 8;
pub const ROCKS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Monster {
    pub fygar: bool,
    /// Going through the dirt.
    pub ghost: bool,
    /// How much it is pumped up. At 4 it pops.
    pub air: u8,
    pub crushed: bool,
    pub gone: bool,
    popped: bool,
    pub breathing: bool,
    /// Too early to turn solid.
    settling: bool,
    went_up_or_down: bool,
    /// Its middle has to be moved for its new size.
    grew: bool,
    shrank: bool,
    /// Goes for where the digger was, not for where it is.
    locked: bool,
    pub x: u8,
    pub y: u8,
    pub code: u8,
    pub colour: u8,
    pub flip: u8,
    /// How far fire falls short of its full length.
    short: u8,
    beat: u8,
    step: u8,
    timer: u8,
    air_timer: u8,
    pub way: u8,
    wanted: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rock {
    pub x: u8,
    pub y: u8,
    /// It has moved, so it will not be there after this life.
    loose: bool,
    /// Nothing holds it.
    pub free: bool,
    wobbling: bool,
    breaking: bool,
    pub gone: bool,
    /// Something is under it.
    hit: bool,
    timer: u8,
}

/// The ground of the player who is not playing.
#[derive(Clone, Debug, PartialEq)]
struct Ground {
    tiles: Vec<u8>,
    rocks: [Rock; ROCKS],
    monsters: [Monster; MONSTERS],
}

/// Where the ground is in `World::tiles`.
const GROUND: std::ops::Range<usize> = 0x040..0x3C0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Digger {
    pub way: u8,
    /// The stick is let go.
    pub idle: bool,
    turned: bool,
    was: u8,
    speed: u8,
    beat: u8,
    step: u8,
    rock_ahead: bool,
    /// It has not just dug.
    in_tunnel: bool,
    /// The four tiles it is on.
    on: [i32; 4],
    dug: bool,
    digs: u8,
    mend_corners: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hose {
    pub out: bool,
    pub hooked: bool,
    pumping: bool,
    /// The button counts for pumping.
    armed: bool,
    popping: bool,
    way: u8,
    left: u8,
    cycle: u8,
    let_go: u8,
    /// Who it hit last.
    who: Option<usize>,
}

/// How this life is going.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Life {
    ready_shown: bool,
    ready_left: u8,
    running: bool,
    begun: bool,
    dying: bool,
    burnt: bool,
    /// Its end was shown.
    shown: bool,
    crushed: bool,
    crushed_flat: bool,
    crushed_left: u8,
    /// A crushed one skips part of its end.
    skip: bool,
    timer: u8,
    /// Until everything hurries.
    hurry: u16,
    quick: bool,
    quickest: bool,
    warned: bool,
    few_left: bool,
    /// The last monster runs away.
    escaping: bool,
    exit_timer: u8,
    exit_due: bool,
    exit_open: bool,
    rock_falling: bool,
    rock_fell: bool,
    crushing: bool,
    turns: [u8; MONSTERS],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Veggie {
    out: bool,
    eaten: bool,
    timer: u8,
    worth: u8,
    worth_code: u8,
    points_due: bool,
}

/// How far a new game or round has come.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Stages {
    game: bool,
    ground: bool,
    things: bool,
    here: bool,
}

/// How fast they are, by `Life::quick` and `quickest`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Speeds {
    ghost: u8,
    pooka: [u8; 3],
    fygar: [u8; 3],
}

/// Buttons written down: (what, how long).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Script {
    at: usize,
    lines: u8,
    ticks: u16,
    byte: u8,
    stick: Stick,
}

/// The dirt behind everything.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Backdrop {
    pub map: u8,
    pub colours: u8,
    pub black: bool,
}

/// What there is to see.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub tiles: [u8; 0x400],
    pub sprites: [Sprite; 64],
    pub backdrop: Backdrop,
}

impl Default for Picture {
    fn default() -> Self {
        Self { tiles: [0; 0x400], sprites: [Sprite::default(); 64], backdrop: Backdrop::default() }
    }
}

#[derive(Clone)]
pub struct World {
    tables: Arc<Tables>,
    pub rules: Rules,
    pub sounds: Sounds,
    pub tiles: [u8; 0x400],
    pub sprites: [Sprite; 64],
    pub backdrop: Backdrop,
    /// The sprites stay on the screen as they were.
    still: bool,
    shown: [Sprite; 64],

    controls: Controls,
    credits_before: u8,
    clock: u16,
    chance: u16,

    /// A game is on.
    pub playing: bool,
    pub two_players: bool,
    /// Whose turn it is: 0 or 1.
    pub turn: usize,
    pub players: [Player; 2],
    waiting: Ground,
    pub best_score: u32,
    /// The round, up to 15. The second goes up with fygars popped.
    level: u8,
    pace: u8,
    speeds: Speeds,

    stages: Stages,
    pause: u8,
    paused: bool,
    life: Life,
    pub digger: Digger,
    pub hose: Hose,
    pub monsters: [Monster; MONSTERS],
    pub rocks: [Rock; ROCKS],
    veggie: Veggie,
    /// A player's "GAME OVER" is up.
    card: bool,
    card_left: u8,
    over: bool,
    over_left: u8,

    /// The title is on, and began.
    title_on: bool,
    title_begun: bool,
    /// The title's demo plays.
    pub demo: bool,
    title: title::Title,
    script: Script,
    /// The walk down to the start plays.
    walking_in: bool,
    /// "PUSH START" is up.
    start_shown: bool,
    /// Going on may be offered, and is.
    may_go_on: bool,
    offering: bool,
    offer_left: (u8, u8),
    /// The round the last game got to.
    last_round: u8,

    pub best: [best::Entry; 5],
    /// A name may have to be asked for once the card has been up.
    name_due: bool,
    name_held: bool,
    draw_best: bool,
    naming: Naming,
}

impl World {
    pub fn new(tables: Arc<Tables>, rules: Rules) -> Self {
        let best = best::first(&tables);
        let mut w = Self {
            sounds: Sounds::new(&tables.notes),
            tables,
            rules,
            tiles: [0; 0x400],
            sprites: Sprites::default_sprites(),
            backdrop: Backdrop::default(),
            still: false,
            shown: Sprites::default_sprites(),
            controls: Controls::default(),
            credits_before: 0,
            clock: 0,
            chance: 0,
            playing: false,
            two_players: false,
            turn: 0,
            players: Default::default(),
            waiting: Ground {
                tiles: vec![0; GROUND.len()],
                rocks: Default::default(),
                monsters: Default::default(),
            },
            best_score: best[0].score,
            level: 0,
            pace: 0,
            speeds: Speeds::default(),
            stages: Stages::default(),
            pause: 0,
            paused: false,
            life: Life::default(),
            digger: Digger { on: [-0x8000; 4], ..Default::default() },
            hose: Hose::default(),
            monsters: Default::default(),
            rocks: Default::default(),
            veggie: Veggie::default(),
            card: false,
            card_left: 0,
            over: false,
            over_left: 0,
            title_on: false,
            title_begun: false,
            demo: false,
            title: Default::default(),
            // The very first demo begins with a shot.
            script: Script { stick: Stick::from_script(0), ..Default::default() },
            walking_in: false,
            start_shown: false,
            may_go_on: false,
            offering: false,
            offer_left: (0, 0),
            last_round: 1,
            best,
            name_due: false,
            name_held: false,
            draw_best: false,
            naming: Naming::default(),
        };
        w.first_picture();
        w.show();
        w
    }

    /// A new title with other rules, and the best scores from before.
    pub fn restarted(&self, rules: Rules) -> Self {
        let mut w = Self::new(self.tables.clone(), rules);
        w.set_best(self.best);
        w
    }

    /// Puts best scores from before on the table.
    pub fn set_best(&mut self, best: [Entry; 5]) {
        self.best = best;
        self.best_score = best[0].score;
        self.write_high_score();
        self.draw_best_score();
    }

    /// Goes on by a sixtieth of a second. The sounds are played apart.
    pub fn tick(&mut self, controls: Controls) {
        self.controls = controls;
        if self.pause > 0 {
            self.pause -= 1;
        } else {
            self.run();
        }
        self.run_scenes();
        self.run_naming();
        self.show();
    }

    fn show(&mut self) {
        if !self.still {
            self.shown = self.sprites;
        } else {
            for (shown, now) in self.shown.iter_mut().zip(&self.sprites) {
                *shown = Sprite { x: shown.x, y: shown.y, ..*now };
            }
        }
    }

    pub fn picture(&self) -> Picture {
        Picture { tiles: self.tiles, sprites: self.shown, backdrop: self.backdrop }
    }

    pub fn mood(&self) -> Mood {
        Mood {
            demo: self.demo,
            silent_demo: self.rules.silent_demo,
            hit: self.life.crushed,
            dying: self.life.dying,
            hurry: self.life.ready_shown,
        }
    }

    /// Half a tick of sound: what the three voices are to do.
    pub fn play_sounds(&mut self) {
        let mood = self.mood();
        self.sounds.play(&self.tables.notes, mood);
    }

    /// The digger hangs on to a monster, or is about to.
    pub fn shooting(&self) -> bool {
        self.hose.out || self.hose.hooked
    }

    fn ask(&mut self, sound: usize) {
        self.sounds.asked[sound] = 1;
    }

    fn hush(&mut self, sound: usize) {
        self.sounds.asked[sound] = 0;
    }

    fn sounding(&self, sound: usize) -> bool {
        self.sounds.asked[sound] != 0
    }

    fn all_quiet(&mut self) {
        self.sounds.asked = [0; cue::COUNT];
        self.sounds.playing[..10].fill(false);
    }

    fn chance(&mut self) -> u8 {
        self.chance = self.chance.wrapping_mul(5).wrapping_add(1);
        self.chance as u8
    }

    fn player(&mut self) -> &mut Player {
        &mut self.players[self.turn]
    }

    fn round(&self) -> u8 {
        self.players[self.turn].round
    }

    /// What the digger is told, by whoever plays.
    fn orders(&self) -> Stick {
        if self.walking_in || self.demo { self.script.stick } else { self.controls.stick }
    }

    /// Off the screen there is nothing.
    fn tile(&self, at: i32) -> u8 {
        usize::try_from(at).ok().and_then(|at| self.tiles.get(at)).copied().unwrap_or(0xFF)
    }

    fn set_tile(&mut self, at: i32, to: u8) {
        if let Some(t) = usize::try_from(at).ok().and_then(|at| self.tiles.get_mut(at)) {
            *t = to;
        }
    }

    /// Words are written backwards in the bars at the top and the bottom.
    fn write_bar(&mut self, at: usize, words: usize, long: usize) {
        for i in 0..long {
            self.tiles[at - i] = self.tables.main[words + i];
        }
    }

    /// Words over the ground, which go against the columns.
    fn write_line(&mut self, at: usize, words: usize, long: usize) {
        for i in 0..long {
            self.tiles[at + 32 * i] = self.tables.main[words + i];
        }
    }

    fn put_sprites(&mut self, from: usize, places: usize, looks: usize, count: usize) {
        for i in 0..count {
            let t = &self.tables.main;
            let (at, look) = (places + 2 * i, looks + 2 * i);
            self.sprites[from + i] = Sprite { x: t[at], y: t[at + 1], code: t[look], colour: t[look + 1], flip: 0 };
        }
    }

    fn hide_hose(&mut self) {
        self.sprites[who::HOSE].iter_mut().for_each(|s| s.put(0, 0));
    }

    fn hide_fire(&mut self) {
        self.sprites[who::FIRE].iter_mut().for_each(|s| s.put(0, 0x50));
    }
}

/// `Default` only goes up to 32 of a thing.
trait Sprites {
    fn default_sprites() -> Self;
}

impl Sprites for [Sprite; 64] {
    fn default_sprites() -> Self {
        [Sprite::default(); 64]
    }
}

/// The tile a place is on.
fn tile_at(x: u8, y: u8) -> i32 {
    0x3A0 - 32 * i32::from(x.wrapping_sub(0x11) >> 3) + i32::from(y >> 3)
}

/// The four tiles something there is on: two at the top, two below.
fn four_tiles(x: u8, y: u8) -> [i32; 4] {
    let at = tile_at(x, y);
    [at, at - 32, at + 1, at - 31]
}

fn in_column(x: u8) -> bool {
    x & 15 == 1
}

fn in_row(y: u8) -> bool {
    if y < 0x20 { y == SURFACE } else { y & 15 == 0 }
}

/// A number under 100, a digit in each half.
fn digits(n: u8) -> u8 {
    n % 100 / 10 << 4 | n % 10
}
