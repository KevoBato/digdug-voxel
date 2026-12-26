//! Settings the in-game menu changes, kept in `digdug-settings.txt` beside
//! the game (on Linux, in the user's data folder) as plain `name = value` lines.
use std::path::{Path, PathBuf};

use crate::frame_clock::FrameCap;
use crate::hardware::DigDugMachine;
use crate::modes::{ModeRenderer, ViewMode, VoxelCamera, Zoom, MAX_CURVE};

pub const FILE: &str = "digdug-settings.txt";

/// Where settings are kept unless `--settings` says otherwise.
pub fn default_file() -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        let folder = crate::linux::data_dir();
        // If this fails, saving says why.
        let _ = std::fs::create_dir_all(&folder);
        folder.join(FILE)
    }
    #[cfg(not(target_os = "linux"))]
    PathBuf::from(FILE)
}

/// Frame rates the menu offers; 0 is unlimited.
pub const FRAME_RATES: [u32; 7] = [0, 60, 90, 120, 144, 165, 240];
/// Lives and difficulties the cabinet's switches offer, easiest first, with
/// their switch values.
pub const LIVES: [(u8, u8); 4] = [(1, 0x00), (2, 0x40), (3, 0x80), (5, 0xC0)];
pub const DIFFICULTIES: [(&str, u8); 4] = [("EASY", 0), ("MEDIUM", 2), ("HARD", 1), ("HARDEST", 3)];
pub const MAX_VOLUME: u32 = 10;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub view: ViewMode,
    pub camera: VoxelCamera,
    pub follow_zoom: f32,
    pub chase_zoom: f32,
    pub figures: bool,
    /// Finer dirt and rocks, soft shadows and glow in the 3D views.
    pub detail: bool,
    /// How much the 3D world curves away, 0 for flat.
    pub curve: u32,
    pub map: bool,
    /// The third-person camera turns to stay behind Dig Dug.
    pub turn_controls: bool,
    pub fullscreen: bool,
    /// Frames per second, 0 for unlimited.
    pub fps: u32,
    pub show_fps: bool,
    pub volume: u32,
    /// Places in `LIVES` and `DIFFICULTIES`.
    pub lives: usize,
    pub difficulty: usize,
    /// How far the stick must move, in hundredths.
    pub dead_zone: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            view: ViewMode::Classic,
            camera: VoxelCamera::Overview,
            follow_zoom: 1.0,
            chase_zoom: 1.0,
            figures: true,
            detail: true,
            curve: MAX_CURVE,
            map: true,
            turn_controls: false,
            fullscreen: false,
            fps: 0,
            show_fps: false,
            volume: MAX_VOLUME,
            lives: 2,
            difficulty: 0,
            dead_zone: 35,
        }
    }
}

fn view_name(v: ViewMode) -> &'static str {
    match v {
        ViewMode::Classic => "classic",
        ViewMode::Widescreen => "wide",
        ViewMode::Voxel => "voxel",
        ViewMode::FirstPerson => "fp",
        ViewMode::ThirdPerson => "third-person",
    }
}

impl Settings {
    /// Reads settings; anything missing or unreadable keeps its default.
    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else { continue };
            let (name, value) = (name.trim(), value.trim());
            let on = |old: bool| match value {
                "on" => true,
                "off" => false,
                _ => old,
            };
            let number = |old: u32, most: u32| value.parse().map_or(old, |n: u32| n.min(most));
            let zoom = |old: f32| match value.parse::<f32>() {
                Ok(n) if n.is_finite() => n.clamp(Zoom::MIN, Zoom::MAX),
                _ => old,
            };
            match name {
                "view" => s.view = ViewMode::parse(value).unwrap_or(s.view),
                "camera" => {
                    s.camera = if value == "follow" { VoxelCamera::Follow } else { VoxelCamera::Overview }
                }
                "follow_zoom" => s.follow_zoom = zoom(s.follow_zoom),
                "chase_zoom" => s.chase_zoom = zoom(s.chase_zoom),
                "figures" => s.figures = on(s.figures),
                "detail" => s.detail = on(s.detail),
                "v_curve" => s.curve = number(s.curve, MAX_CURVE),
                "map" => s.map = on(s.map),
                // Files from before the fixed camera say `turn_controls`,
                // which is left out so that they start with it.
                "camera_behind" => s.turn_controls = on(s.turn_controls),
                "fullscreen" => s.fullscreen = on(s.fullscreen),
                "fps" => s.fps = number(s.fps, 1000),
                "show_fps" => s.show_fps = on(s.show_fps),
                "volume" => s.volume = number(s.volume, MAX_VOLUME),
                "lives" => s.lives = LIVES.iter().position(|l| l.0.to_string() == value).unwrap_or(s.lives),
                "difficulty" => {
                    let at = DIFFICULTIES.iter().position(|d| d.0.eq_ignore_ascii_case(value));
                    s.difficulty = at.unwrap_or(s.difficulty);
                }
                "dead_zone" => s.dead_zone = number(s.dead_zone, 90).max(5),
                _ => {}
            }
        }
        s
    }

    pub fn to_text(&self) -> String {
        let on = |b: bool| if b { "on" } else { "off" };
        let camera = if self.camera == VoxelCamera::Follow { "follow" } else { "overview" };
        [
            ("view", view_name(self.view).to_string()),
            ("camera", camera.into()),
            ("follow_zoom", format!("{:.2}", self.follow_zoom)),
            ("chase_zoom", format!("{:.2}", self.chase_zoom)),
            ("figures", on(self.figures).into()),
            ("detail", on(self.detail).into()),
            ("v_curve", self.curve.to_string()),
            ("map", on(self.map).into()),
            ("camera_behind", on(self.turn_controls).into()),
            ("fullscreen", on(self.fullscreen).into()),
            ("fps", self.fps.to_string()),
            ("show_fps", on(self.show_fps).into()),
            ("volume", self.volume.to_string()),
            ("lives", LIVES[self.lives].0.to_string()),
            ("difficulty", DIFFICULTIES[self.difficulty].0.to_lowercase()),
            ("dead_zone", self.dead_zone.to_string()),
        ]
        .iter()
        .map(|(name, value)| format!("{name} = {value}\n"))
        .collect()
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).map_or_else(|_| Self::default(), |t| Self::parse(&t))
    }

    pub fn save(&self, path: &Path) {
        if let Err(e) = std::fs::write(path, self.to_text()) {
            eprintln!("digdug: could not save settings to {}: {e}", path.display());
        }
    }

    pub fn apply(&self, r: &mut ModeRenderer) {
        r.mode = self.view;
        r.fullscreen = self.fullscreen;
        r.voxel_camera = self.camera;
        r.voxel_figures = self.figures;
        r.detailed = self.detail;
        r.curve = self.curve;
        r.show_map = self.map;
        r.relative_controls = self.turn_controls;
        r.aim_zoom(self.follow_zoom, self.chase_zoom);
    }

    /// Zooms the current view, which may also change its camera.
    pub fn zoom_by(&mut self, factor: f32, r: &mut ModeRenderer) {
        self.apply(r);
        r.zoom_by(factor);
        (self.follow_zoom, self.chase_zoom) = r.zoom_aims();
        self.camera = r.voxel_camera;
    }

    /// The zoom of the current view, if it has one.
    pub fn zoom(&self) -> Option<f32> {
        match (self.view, self.camera) {
            (ViewMode::ThirdPerson, _) => Some(self.chase_zoom),
            (ViewMode::Voxel, VoxelCamera::Follow) => Some(self.follow_zoom),
            _ => None,
        }
    }

    pub fn frame_cap(&self) -> FrameCap {
        if self.fps == 0 { FrameCap::Unlimited } else { FrameCap::Fps(f64::from(self.fps)) }
    }

    /// The cabinet's switches with these lives and difficulty.
    pub fn switches(&self, [a, b]: [u8; 2]) -> [u8; 2] {
        [a & 0x3F | LIVES[self.lives].1, b & !0x03 | DIFFICULTIES[self.difficulty].1]
    }
}

/// True while someone is playing, rather than the title or its demo.
pub fn playing(machine: &DigDugMachine) -> bool {
    machine.bus.shared_ram[0x400] & 0x40 != 0
}

/// Sets the cabinet's switches as chosen. The game reads them only when it
/// powers up, so it restarts if they changed or a game must end.
pub fn set_switches(machine: &mut DigDugMachine, settings: &Settings, restart: bool) {
    let switches = settings.switches(machine.bus.dip_switches);
    if restart || switches != machine.bus.dip_switches {
        machine.bus.dip_switches = switches;
        machine.warm_reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_saving_and_loading() {
        let s = Settings {
            view: ViewMode::ThirdPerson,
            camera: VoxelCamera::Follow,
            chase_zoom: 2.25,
            figures: false,
            detail: false,
            curve: 2,
            fps: 144,
            volume: 3,
            lives: 3,
            difficulty: 2,
            dead_zone: 20,
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn older_files_start_with_the_fixed_camera() {
        assert!(!Settings::parse("turn_controls = on").turn_controls);
        assert!(Settings::parse("camera_behind = on").turn_controls);
    }

    #[test]
    fn nonsense_in_the_file_is_ignored() {
        let s = Settings::parse("volume = 99\nlives = 7\nview = upside-down\nchase_zoom = NaN\n???\nfps = -3");
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn default_switches_are_the_cabinets_own() {
        assert_eq!(Settings::default().switches([0x99, 0x24]), [0x99, 0x24]);
        let s = Settings { lives: 3, difficulty: 3, ..Settings::default() };
        assert_eq!(s.switches([0x99, 0x24]), [0xD9, 0x27]);
    }
}
