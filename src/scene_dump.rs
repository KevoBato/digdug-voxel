//! `digdug --dump-scene N`: play N frames without a window and print the scene as JSON.
//!
//! The reader is deliberately private to this debugging tool. Coordinates are arcade pixels of the 224x288 picture (top-left of a 16x16
//! body), converted from actor coordinates with `x - 16`, `y + 16`.
use std::fmt::Write as _;
use std::path::Path;

use crate::native::watch::{MonsterStatus, RockStatus};
use crate::native::{who, Backdrop, Picture};
use crate::display::{DisplayOptions, WidePresenter};
use crate::session::Session;
use crate::rom::DigDugRoms;
use crate::video::{render_arcade_frame, save_png, ARCADE_HEIGHT, ARCADE_WIDTH, TILEADDR};

pub const USAGE: &str = "\
digdug --dump-scene FRAMES [--scene-script FILE] [--output FILE]
       [--screenshot FILE.png [--window-size WxH] [--integer-scale] [--texture-pack FOLDER]]

Runs FRAMES frames from the title on without a window and prints the scene as JSON.
By default a coin and 1P start are pressed from frame 200. A script replaces those
presses: each line is `<hex buttons> <frames>`, also starting at frame 200.";

const MAX_FRAMES: u64 = 100_000;
const SCRIPT_START: u64 = 200;
const DEFAULT_SCRIPT: &str = "00 5\n40 6\n00 14\n20 6\n";

// Which sprites they are.
const PLAYER_SLOT: usize = 17;
const ROCK_SLOT: usize = 30;
const ENEMY_SLOT: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Hud,
    Surface,
    Dirt,
    /// Partly carved: the set pixels of this character's bitmap are the open part.
    Edge(u8),
    Open,
    /// Lettering drawn over the playfield, e.g. the between-player messages.
    Text(u8),
}

impl Cell {
    fn classify(row: usize, code: u8) -> Self {
        match (row, code & 0x7F) {
            (0..=1 | 34.., _) => Self::Hud,
            (2..=4, _) => Self::Surface,
            (_, 0x7F) => Self::Dirt,
            (_, 0x0C) => Self::Open,
            (_, edge @ 0..=0x0B) => Self::Edge(edge),
            (_, other) => Self::Text(other),
        }
    }

    fn symbol(self) -> char {
        match self {
            Self::Hud => 'H',
            Self::Surface => 'S',
            Self::Dirt => '#',
            Self::Edge(_) => '+',
            Self::Open => '.',
            Self::Text(_) => 'T',
        }
    }
}

#[derive(Debug)]
struct Sprite {
    slot: usize,
    code: u8,
    color: u8,
    flags: u8,
    x: i32,
    y: i32,
    size: (u8, u8),
}

#[derive(Debug)]
struct RowColors {
    /// 1 (top) to 4 (deepest); `None` outside the dirt or off the gameplay background.
    layer: Option<u8>,
    /// Most and second-most common colors of the row's background art.
    base: u32,
    accent: u32,
}

#[derive(Debug)]
struct Player {
    x: i32,
    y: i32,
    facing: Option<&'static str>,
    digging: bool,
    harpoon: bool,
    sprite: Option<Sprite>,
}

#[derive(Debug)]
struct Enemy {
    slot: usize,
    kind: &'static str,
    state: &'static str,
    ghosting: bool,
    inflation: u8,
    x: i32,
    y: i32,
    facing: Option<&'static str>,
    sprite: Option<Sprite>,
}

#[derive(Debug)]
struct Rock {
    slot: usize,
    state: &'static str,
    x: i32,
    y: i32,
    sprite: Option<Sprite>,
}

#[derive(Debug)]
struct Scene {
    frame: u64,
    in_game: bool,
    attract_demo: bool,
    active_player: u8,
    round: u8,
    lives: [u8; 2],
    scores: [u32; 2],
    high_score: u32,
    credits: u8,
    cells: [[Cell; 28]; 36],
    codes: [[u8; 28]; 36],
    rows: Vec<RowColors>,
    player: Option<Player>,
    enemies: Vec<Enemy>,
    rocks: Vec<Rock>,
    sprites: Vec<Sprite>,
}

fn facing(latch: u8) -> Option<&'static str> {
    match latch & 0x0F {
        0 => Some("up"),
        2 => Some("right"),
        4 => Some("down"),
        6 => Some("left"),
        _ => None,
    }
}

fn screen(x: u8, y: u8) -> (i32, i32) {
    (i32::from(x) - 16, i32::from(y) + 16)
}

fn sprite(picture: &Picture, slot: usize) -> Option<Sprite> {
    let s = &picture.sprites[slot];
    if s.x == 0 {
        return None;
    }
    let code = s.code;
    let mut flags = s.flip;
    if code & 0x80 != 0 {
        flags |= 0x0C;
    }
    let (x, y) = s.place();
    let extent = |bit: u8| if flags & bit != 0 { 32 } else { 16 };
    Some(Sprite {
        slot,
        code,
        color: s.colour & 0x3F,
        flags,
        x,
        y,
        size: (extent(8), extent(4)),
    })
}

fn row_colors(roms: &DigDugRoms, backdrop: Backdrop, row: usize) -> RowColors {
    if backdrop.black {
        return RowColors { layer: None, base: 0, accent: 0 };
    }
    let map = usize::from(backdrop.map);
    let mut counts: Vec<(u32, usize)> = Vec::new();
    let mut group = 0;
    for &address in &TILEADDR[row] {
        let tile = usize::from(roms.gfx4_playfield[usize::from(address) + map * 0x400]);
        group = tile >> 4;
        let colors = &roms.tile_clut_rgb[(16 * usize::from(backdrop.colours) + group) & 0x3F];
        for &pen in roms.bgtiles_decoded[tile].iter().flatten() {
            let color = colors[usize::from(pen & 3)];
            match counts.iter_mut().find(|(c, _)| *c == color) {
                Some((_, n)) => *n += 1,
                None => counts.push((color, 1)),
            }
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    // The gameplay map uses color group 0 for the top layer, then 2, 3 and 4.
    let layer = match (map, row, group) {
        (0, 5..=33, 0) => Some(1),
        (0, 5..=33, 2..=4) => Some(group as u8),
        _ => None,
    };
    RowColors { layer, base: counts[0].0, accent: counts.get(1).unwrap_or(&counts[0]).0 }
}

fn read_scene(session: &Session) -> Scene {
    let (world, picture) = (&session.world, &session.world.picture());
    let now = world.watch();
    let me = world.sprites[who::DIGGER];
    let codes: [[u8; 28]; 36] =
        std::array::from_fn(|r| std::array::from_fn(|c| picture.tiles[usize::from(TILEADDR[r][c])]));
    let cells = std::array::from_fn(|r| std::array::from_fn(|c| Cell::classify(r, codes[r][c])));

    // X is 0 or $F1 while the player is off the field (setup and after a death).
    let player = (!matches!(me.x, 0 | 0xF1)).then(|| {
        let (x, y) = screen(me.x, me.y);
        Player {
            x,
            y,
            facing: facing(world.digger.way),
            digging: now.digging,
            harpoon: world.shooting(),
            sprite: sprite(picture, PLAYER_SLOT),
        }
    });

    let enemies = (0..8)
        .filter(|&i| now.monsters[i].here())
        .map(|i| {
            let m = &world.monsters[i];
            let (x, y) = screen(m.x, m.y);
            Enemy {
                slot: i,
                kind: if m.fygar { "fygar" } else { "pooka" },
                state: match now.monsters[i] {
                    MonsterStatus::Unused => "unused",
                    MonsterStatus::DefeatedPopped => "defeated_popped",
                    MonsterStatus::DefeatedCrushed => "defeated_crushed",
                    MonsterStatus::Escaped => "escaped",
                    MonsterStatus::Walking => "walking",
                    MonsterStatus::Ghosting => "ghosting",
                    MonsterStatus::BreathingFire => "breathing_fire",
                    MonsterStatus::Escaping => "escaping",
                    MonsterStatus::Inflating => "inflating",
                    MonsterStatus::Popping => "popping",
                    MonsterStatus::Crushed => "crushed",
                },
                ghosting: m.ghost,
                inflation: m.air,
                x,
                y,
                facing: facing(m.way),
                sprite: sprite(picture, ENEMY_SLOT + i),
            }
        })
        .collect();

    let rocks = (0..8)
        .filter(|&i| world.rocks[i].x != 0)
        .filter_map(|i| {
            let state = match now.rocks[i] {
                RockStatus::Unused => return None,
                RockStatus::Resting => "resting",
                RockStatus::Wobbling => "wobbling",
                RockStatus::Falling => "falling",
                RockStatus::Shattering => "shattering",
                RockStatus::Shattered => "shattered",
            };
            let (x, y) = screen(world.rocks[i].x, world.rocks[i].y);
            Some(Rock { slot: i, state, x, y, sprite: sprite(picture, ROCK_SLOT + i) })
        })
        .collect();

    Scene {
        frame: session.ticks,
        in_game: world.playing,
        attract_demo: world.demo,
        active_player: world.turn as u8 + 1,
        round: now.round,
        lives: world.players.map(|p| p.lives),
        scores: world.players.map(|p| p.score),
        high_score: world.best_score,
        credits: session.credits,
        cells,
        codes,
        rows: (0..36).map(|r| row_colors(&session.roms, picture.backdrop, r)).collect(),
        player,
        enemies,
        rocks,
        sprites: (0..64).filter_map(|slot| sprite(picture, slot)).collect(),
    }
}

// JSON output. Every string is a fixed ASCII name, so nothing needs escaping.

fn text(value: Option<&str>) -> String {
    value.map_or("null".into(), |v| format!("\"{v}\""))
}

fn list<T>(items: &[T], json: impl Fn(&T) -> String) -> String {
    if items.is_empty() {
        return "[]".into();
    }
    let lines: Vec<_> = items.iter().map(|item| format!("    {}", json(item))).collect();
    format!("[\n{}\n  ]", lines.join(",\n"))
}

fn sprite_json(s: &Sprite) -> String {
    format!(
        r#"{{"slot": {}, "code": {}, "color": {}, "flags": {}, "x": {}, "y": {}, "w": {}, "h": {}}}"#,
        s.slot, s.code, s.color, s.flags, s.x, s.y, s.size.0, s.size.1
    )
}

fn sprite_or_null(s: &Option<Sprite>) -> String {
    s.as_ref().map_or("null".into(), sprite_json)
}

impl Scene {
    fn to_json(&self) -> String {
        let mut out = String::with_capacity(16 * 1024);
        let _ = write!(
            out,
            "{{\n  \"frame\": {}, \"in_game\": {}, \"attract_demo\": {}, \"active_player\": {}, \"round\": {},\n  \
             \"lives\": {:?}, \"scores\": {:?}, \"high_score\": {}, \"credits\": {},\n",
            self.frame, self.in_game, self.attract_demo, self.active_player, self.round,
            self.lives, self.scores, self.high_score, self.credits
        );
        let _ = writeln!(
            out,
            "  \"legend\": {{\"H\": \"hud\", \"S\": \"surface\", \"#\": \"dirt\", \"+\": \"tunnel edge\", \".\": \"open\", \"T\": \"text\"}},"
        );
        let _ = writeln!(
            out,
            "  \"tiles\": {},",
            list(&self.cells, |row| format!("\"{}\"", row.iter().map(|c| c.symbol()).collect::<String>()))
        );
        let _ = writeln!(out, "  \"tile_codes\": {},", list(&self.codes, |row| format!("{row:?}")));
        let _ = writeln!(
            out,
            "  \"rows\": {},",
            list(&self.rows, |r| format!(
                r##"{{"layer": {}, "base": "#{:06X}", "accent": "#{:06X}"}}"##,
                r.layer.map_or("null".into(), |l| l.to_string()), r.base, r.accent
            ))
        );
        let player = self.player.as_ref().map_or("null".into(), |p| format!(
            r#"{{"x": {}, "y": {}, "facing": {}, "digging": {}, "harpoon": {}, "sprite": {}}}"#,
            p.x, p.y, text(p.facing), p.digging, p.harpoon, sprite_or_null(&p.sprite)
        ));
        let _ = writeln!(out, "  \"player\": {player},");
        let _ = writeln!(
            out,
            "  \"enemies\": {},",
            list(&self.enemies, |e| format!(
                r#"{{"slot": {}, "kind": "{}", "state": "{}", "ghosting": {}, "inflation": {}, "x": {}, "y": {}, "facing": {}, "sprite": {}}}"#,
                e.slot, e.kind, e.state, e.ghosting, e.inflation, e.x, e.y, text(e.facing), sprite_or_null(&e.sprite)
            ))
        );
        let _ = writeln!(
            out,
            "  \"rocks\": {},",
            list(&self.rocks, |r| format!(
                r#"{{"slot": {}, "state": "{}", "x": {}, "y": {}, "sprite": {}}}"#,
                r.slot, r.state, r.x, r.y, sprite_or_null(&r.sprite)
            ))
        );
        let _ = write!(out, "  \"sprites\": {}\n}}\n", list(&self.sprites, sprite_json));
        out
    }
}

type Script = Vec<(u8, u64)>;

fn parse_script(source: &str) -> Result<Script, String> {
    let mut steps = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let step = line.split_once(char::is_whitespace).and_then(|(buttons, frames)| {
            Some((u8::from_str_radix(buttons, 16).ok()?, frames.trim().parse().ok().filter(|&n| n > 0)?))
        });
        steps.push(step.ok_or(format!("script line {}: expected `<hex buttons> <frames>`", index + 1))?);
    }
    Ok(steps)
}

fn play(session: &mut Session, script: &Script, frames: u64) {
    let mut presses = script.iter().flat_map(|&(buttons, n)| (0..n).map(move |_| buttons));
    for frame in 1..=frames {
        session.buttons = if frame < SCRIPT_START { 0 } else { presses.next().unwrap_or(0) };
        session.tick();
    }
}

struct Options {
    frames: u64,
    script: Option<String>,
    output: Option<String>,
    screenshot: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options { frames: 0, script: None, output: None, screenshot: None };
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let mut value = || args.next().cloned().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--dump-scene" => {
                options.frames = value()?.parse().ok().filter(|n| (1..=MAX_FRAMES).contains(n))
                    .ok_or(format!("--dump-scene needs a frame count from 1 to {MAX_FRAMES}"))?;
            }
            "--scene-script" => options.script = Some(value()?),
            "--output" => options.output = Some(value()?),
            "--screenshot" => options.screenshot = Some(value()?),
            // Checked by `DisplayOptions::parse`.
            "--window-size" | "--texture-pack" => drop(value()?),
            "--integer-scale" => {}
            other => return Err(format!("unknown option {other}\n\n{USAGE}")),
        }
    }
    Ok(options)
}

fn dump(args: &[String]) -> Result<(), String> {
    let options = parse_args(args)?;
    let display = DisplayOptions::parse(args)?;
    let script = match &options.script {
        Some(path) => parse_script(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?)?,
        None => parse_script(DEFAULT_SCRIPT)?,
    };
    let roms = DigDugRoms::load_from_extracted_dir(Path::new("roms/extracted"))?;
    let mut session = Session::new(roms);
    play(&mut session, &script, options.frames);

    if let Some(path) = &options.screenshot {
        let mut arcade = Box::new([0u32; ARCADE_WIDTH * ARCADE_HEIGHT]);
        render_arcade_frame(&session.world.picture(), &session.roms, &mut arcade);
        let (width, height) = display.window_size.unwrap_or((1920, 1080));
        let mut presenter = WidePresenter::from_options(&display)?;
        let picture = presenter.present(&session, &arcade, width, height);
        save_png(Path::new(path), picture, width, height).map_err(|e| format!("{path}: {e}"))?;
    }
    let json = read_scene(&session).to_json();
    match &options.output {
        Some(path) => std::fs::write(path, json).map_err(|e| format!("{path}: {e}")),
        None => {
            print!("{json}");
            Ok(())
        }
    }
}

/// Handles `--dump-scene`, returning the process exit code; `None` when not requested.
pub fn run_from_args(args: &[String]) -> Option<i32> {
    args.iter().any(|a| a == "--dump-scene").then(|| match dump(args) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("digdug: {message}");
            64
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_separate_dirt_edges_open_space_and_lettering() {
        assert_eq!(Cell::classify(10, 0x7F), Cell::Dirt);
        assert_eq!(Cell::classify(10, 0x03), Cell::Edge(3));
        assert_eq!(Cell::classify(10, 0x8B), Cell::Edge(0x0B));
        assert_eq!(Cell::classify(10, 0x0C), Cell::Open);
        assert_eq!(Cell::classify(12, 0x29), Cell::Text(0x29));
        assert_eq!(Cell::classify(3, 0x8D), Cell::Surface);
        assert_eq!(Cell::classify(1, 0x7F), Cell::Hud);
        assert_eq!(Cell::classify(35, 0x0C), Cell::Hud);
    }

    #[test]
    fn neutral_latch_is_not_reported_as_up() {
        assert_eq!(facing(0x36), Some("left"));
        assert_eq!(facing(0x80), Some("up"));
        assert_eq!(facing(0x08), None);
    }

    #[test]
    fn scripts_reject_malformed_lines() {
        assert_eq!(parse_script("# note\n40 6 # coin\n\n00 14").unwrap(), [(0x40, 6), (0, 14)]);
        for bad in ["40", "zz 3", "40 0", "100 1"] {
            assert!(parse_script(bad).is_err(), "{bad}");
        }
    }

    fn round_one(frames: u64) -> Scene {
        let roms = DigDugRoms::load_from_extracted_dir(Path::new("roms/extracted"))
            .expect("install your own Dig Dug Rev 2 ROMs in roms/extracted");
        let mut session = Session::new(roms);
        // Coin, start, walk in, then: right 45, wait, pump 20, wait, down 45.
        let script = parse_script("00 5\n40 6\n00 14\n20 6\n00 497\n02 45\n00 5\n10 20\n00 15\n04 45").unwrap();
        play(&mut session, &script, frames);
        read_scene(&session)
    }

    fn row(scene: &Scene, r: usize) -> String {
        scene.cells[r].iter().map(|c| c.symbol()).collect()
    }

    #[test]
    #[ignore = "requires user-supplied Dig Dug Rev 2 ROMs; run with --include-ignored"]
    fn round_one_start_matches_captured_memory() {
        let scene = round_one(720);
        assert!(scene.in_game && !scene.attract_demo);
        assert_eq!((scene.active_player, scene.round, scene.lives[0]), (1, 1, 2));

        let player = scene.player.as_ref().unwrap();
        assert_eq!((player.x, player.y, player.facing), (97, 144, Some("right")));
        let body = player.sprite.as_ref().unwrap();
        assert_eq!((body.slot, body.x, body.y), (17, 97, 144));

        let enemies: Vec<_> = scene.enemies.iter().map(|e| (e.slot, e.kind, e.state, e.x, e.y)).collect();
        assert_eq!(enemies, [
            (0, "pooka", "walking", 17, 64), (1, "pooka", "walking", 177, 64),
            (2, "pooka", "walking", 145, 224), (5, "fygar", "walking", 49, 192),
        ]);
        let rocks: Vec<_> = scene.rocks.iter().map(|r| (r.slot, r.state, r.x, r.y)).collect();
        assert_eq!(rocks, [(1, "resting", 65, 80), (2, "resting", 161, 176), (3, "resting", 49, 208)]);
        // Bodies drawn by the hardware agree with the actor positions while standing.
        for (sprite, x, y) in scene.enemies.iter().map(|e| (&e.sprite, e.x, e.y))
            .chain(scene.rocks.iter().map(|r| (&r.sprite, r.x, r.y))) {
            let sprite = sprite.as_ref().unwrap();
            assert_eq!((sprite.x, sprite.y), (x, y), "{sprite:?}");
        }

        assert_eq!(row(&scene, 3), "S".repeat(28));
        assert_eq!(row(&scene, 8), "##++########++####++++++++##");
        assert_eq!(row(&scene, 18), "##########++..++############");
        assert_eq!(scene.cells[8][2], Cell::Edge(1));
        assert_eq!(row(&scene, 21), "#".repeat(28));

        let layers: Vec<_> = scene.rows.iter().map(|r| r.layer).collect();
        assert_eq!((layers[4], layers[5], layers[11], layers[12]), (None, Some(1), Some(1), Some(2)));
        assert_eq!((layers[19], layers[20], layers[27], layers[28]), (Some(2), Some(3), Some(3), Some(4)));
        assert_eq!((layers[33], layers[34]), (Some(4), None));
        for pair in [5, 12, 20, 28].windows(2) {
            assert_ne!(scene.rows[pair[0]].base, scene.rows[pair[1]].base);
        }
    }

    #[test]
    #[ignore = "requires user-supplied Dig Dug Rev 2 ROMs; run with --include-ignored"]
    fn digging_moves_the_player_and_opens_the_tile_map() {
        let scene = round_one(843);
        let player = scene.player.as_ref().unwrap();
        assert_eq!((player.x, player.y, player.facing), (113, 156, Some("down")));
        assert!(player.digging);
        assert_eq!(player.sprite.as_ref().unwrap().slot, 17);
        assert_eq!(row(&scene, 20), "##############++############");
        assert_eq!(scene.cells[19][14], Cell::Open);
    }
}
