//! The game for a phone: one step per screen refresh, driven by the app that
//! owns the screen, touches, controller and speaker (`ios/` for iPhones).
//! Everything is drawn by the graphics card.
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::audio::{NamcoWsgAudio, Synth};
use crate::display::{DisplayOptions, WidePresenter};
use crate::frame_clock::{FpsMeter, MAX_CATCH_UP, TICK_HZ};
use crate::gpu::Gpu;
use crate::hardware::{DigDugMachine, INPUT_DOWN, INPUT_FIRE, INPUT_LEFT, INPUT_RIGHT, INPUT_UP};
use crate::hd3d::{refresh_scene, Hd3d};
use crate::high_scores::{self, HighScores};
use crate::menu::{self, Action, Menu, Presses, Starter};
use crate::modes::{counter_overlays, ModeRenderer, Motion, Overlay, RelativeControls, ViewMode, VoxelCamera};
use crate::pad::{self, PadState};
use crate::rom::DigDugRoms;
use crate::scene::Scene;
use crate::settings::{self, playing, set_switches, Settings};
use crate::texture_pack::TexturePack;
use crate::video::{render_arcade_frame, ARCADE_HEIGHT, ARCADE_WIDTH};

/// What the player is doing. Touch controls report as controller buttons
/// and a left stick, with no controller kind.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub pad: PadState,
    /// A tap, in screen pixels, for the open menu.
    pub tap: Option<(i32, i32)>,
    /// Pixels to keep the score and map out of: left, top, right, bottom.
    pub insets: [usize; 4],
}

/// Turns screen refreshes into game ticks. A 60 Hz screen's refreshes vary
/// by a hair, so near enough to a tick counts as exactly one; otherwise some
/// frames would run no tick and the next one two.
#[derive(Default)]
struct Pace {
    behind: f64,
    alpha: f32,
}

impl Pace {
    fn ticks(&mut self, dt: f64) -> u32 {
        const TICK: f64 = 1.0 / TICK_HZ;
        if (dt - TICK).abs() < 0.0015 {
            self.alpha = 1.0;
            return 1;
        }
        self.behind += dt.max(0.0);
        let due = (self.behind / TICK + 1e-6) as u32;
        self.behind = if due > MAX_CATCH_UP { 0.0 } else { (self.behind - f64::from(due) * TICK).max(0.0) };
        self.alpha = (self.behind / TICK) as f32;
        due.min(MAX_CATCH_UP)
    }
}

pub struct Game {
    machine: DigDugMachine,
    arcade: Box<[u32; ARCADE_WIDTH * ARCADE_HEIGHT]>,
    cabinet: WidePresenter,
    wide: WidePresenter,
    renderer: ModeRenderer,
    scene: Scene,
    hd3d: Option<Hd3d>,
    relative: RelativeControls,
    settings: Settings,
    saved: Settings,
    settings_file: PathBuf,
    high_scores: HighScores,
    menu: Menu,
    presses: Presses,
    starter: Option<Starter>,
    audio: NamcoWsgAudio,
    pace: Pace,
    meter: FpsMeter,
    counter: String,
    motion: Option<Motion>,
    pad: PadState,
    way: u32,
    /// Buttons that closed the menu must be let go before they reach the game.
    wait_for_release: bool,
    /// The 2D picture must be made again, for a screen of this size.
    stale: bool,
    size: (usize, usize),
    frame_dt: f32,
}

impl Game {
    /// Settings and high scores are kept in `folder`, where a `texture_pack` folder is also
    /// used if there is one.
    pub fn new(roms: DigDugRoms, folder: &Path) -> Self {
        let high_scores = HighScores::open(&folder.join(high_scores::FILE));
        let mut machine = DigDugMachine::with_high_scores(roms, high_scores.chip());
        let settings_file = folder.join(settings::FILE);
        let settings = Settings::load(&settings_file);
        set_switches(&mut machine, &settings, false);
        let pack = Some(folder.join("texture_pack")).filter(|p| p.is_dir());
        let options = DisplayOptions { texture_pack: pack.clone(), ..DisplayOptions::default() };
        let wide = WidePresenter::from_options(&options).unwrap_or_else(|e| {
            eprintln!("digdug: {e}");
            WidePresenter::new(false)
        });
        let hd3d = pack.and_then(|p| TexturePack::open(&p).ok()).map(Hd3d::new);
        let mut renderer = ModeRenderer::new(settings.view);
        renderer.set_max_size(7680, 7680);
        settings.apply(&mut renderer);
        let mut game = Self {
            machine,
            arcade: Box::new([0; ARCADE_WIDTH * ARCADE_HEIGHT]),
            cabinet: WidePresenter::new(false),
            wide,
            renderer,
            scene: Scene::new(),
            hd3d,
            relative: RelativeControls::default(),
            saved: settings.clone(),
            settings,
            settings_file,
            high_scores,
            menu: Menu::for_touch(),
            presses: Presses::default(),
            starter: None,
            audio: NamcoWsgAudio::new(),
            pace: Pace::default(),
            meter: FpsMeter::new(Instant::now()),
            counter: String::new(),
            motion: None,
            pad: PadState::default(),
            way: 0,
            wait_for_release: false,
            stale: true,
            size: (0, 0),
            frame_dt: 0.0,
        };
        game.render_arcade();
        refresh_scene(&mut game.scene, &game.machine, game.hd3d.as_mut());
        game
    }

    /// The sound, to be read on the speaker's own thread.
    pub fn synth(&self) -> Synth {
        self.audio.synth()
    }

    pub fn playing(&self) -> bool {
        playing(&self.machine)
    }

    pub fn menu_open(&self) -> bool {
        self.menu.is_open()
    }

    pub fn settings(&mut self) -> &mut Settings {
        &mut self.settings
    }

    /// Call when the app leaves the screen: opens the menu if a game is on,
    /// and saves the settings.
    pub fn pause(&mut self) {
        if self.playing() && !self.menu.is_open() {
            self.menu.open();
        }
        self.audio.set_volume(self.settings.volume, true);
        self.save();
    }

    fn save(&mut self) {
        if self.settings != self.saved {
            self.settings.save(&self.settings_file);
            self.saved = self.settings.clone();
        }
    }

    fn render_arcade(&mut self) {
        let bus = &self.machine.bus;
        render_arcade_frame(&bus.shared_ram, bus.video_latch, &bus.roms, &mut self.arcade);
        self.stale = true;
    }

    /// Runs the game for one frame shown `dt` seconds after the last, on a
    /// screen of `size` pixels.
    pub fn update(&mut self, input: &Input, dt: f32, size: (usize, usize)) {
        self.frame_dt = dt;
        self.stale |= size != self.size;
        self.size = size;
        let pad = input.pad;
        let last = std::mem::replace(&mut self.pad, pad);
        let pressed_now = |button: u32| pad.held(button) && !last.held(button);
        self.way = pad.direction(self.way, self.settings.dead_zone as f32 / 100.0);
        let before = self.settings.clone();
        let (was_open, in_game) = (self.menu.is_open(), self.playing());

        let mut held = match self.way {
            pad::UP => menu::UP,
            pad::DOWN => menu::DOWN,
            pad::LEFT => menu::LEFT,
            pad::RIGHT => menu::RIGHT,
            _ => 0,
        };
        for (button, bit) in [(pad::A, menu::CHOOSE), (pad::B, menu::BACK), (pad::BACK, menu::TOGGLE)] {
            if pad.held(button) {
                held |= bit;
            }
        }
        let mut pressed = self.presses.of(held, dt);
        if pressed_now(pad::START) && (was_open || in_game) {
            pressed |= menu::TOGGLE;
        } else if !was_open && !in_game && self.starter.is_none() && pressed_now(pad::START | pad::A) {
            // On the title the pump button starts a game too.
            set_switches(&mut self.machine, &self.settings, false);
            self.starter = Some(Starter::new(1));
        }
        // Pause if the controller is unplugged or its battery dies.
        if last.kind.is_some() && pad.kind.is_none() && in_game && !was_open {
            self.menu.open();
        }
        let mut action = self.menu.press(pressed, &mut self.settings, in_game);
        if let (Some(at), true, None) = (input.tap, was_open, action) {
            action = self.menu.tap(at, size, &mut self.settings, in_game);
        }
        if let Some(Action::NewGame(players)) = action {
            set_switches(&mut self.machine, &self.settings, in_game);
            self.motion = None;
            self.starter = Some(Starter::new(players));
        }
        if was_open && !self.menu.is_open() {
            self.wait_for_release = true;
            if !in_game && self.starter.is_none() {
                set_switches(&mut self.machine, &self.settings, false);
            }
            self.save();
        }
        if !was_open && !self.menu.is_open() {
            self.view_controls(&pad, pressed_now, dt);
        }
        self.audio.set_volume(self.settings.volume, self.menu.is_open());
        self.settings.apply(&mut self.renderer);
        self.renderer.insets = input.insets;
        if before.view != self.settings.view {
            // Entering a 3D view: start from the current tick, no easing.
            refresh_scene(&mut self.scene, &self.machine, self.hd3d.as_mut());
            self.motion = None;
            self.stale = true;
        }
        self.run_ticks(&pad, dt);
    }

    fn view_controls(&mut self, pad: &PadState, pressed_now: impl Fn(u32) -> bool, dt: f32) {
        let s = &mut self.settings;
        for (button, by) in [(pad::LB, -1), (pad::RB, 1)] {
            if pressed_now(button) {
                s.view = menu::next_view(s.view, by);
            }
        }
        if pressed_now(pad::R3) && s.view == ViewMode::Voxel {
            s.camera = match s.camera {
                VoxelCamera::Overview => VoxelCamera::Follow,
                VoxelCamera::Follow => VoxelCamera::Overview,
            };
        }
        if pressed_now(pad::Y) {
            s.map = !s.map;
        }
        let past_rest = |v: f32| if v.abs() > 0.3 { v } else { 0.0 };
        let dt = dt.min(0.1);
        let zoom = 4.4f32.powf(-dt * past_rest(pad.right.1));
        if zoom != 1.0 {
            s.zoom_by(zoom, &mut self.renderer);
        }
        if s.view == ViewMode::Voxel {
            self.renderer.orbit_yaw += 1.8 * dt * past_rest(pad.right.0);
        }
    }

    /// The cabinet's buttons for what the player is doing.
    fn buttons(&mut self, pad: &PadState) -> u8 {
        let ways = [pad::UP, pad::DOWN, pad::LEFT, pad::RIGHT].map(|side| self.way == side);
        let turns = self.renderer.mode.turns_with_player() && self.renderer.relative_controls;
        let mut buttons = match (turns, self.scene.player) {
            // Forward, back and turning.
            (true, Some(player)) => {
                let [up, down, left, right] = ways;
                self.relative.map(player.facing, up, down, left, right)
            }
            _ => match self.way {
                pad::UP => INPUT_UP,
                pad::DOWN => INPUT_DOWN,
                pad::LEFT => INPUT_LEFT,
                pad::RIGHT => INPUT_RIGHT,
                _ => 0,
            },
        };
        if pad.held(pad::A | pad::X | pad::RT) {
            buttons |= INPUT_FIRE;
        }
        if self.wait_for_release {
            self.wait_for_release = buttons != 0;
            return 0;
        }
        buttons
    }

    fn run_ticks(&mut self, pad: &PadState, dt: f32) {
        let buttons = self.buttons(pad);
        // The open menu pauses the game; its share of time is dropped.
        let due = self.pace.ticks(f64::from(dt));
        let ticks = if self.menu.is_open() { 0 } else { due };
        for _ in 0..ticks {
            self.machine.bus.buttons = buttons;
            if let Some(start) = self.starter.as_mut() {
                match start.step(self.machine.bus.namco_credit, playing(&self.machine)) {
                    Some(pressing) => self.machine.bus.buttons = pressing,
                    None => self.starter = None,
                }
            }
            if let Some(report) = self.machine.run_frame_or_restart() {
                let _ = std::fs::write(self.settings_file.with_file_name("crash.txt"), report);
                self.starter = None;
            }
            self.high_scores.keep(&self.machine.bus.earom);
            let bus = &self.machine.bus;
            self.audio.push_frame(&bus.sound_regs_tick0, &bus.sound_regs, &bus.roms.sound_wavetable);
            // The scene also says which way Dig Dug faces.
            if self.renderer.mode.is_3d() {
                self.motion = Some(Motion::of(&self.scene));
                refresh_scene(&mut self.scene, &self.machine, self.hd3d.as_mut());
            }
        }
        if ticks > 0 {
            self.render_arcade();
        }
        if self.meter.frame(ticks, Instant::now()) {
            self.counter = format!("{:.0} FPS", self.meter.fps);
        }
    }

    /// Draws the frame `update` prepared.
    pub fn draw(&mut self, gpu: &mut Gpu) {
        let (w, h) = self.size;
        if w == 0 || h == 0 {
            return;
        }
        match self.renderer.mode {
            mode if mode.is_3d() => {
                self.renderer.set_output_size(w, h);
                let alpha = if self.menu.is_open() { 1.0 } else { self.pace.alpha };
                let (terrain, plan) =
                    self.renderer.plan_for_gpu(&self.scene, self.motion.as_ref(), alpha, self.frame_dt);
                gpu.draw_3d(terrain, &plan, &self.arcade[..]);
            }
            _ if !self.stale => gpu.redraw_picture((w, h)),
            ViewMode::Classic => {
                let pw = w.min(h * ARCADE_WIDTH / ARCADE_HEIGHT).max(ARCADE_WIDTH);
                let ph = (pw * ARCADE_HEIGHT).div_ceil(ARCADE_WIDTH);
                let picture = self.cabinet.present(&self.machine, &self.arcade, pw, ph);
                gpu.draw_picture(picture, (pw, ph), (w, h));
            }
            _ => {
                let (pw, ph) = (w.max(ARCADE_WIDTH), h.max(ARCADE_HEIGHT));
                let picture = self.wide.present(&self.machine, &self.arcade, pw, ph);
                gpu.draw_picture(picture, (pw, ph), (w, h));
            }
        }
        self.stale = false;
        let overlays = self.overlays();
        if !overlays.is_empty() {
            gpu.draw_overlays(&overlays, (w, h));
        }
    }

    /// The menu and the frame-rate counter.
    fn overlays(&self) -> Vec<Overlay> {
        let (w, h) = self.size;
        let letters = &self.machine.bus.roms.chars_decoded;
        let mut list = self.menu.draw(&self.settings, self.pad.kind.map(|k| k.label()), letters, w, h);
        if self.settings.show_fps {
            let (x, y) = (w / 2 - 40, 8 + self.renderer.insets[1]);
            counter_overlays(&mut list, &self.counter, x, y, (h / 270).max(2), 0x60FF60);
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_scores_are_kept_and_untranslated_code_leaves_a_report() {
        let folder = std::env::temp_dir().join(format!("digdug-game-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut roms = crate::test_support::roms(&[]);
        roms.gfx4_playfield = vec![0; 0x1000];
        roms.chars_decoded = vec![[[0; 8]; 8]; 128];
        roms.bgtiles_decoded = vec![[[0; 8]; 8]; 256];
        roms.sprites_decoded = vec![[[0; 16]; 16]; 1024];
        let mut game = Game::new(roms, &folder);
        let play = |game: &mut Game| game.update(&Input::default(), 1.0 / 60.0, (640, 480));

        game.machine.bus.earom[..3].copy_from_slice(&[0x12, 0x34, 0x50]);
        let chip = game.machine.bus.earom;
        play(&mut game);
        assert!(!folder.join("crash.txt").exists());
        assert_eq!(HighScores::open(&folder.join(high_scores::FILE)).chip(), chip);

        game.machine.cpus[2].pc = 0x0FFF;
        game.machine.cpus[2].halted = false;
        game.machine.bus.sub_cpu_reset = false;
        play(&mut game);
        let report = std::fs::read_to_string(folder.join("crash.txt")).unwrap();
        assert!(report.contains("cpu2 $0FFF"));
        assert_eq!(game.machine.bus.earom, chip);
        play(&mut game);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_60_hz_screen_runs_one_tick_every_refresh() {
        let mut pace = Pace::default();
        for i in 0..1000 {
            let jitter = if i % 2 == 0 { 0.0009 } else { -0.0009 };
            assert_eq!(pace.ticks(1.0 / 60.0 + jitter), 1);
        }
    }

    #[test]
    fn other_screens_keep_the_games_speed() {
        for hz in [30.0, 48.0, 90.0, 120.0] {
            let mut pace = Pace::default();
            let ticks: u32 = (0..(hz * 10.0) as u32).map(|_| pace.ticks(1.0 / hz)).sum();
            assert!((599..=600).contains(&ticks), "{hz} Hz ran {ticks} ticks");
        }
        assert_eq!(Pace::default().ticks(5.0), MAX_CATCH_UP);
    }
}
