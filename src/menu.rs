//! The in-game menu: opened over any view with Esc or a controller's menu
//! button, it pauses the game and changes `Settings`.
use crate::modes::{Overlay, ViewMode, VoxelCamera, Zoom, MAX_CURVE};
use crate::settings::{Settings, DIFFICULTIES, FRAME_RATES, LIVES, MAX_VOLUME};

/// Menu keys, as held bits.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CHOOSE: u32 = 16;
pub const BACK: u32 = 32;
/// Opens the menu, or closes it from any page.
pub const TOGGLE: u32 = 64;
/// Opens the menu, or goes back a page.
pub const ESCAPE: u32 = 128;

/// Turns held keys into presses: once when pressed, and again and again for
/// directions that stay held.
#[derive(Default)]
pub struct Presses {
    held: u32,
    wait: f32,
}

impl Presses {
    pub fn of(&mut self, held: u32, dt: f32) -> u32 {
        const REPEATING: u32 = UP | DOWN | LEFT | RIGHT;
        let mut pressed = held & !self.held;
        self.wait = if pressed & REPEATING != 0 { 0.4 } else { self.wait - dt };
        if pressed == 0 && held & REPEATING != 0 && self.wait <= 0.0 {
            pressed = held & REPEATING;
            self.wait = 0.09;
        }
        self.held = held;
        pressed
    }
}

/// What the menu asks the game to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Start a new game for this many players.
    NewGame(u8),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Main,
    Picture,
    Game,
    Controls,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Resume,
    NewGame(u8),
    View,
    Volume,
    Open(Page),
    Quit,
    Camera,
    Zoom,
    Figures,
    Detail,
    Curve,
    Map,
    FullScreen,
    FrameRate,
    ShowFps,
    Lives,
    Difficulty,
    TurnControls,
    DeadZone,
    Back,
}

const VIEWS: [(ViewMode, &str); 5] = [
    (ViewMode::Classic, "CLASSIC"),
    (ViewMode::Widescreen, "WIDESCREEN"),
    (ViewMode::Voxel, "VOXEL"),
    (ViewMode::FirstPerson, "FIRST PERSON"),
    (ViewMode::ThirdPerson, "THIRD PERSON"),
];

/// The view `by` places after this one, going round.
pub fn next_view(view: ViewMode, by: i32) -> ViewMode {
    let at = VIEWS.iter().position(|v| v.0 == view).unwrap_or(0) as i32;
    VIEWS[(at + by).rem_euclid(VIEWS.len() as i32) as usize].0
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Main => "DIG DUG",
            Self::Picture => "PICTURE",
            Self::Game => "GAME",
            Self::Controls => "CONTROLS",
        }
    }

    /// Phones have no use for the lines about windows and quitting.
    fn items(self, touch: bool) -> &'static [Item] {
        use Item::*;
        match self {
            Self::Main if touch => &[
                Resume,
                NewGame(1),
                NewGame(2),
                View,
                Volume,
                Open(Page::Picture),
                Open(Page::Game),
                Open(Page::Controls),
            ],
            Self::Picture if touch => &[View, Camera, Zoom, Figures, Detail, Curve, Map, ShowFps, Back],
            Self::Main => &[
                Resume,
                NewGame(1),
                NewGame(2),
                View,
                Volume,
                Open(Page::Picture),
                Open(Page::Game),
                Open(Page::Controls),
                Quit,
            ],
            Self::Picture => &[View, Camera, Zoom, Figures, Detail, Curve, Map, FullScreen, FrameRate, ShowFps, Back],
            Self::Game => &[Lives, Difficulty, Back],
            Self::Controls => &[TurnControls, DeadZone, Back],
        }
    }

    fn notes(self, touch: bool) -> &'static [&'static str] {
        match self {
            Self::Controls if touch => &[
                "DRAG ON THE LEFT TO MOVE",
                "TOUCH THE RIGHT SIDE TO PUMP",
                "OR CONNECT A CONTROLLER",
            ],
            Self::Game => &["LIVES AND DIFFICULTY", "CHANGE WITH THE NEXT NEW GAME"],
            Self::Controls => &[
                "MOVE    D-PAD OR LEFT STICK",
                "PUMP    A, X OR RIGHT TRIGGER",
                "VIEW    LB AND RB",
                "ZOOM    RIGHT STICK UP AND DOWN",
                "ORBIT   RIGHT STICK SIDEWAYS",
                "CAMERA  CLICK RIGHT STICK",
                "MAP     Y",
                "START   BEGIN A GAME OR PAUSE",
                "BACK    THIS MENU",
            ],
            _ => &[],
        }
    }
}

impl Item {
    fn label(self) -> &'static str {
        match self {
            Self::Resume => "RESUME",
            Self::NewGame(1) => "NEW GAME",
            Self::NewGame(_) => "NEW 2 PLAYER GAME",
            Self::View => "VIEW",
            Self::Volume => "VOLUME",
            Self::Open(Page::Picture) => "PICTURE...",
            Self::Open(Page::Game) => "LIVES AND DIFFICULTY...",
            Self::Open(_) => "CONTROLS...",
            Self::Quit => "QUIT",
            Self::Camera => "VOXEL CAMERA",
            Self::Zoom => "ZOOM OUT",
            Self::Figures => "CHARACTERS",
            Self::Detail => "DIRT AND ROCKS",
            Self::Curve => "V-CURVE",
            Self::Map => "SMALL MAP",
            Self::FullScreen => "FULL SCREEN",
            Self::FrameRate => "FRAME RATE LIMIT",
            Self::ShowFps => "SHOW FRAME RATE",
            Self::Lives => "LIVES",
            Self::Difficulty => "DIFFICULTY",
            Self::TurnControls => "3RD PERSON",
            Self::DeadZone => "STICK DEAD ZONE",
            Self::Back => "BACK",
        }
    }

    /// Its setting in words, or None for something that isn't a setting.
    fn value(self, s: &Settings) -> Option<String> {
        let on = |b: bool| if b { "ON" } else { "OFF" }.to_string();
        Some(match self {
            Self::View => VIEWS.iter().find(|v| v.0 == s.view)?.1.into(),
            Self::Volume if s.volume == 0 => "OFF".into(),
            Self::Volume => format!("{}%", s.volume * 100 / MAX_VOLUME),
            Self::Camera => if s.camera == VoxelCamera::Follow { "FOLLOW" } else { "WHOLE FIELD" }.into(),
            Self::Zoom => s.zoom().map_or("-".into(), |z| format!("{:.0}%", z * 100.0)),
            Self::Figures => if s.figures { "3D" } else { "FLAT" }.into(),
            Self::Detail => if s.detail { "DETAILED" } else { "PLAIN" }.into(),
            Self::Curve if s.curve == 0 => "OFF".into(),
            Self::Curve => s.curve.to_string(),
            Self::Map => on(s.map),
            Self::FullScreen => on(s.fullscreen),
            Self::FrameRate if s.fps == 0 => "NONE".into(),
            Self::FrameRate => s.fps.to_string(),
            Self::ShowFps => on(s.show_fps),
            Self::Lives => LIVES[s.lives].0.to_string(),
            Self::Difficulty => DIFFICULTIES[s.difficulty].0.into(),
            Self::TurnControls => if s.turn_controls { "BEHIND HIM" } else { "FIXED" }.into(),
            Self::DeadZone => format!("{}%", s.dead_zone),
            _ => return None,
        })
    }

    fn change(self, s: &mut Settings, by: i32) {
        let step = |at: usize, len: usize| (at as i32 + by).rem_euclid(len as i32) as usize;
        match self {
            Self::View => s.view = next_view(s.view, by),
            Self::Volume => s.volume = (s.volume as i32 + by).clamp(0, MAX_VOLUME as i32) as u32,
            Self::Camera => {
                s.camera = match s.camera {
                    VoxelCamera::Overview => VoxelCamera::Follow,
                    VoxelCamera::Follow => VoxelCamera::Overview,
                }
            }
            Self::Zoom => {
                let zoom = match (s.view, s.camera) {
                    (ViewMode::ThirdPerson, _) => &mut s.chase_zoom,
                    (ViewMode::Voxel, VoxelCamera::Follow) => &mut s.follow_zoom,
                    _ => return,
                };
                *zoom = ((*zoom * 10.0).round() / 10.0 + by as f32 * 0.1).clamp(Zoom::MIN, Zoom::MAX);
            }
            Self::Figures => s.figures = !s.figures,
            Self::Detail => s.detail = !s.detail,
            Self::Curve => s.curve = step(s.curve as usize, MAX_CURVE as usize + 1) as u32,
            Self::Map => s.map = !s.map,
            Self::FullScreen => s.fullscreen = !s.fullscreen,
            Self::FrameRate => {
                let at = FRAME_RATES.iter().position(|f| *f == s.fps).unwrap_or(0);
                s.fps = FRAME_RATES[step(at, FRAME_RATES.len())];
            }
            Self::ShowFps => s.show_fps = !s.show_fps,
            Self::Lives => s.lives = step(s.lives, LIVES.len()),
            Self::Difficulty => s.difficulty = step(s.difficulty, DIFFICULTIES.len()),
            Self::TurnControls => s.turn_controls = !s.turn_controls,
            Self::DeadZone => s.dead_zone = (s.dead_zone as i32 + by * 5).clamp(5, 90) as u32,
            _ => {}
        }
    }
}

/// The arcade's own 8x8 letters, from its ROM.
pub type Letters = [[[u8; 8]; 8]];

#[derive(Default)]
pub struct Menu {
    page: Option<Page>,
    row: usize,
    /// Row of the main page to go back to.
    main_row: usize,
    /// Asked once whether to end the game in progress.
    sure: bool,
    /// Laid out for fingers: see `for_touch`.
    touch: bool,
}

/// Size of the menu in letters, and where its lines start and how far apart
/// they are, in eighths of a letter.
const COLS: i32 = 34;
const ROWS: i32 = 27;
const FIRST_LINE: i32 = 34;

/// Screen pixels per letter pixel, and the menu's left and top edges.
fn place(w: usize, h: usize) -> (i32, i32, i32) {
    let (w, h) = (w as i32, h as i32);
    let k = (w / (COLS * 8)).min(h / (ROWS * 8)).max(1);
    (k, (w - COLS * 8 * k) / 2, (h - ROWS * 8 * k) / 2)
}

impl Menu {
    /// A menu for a touch screen, used with `tap`.
    pub fn for_touch() -> Self {
        Self { touch: true, ..Self::default() }
    }

    fn line_height(&self) -> i32 {
        if self.touch { 17 } else { 13 }
    }

    /// Handles a tap at `x`, `y` on a `w` by `h` screen. A tap on a line
    /// chooses it, or steps its setting: back on the left half of its value,
    /// forward anywhere else. A tap outside the menu goes back.
    pub fn tap(
        &mut self, (x, y): (i32, i32), (w, h): (usize, usize), s: &mut Settings, playing: bool,
    ) -> Option<Action> {
        let page = self.page?;
        let (k, left, top) = place(w, h);
        if x < left || y < top || x >= left + COLS * 8 * k || y >= top + ROWS * 8 * k {
            return self.press(BACK, s, playing);
        }
        let (col, row) = ((x - left) / k, (y - top) / k);
        let step = self.line_height();
        let line = (row - FIRST_LINE + (step - 8) / 2).div_euclid(step);
        let items = page.items(self.touch);
        let item = *usize::try_from(line).ok().and_then(|i| items.get(i))?;
        if self.row != line as usize {
            (self.row, self.sure) = (line as usize, false);
        }
        let Some(value) = item.value(s) else { return self.press(CHOOSE, s, playing) };
        // Values are drawn as "< value >", ending a letter from the edge.
        let start = (COLS - 1 - (value.chars().count() as i32 + 4)) * 8;
        let middle = (start + (COLS - 1) * 8) / 2;
        let by = if (start - 8..middle).contains(&col) { -1 } else { 1 };
        // A tap can't be held to repeat, so zoom moves further.
        item.change(s, if item == Item::Zoom { by * 3 } else { by });
        None
    }

    pub fn is_open(&self) -> bool {
        self.page.is_some()
    }

    pub fn open(&mut self) {
        *self = Self { page: Some(Page::Main), touch: self.touch, ..Self::default() };
    }

    pub fn close(&mut self) {
        self.page = None;
    }

    pub fn selected(&self) -> Option<Item> {
        self.page.map(|p| p.items(self.touch)[self.row])
    }

    /// Handles presses. `playing` means a game is in progress, which ending
    /// takes a second press.
    pub fn press(&mut self, pressed: u32, s: &mut Settings, playing: bool) -> Option<Action> {
        let Some(page) = self.page else {
            if pressed & (TOGGLE | ESCAPE) != 0 {
                self.open();
            }
            return None;
        };
        let items = page.items(self.touch);
        let count = items.len();
        if pressed & (UP | DOWN | BACK | TOGGLE | ESCAPE) != 0 {
            self.sure = false;
        }
        if pressed & TOGGLE != 0 {
            self.close();
        } else if pressed & (BACK | ESCAPE) != 0 {
            self.back(page);
        } else if pressed & UP != 0 {
            self.row = (self.row + count - 1) % count;
        } else if pressed & DOWN != 0 {
            self.row = (self.row + 1) % count;
        } else if pressed & (LEFT | RIGHT) != 0 {
            items[self.row].change(s, if pressed & LEFT != 0 { -1 } else { 1 });
        } else if pressed & CHOOSE != 0 {
            let item = items[self.row];
            match item {
                Item::Resume => self.close(),
                Item::Back => self.back(page),
                Item::Open(to) => {
                    self.main_row = self.row;
                    (self.page, self.row) = (Some(to), 0);
                }
                Item::NewGame(_) | Item::Quit if playing && !self.sure => self.sure = true,
                Item::NewGame(players) => {
                    self.close();
                    return Some(Action::NewGame(players));
                }
                Item::Quit => return Some(Action::Quit),
                _ => item.change(s, 1),
            }
        }
        None
    }

    fn back(&mut self, page: Page) {
        if page == Page::Main {
            self.close();
        } else {
            (self.page, self.row) = (Some(Page::Main), self.main_row);
        }
    }

    /// Draws the open menu over a `w` by `h` picture.
    pub fn draw(&self, s: &Settings, pad: Option<&str>, letters: &Letters, w: usize, h: usize) -> Vec<Overlay> {
        let (red, yellow, white, blue, grey): (u32, u32, u32, u32, u32) =
            (0xFF0000, 0xFFDE00, 0xDEDEDE, 0x47B8FF, 0x909090);
        let mut out = Vec::new();
        let Some(page) = self.page else { return out };
        let (k, left, top) = place(w, h);
        let (w, h) = (w as i32, h as i32);
        out.push(Overlay::Dim { x: 0, y: 0, w, h, keep: 0.45 });
        out.push(Overlay::Dim { x: left, y: top, w: COLS * 8 * k, h: ROWS * 8 * k, keep: 0.25 });
        // `col` and `row` count eighths of a letter.
        let mut text = |t: &str, col: i32, row: i32, rgb: u32| {
            for (i, c) in t.chars().enumerate() {
                letter(&mut out, letters, c, left + (col + i as i32 * 8) * k, top + row * k, k, rgb);
            }
        };
        let middle = |t: &str| (COLS - t.chars().count() as i32) * 4;
        text(page.title(), middle(page.title()), 12, red);
        let mut y = FIRST_LINE;
        for (i, item) in page.items(self.touch).iter().enumerate() {
            let chosen = i == self.row;
            let rgb = if chosen { yellow } else { white };
            if chosen {
                text(">", 12, y, red);
            }
            let asking = chosen && self.sure;
            text(if asking { "PRESS AGAIN TO END THIS GAME" } else { item.label() }, 24, y, rgb);
            if let Some(v) = item.value(s) {
                let v = if chosen { format!("< {v} >") } else { format!("{v}  ") };
                text(&v, (COLS - 1 - v.chars().count() as i32) * 8, y, if chosen { yellow } else { blue });
            }
            y += self.line_height();
        }
        y += 6;
        for note in page.notes(self.touch) {
            text(note, 24, y, grey);
            y += 11;
        }
        let touch = self.touch && pad.is_none();
        let pad = pad.map_or(if touch { "TOUCH CONTROLS" } else { "NO CONTROLLER FOUND" }.into(), |p| format!("{p} CONTROLLER"));
        text(&pad, middle(&pad), ROWS * 8 - 32, grey);
        let help = if touch {
            "TAP A LINE TO CHANGE IT"
        } else if pad.starts_with("NO ") { "ARROWS  ENTER CHOOSE  ESC BACK" } else { "D-PAD  A CHOOSE  B BACK" };
        text(help, middle(help), ROWS * 8 - 18, grey);
        out
    }
}

/// Signs the arcade's letters lack, eight rows of eight.
fn sign(c: char) -> Option<[u8; 8]> {
    Some(match c {
        '>' => [0x60, 0x70, 0x78, 0x7C, 0x78, 0x70, 0x60, 0],
        '<' => [0x06, 0x0E, 0x1E, 0x3E, 0x1E, 0x0E, 0x06, 0],
        '-' => [0, 0, 0, 0x3C, 0x3C, 0, 0, 0],
        '%' => [0x62, 0x64, 0x08, 0x10, 0x20, 0x4C, 0x8C, 0],
        ',' => [0, 0, 0, 0, 0, 0x18, 0x18, 0x30],
        _ => return None,
    })
}

fn letter(out: &mut Vec<Overlay>, letters: &Letters, c: char, x: i32, y: i32, k: i32, rgb: u32) {
    let code = match c {
        '0'..='9' => 0x10 + (c as usize - '0' as usize),
        'A'..='Z' => 0x1A + (c as usize - 'A' as usize),
        '.' => 0x35,
        _ => 0,
    };
    let own = sign(c);
    for row in 0..8usize {
        let on = |col: usize| match own {
            Some(rows) => rows[row] & (0x80 >> col) != 0,
            None => code != 0 && letters.get(code).is_some_and(|l| l[row][col] != 0),
        };
        let mut col = 0;
        while col < 8 {
            let start = col;
            while col < 8 && on(col) {
                col += 1;
            }
            if col > start {
                let (x, y) = (x + start as i32 * k, y + row as i32 * k);
                out.push(Overlay::Fill { x, y, w: (col - start) as i32 * k, h: k, rgb });
            }
            col += 1;
        }
    }
}

/// Puts in the coins and presses start, as a player would.
#[derive(Clone, Copy, Debug)]
pub struct Starter {
    players: u8,
    ticks: u32,
}

impl Starter {
    pub fn new(players: u8) -> Self {
        Self { players, ticks: 0 }
    }

    /// The cabinet buttons for this tick, or None when done (or, after ten
    /// seconds, given up).
    pub fn step(&mut self, credits: u8, in_game: bool) -> Option<u8> {
        use crate::hardware::{INPUT_COIN, INPUT_START1, INPUT_START2};
        if in_game || self.ticks > 600 {
            return None;
        }
        // Held a few ticks and let go a few, since the cabinet wants both.
        let down = self.ticks % 12 < 6;
        self.ticks += 1;
        Some(match (down, credits >= self.players) {
            (false, _) => 0,
            (true, false) => INPUT_COIN,
            (true, true) if self.players > 1 => INPUT_START2,
            (true, true) => INPUT_START1,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choose(menu: &mut Menu, s: &mut Settings, item: Item) {
        for _ in 0..20 {
            if menu.selected() == Some(item) {
                return;
            }
            menu.press(DOWN, s, false);
        }
        panic!("no {item:?} on this page");
    }

    #[test]
    fn every_setting_can_be_changed_from_the_menu() {
        for page in [Page::Main, Page::Picture, Page::Game, Page::Controls] {
            for item in page.items(false) {
                let mut s = Settings { view: ViewMode::ThirdPerson, volume: 5, ..Settings::default() };
                if item.value(&s).is_none() {
                    continue;
                }
                let before = s.clone();
                item.change(&mut s, 1);
                assert_ne!(s, before, "{item:?}");
                assert_ne!(item.value(&s), item.value(&before), "{item:?}");
                item.change(&mut s, -1);
                assert_eq!(s, before, "{item:?}");
            }
        }
    }

    #[test]
    fn pages_open_and_go_back_to_where_they_were() {
        let (mut m, mut s) = (Menu::default(), Settings::default());
        m.press(TOGGLE, &mut s, false);
        choose(&mut m, &mut s, Item::Open(Page::Picture));
        m.press(CHOOSE, &mut s, false);
        choose(&mut m, &mut s, Item::ShowFps);
        m.press(RIGHT, &mut s, false);
        assert!(s.show_fps);
        m.press(BACK, &mut s, false);
        assert_eq!(m.selected(), Some(Item::Open(Page::Picture)));
        m.press(BACK, &mut s, false);
        assert!(!m.is_open());
    }

    #[test]
    fn ending_a_game_asks_first() {
        let (mut m, mut s) = (Menu::default(), Settings::default());
        m.open();
        choose(&mut m, &mut s, Item::Quit);
        assert_eq!(m.press(CHOOSE, &mut s, true), None);
        assert_eq!(m.press(CHOOSE, &mut s, true), Some(Action::Quit));
        m.open();
        choose(&mut m, &mut s, Item::NewGame(1));
        assert_eq!(m.press(CHOOSE, &mut s, false), Some(Action::NewGame(1)));
        assert!(!m.is_open());
    }

    #[test]
    fn a_held_direction_repeats_but_a_held_button_does_not() {
        let mut p = Presses::default();
        let count = |p: &mut Presses, key| (0..60).filter(|_| p.of(key, 1.0 / 60.0) != 0).count();
        assert!((6..=8).contains(&count(&mut p, DOWN)));
        assert_eq!(p.of(0, 0.01), 0);
        assert_eq!(count(&mut p, CHOOSE), 1);
    }

    #[test]
    fn all_text_fits_and_uses_letters_there_are() {
        let letters = vec![[[1u8; 8]; 8]; 128];
        for page in [Page::Main, Page::Picture, Page::Game, Page::Controls] {
            for view in VIEWS {
                let s = Settings { view: view.0, ..Settings::default() };
                for item in page.items(false) {
                    let value = item.value(&s).map_or(0, |v| v.len() + 4);
                    assert!(3 + item.label().len() + value < 34, "{item:?}");
                }
                for row in 0..page.items(false).len() {
                    let m = Menu { page: Some(page), row, main_row: 0, sure: true, touch: false };
                    for (w, h) in [(720, 912), (1920, 1080), (1280, 720)] {
                        for o in m.draw(&s, Some("PLAYSTATION"), &letters, w, h) {
                            if let Overlay::Fill { x, y, w: fw, h: fh, .. } = o {
                                assert!(x >= 0 && y >= 0 && x + fw <= w as i32 && y + fh <= h as i32);
                            }
                        }
                    }
                }
            }
        }
        let known = |c: char| matches!(c, 'A'..='Z' | '0'..='9' | '.' | ' ') || sign(c).is_some();
        for note in [Page::Game, Page::Controls].iter().flat_map(|p| [p.notes(false), p.notes(true)].concat()) {
            assert!(note.len() <= 31 && note.chars().all(known), "{note}");
        }
    }

    #[test]
    fn taps_reach_every_line_of_a_phone_menu() {
        let letters = vec![[[1u8; 8]; 8]; 128];
        for size in [(1792, 828), (828, 1064)] {
            let (k, left, top) = place(size.0, size.1);
            for page in [Page::Main, Page::Picture, Page::Game, Page::Controls] {
                for (row, item) in page.items(true).iter().enumerate() {
                    let mut m = Menu { page: Some(page), ..Menu::for_touch() };
                    let mut s = Settings { view: ViewMode::ThirdPerson, volume: 5, ..Settings::default() };
                    let before = s.clone();
                    let y = top + (FIRST_LINE + row as i32 * 17 + 4) * k;
                    // The lines and what is under them must not touch.
                    assert!(y + 4 * k < top + (ROWS * 8 - 32) * k);
                    let right = left + (COLS - 2) * 8 * k;
                    let action = m.tap((right, y), size, &mut s, false);
                    if let Some(value) = item.value(&before) {
                        assert_ne!(s, before, "{item:?}");
                        // Back again, by the arrow on the left of the value.
                        let arrow = COLS - 1 - (item.value(&s).unwrap_or(value).len() as i32 + 4);
                        m.tap((left + (arrow * 8 + 4) * k, y), size, &mut s, false);
                        assert_eq!(s.to_text(), before.to_text(), "{item:?}");
                    } else {
                        assert!(action.is_some() || m.page != Some(page), "{item:?}");
                    }
                }
            }
            let (mut m, mut s) = (Menu::for_touch(), Settings::default());
            m.open();
            assert!(!m.draw(&s, None, &letters, size.0, size.1).is_empty());
            m.tap((0, 0), size, &mut s, true);
            assert!(!m.is_open());
        }
    }
}
