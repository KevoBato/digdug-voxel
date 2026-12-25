//! The screen that asks for `digdug.zip`, in the style of the in-game menu.
//!
//! It is shown before there are any ROMs, so everything in it is our own:
//! the voxel figures, a made-up field and the program's built-in letters.
use crate::menu;
use crate::modes::{paint_overlays, ModeRenderer, Motion, Overlay, ViewMode, VoxelCamera};
use crate::png::{decode, Image};
use crate::scene::{synthetic_scene, Cell, Scene, SpriteImage, H, PLAYER_SPRITE, W};
use crate::video::glyph_5x7;

/// Size of the picture `draw` makes.
pub const WIDTH: usize = 960;
pub const HEIGHT: usize = 720;

const RED: u32 = 0xFF0000;
const YELLOW: u32 = 0xFFDE00;
const WHITE: u32 = 0xDEDEDE;
const BLUE: u32 = 0x47B8FF;
const GREY: u32 = 0x909090;

/// Letters are 8 by 8, drawn 3 times as big; the panel holds 34 across.
const K: i32 = 3;
const LETTER: i32 = 8 * K;
const COLS: usize = 34;
const PANEL: (i32, i32, i32, i32) = ((WIDTH as i32 - COLS as i32 * LETTER) / 2, 396, COLS as i32 * LETTER, 300);
const LINES: [(&str, i32); 2] = [("CHOOSE DIGDUG.ZIP", 576), ("QUIT", 618)];
/// The first line where there is no way to choose a file.
const LOOK_AGAIN: &str = "LOOK AGAIN";
/// Lines of message there is room for.
const MESSAGE_LINES: usize = 4;

/// The logo without its characters, who are running about below it.
const LOGO: &[u8] = include_bytes!("logo.png");
const LOGO_TOP: usize = 8;

/// How far the characters run each way, in arcade pixels.
const RUN: u32 = 56;
const TUNNEL_Y: i32 = 122;
/// How far the camera swings to see their faces, in radians.
const SWING: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    ChooseZip,
    Quit,
}

pub struct SetupScreen {
    row: usize,
    /// The first line's text.
    choose: &'static str,
    heading: String,
    message: String,
    ticks: u32,
    scene: Scene,
    renderer: ModeRenderer,
    /// Stands in for the arcade picture, which there isn't one of.
    blank: Vec<u32>,
    logo: Option<Image>,
}

impl Default for SetupScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl SetupScreen {
    pub fn new() -> Self {
        let mut scene = synthetic_scene();
        scene.sprites.clear();
        scene.sprite_layer.fill(0);
        for y in TUNNEL_Y as usize..TUNNEL_Y as usize + 16 {
            scene.cells[y * W + 32..y * W + 192].fill(Cell::Tunnel);
        }
        // With no player to follow, the camera stays on the middle.
        scene.player = None;
        let mut renderer = ModeRenderer::new(ViewMode::Voxel);
        renderer.voxel_camera = VoxelCamera::Follow;
        renderer.show_hud = false;
        renderer.set_zoom(1.15);
        renderer.set_output_size(WIDTH, HEIGHT);
        let mut screen = Self {
            row: 0,
            choose: LINES[0].0,
            heading: "DIG DUG NEEDS YOUR ROMS".into(),
            message: "Choose your digdug.zip to begin. It is the MAME set, Rev 2. You only need to do this once.".into(),
            ticks: 0,
            scene,
            renderer,
            blank: vec![0; W * H],
            logo: decode(LOGO).ok().filter(|l| l.w <= WIDTH && l.h + LOGO_TOP <= HEIGHT),
        };
        screen.pose();
        screen
    }

    /// For where the player can't choose a file but can put one in place:
    /// `message` says where, and the first line is to look for it again.
    pub fn look_again(message: &str) -> Self {
        Self { choose: LOOK_AGAIN, message: message.into(), ..Self::new() }
    }

    /// Says that looking again found nothing. The message stays.
    pub fn not_found(&mut self) {
        self.heading = "NO DIGDUG.ZIP THERE YET".into();
        self.row = 0;
    }

    /// Says why the chosen file is no good.
    pub fn refuse(&mut self, why: &str) {
        self.heading = "THAT FILE DIDN'T WORK".into();
        self.message = why.into();
        self.row = 0;
    }

    /// Handles menu presses (`menu::UP` and so on).
    pub fn press(&mut self, pressed: u32) -> Option<Choice> {
        if pressed & (menu::UP | menu::DOWN) != 0 {
            self.row = 1 - self.row;
        }
        if pressed & menu::ESCAPE != 0 {
            return Some(Choice::Quit);
        }
        (pressed & menu::CHOOSE != 0).then(|| self.chosen())
    }

    /// Picks the line under the mouse, and chooses it on a click.
    pub fn point(&mut self, (x, y): (i32, i32), clicked: bool) -> Option<Choice> {
        let (left, _, width, _) = PANEL;
        let row = LINES.iter().position(|l| (l.1 - 9..l.1 + LETTER + 9).contains(&y))?;
        if !(left..left + width).contains(&x) {
            return None;
        }
        self.row = row;
        clicked.then(|| self.chosen())
    }

    fn chosen(&self) -> Choice {
        if self.row == 0 { Choice::ChooseZip } else { Choice::Quit }
    }

    /// Puts the characters where they are this tick: Dig Dug runs from
    /// Pooka and Fygar, then turns and chases them back.
    fn pose(&mut self) {
        let t = self.ticks % (RUN * 2);
        let right = t < RUN;
        let run = if right { t } else { RUN * 2 - t } as i32;
        let step = (self.ticks / 8 % 2) as u8;
        let sprite = |slot, code, x, y, rgb: u32| SpriteImage {
            slot, code, x, y, w: 16, h: 16, flip_x: !right, pixels: vec![0xFF00_0000 | rgb; 256],
        };
        let x = 100 + run;
        self.scene.sprites = vec![
            sprite(PLAYER_SPRITE, 0x06, x, TUNNEL_Y, WHITE),
            sprite(50, 0x20 + step, x - 32, TUNNEL_Y, RED),
            sprite(51, 0x24 + step, x - 56, TUNNEL_Y, RED),
            sprite(30, 0x1E, 192, 100, 0x974700),
        ];
        let swing = if right { -SWING } else { SWING };
        self.renderer.orbit_yaw += (swing - self.renderer.orbit_yaw) * 0.04;
    }

    /// Moves on by a 60th of a second and draws into `out`, `WIDTH` by
    /// `HEIGHT`. `pad` is the name of the controller, if there is one.
    pub fn draw(&mut self, pad: Option<&str>, out: &mut [u32]) {
        let before = Motion::of(&self.scene);
        self.ticks = self.ticks.wrapping_add(1);
        self.pose();
        self.renderer.render_between(&self.scene, Some(&before), 1.0, 1.0 / 60.0, &self.blank, out);
        if let Some(logo) = &self.logo {
            stamp(logo, (WIDTH - logo.w) / 2, LOGO_TOP, out);
        }
        paint_overlays(&self.overlays(pad), out, WIDTH, HEIGHT, &[]);
    }

    fn overlays(&self, pad: Option<&str>) -> Vec<Overlay> {
        let mut out = Vec::new();
        let (left, top, w, h) = PANEL;
        let middle = |t: &str, k: i32| (WIDTH as i32 - t.chars().count() as i32 * 8 * k) / 2;
        out.push(Overlay::Fill { x: left - 3, y: top - 3, w: w + 6, h: h + 6, rgb: BLUE });
        out.push(Overlay::Fill { x: left, y: top, w, h, rgb: 0x080810 });
        text(&mut out, &self.heading, middle(&self.heading, K), top + 18, K, YELLOW);
        for (i, line) in wrap(&self.message).iter().enumerate() {
            text(&mut out, line, left + LETTER, top + 54 + i as i32 * 29, K, WHITE);
        }
        for (i, (line, y)) in LINES.iter().enumerate() {
            let chosen = i == self.row;
            if chosen {
                text(&mut out, ">", left + LETTER, *y, K, RED);
            }
            let line = if i == 0 { self.choose } else { line };
            text(&mut out, line, left + 3 * LETTER, *y, K, if chosen { YELLOW } else { WHITE });
        }
        let help = if pad.is_some() { "D-PAD  A CHOOSE" } else { "CLICK, OR ARROWS AND ENTER" };
        text(&mut out, help, middle(help, 2), top + h - 28, 2, GREY);
        out
    }
}

/// Lays a picture over `out`, which is `WIDTH` across, by its transparency.
fn stamp(image: &Image, left: usize, top: usize, out: &mut [u32]) {
    for (y, row) in image.px.chunks_exact(image.w).enumerate() {
        let start = (top + y) * WIDTH + left;
        for (under, p) in out[start..start + image.w].iter_mut().zip(row) {
            let a = p >> 24;
            let mix = |shift: u32| ((p >> shift & 255) * a + (*under >> shift & 255) * (255 - a) + 127) / 255;
            *under = mix(16) << 16 | mix(8) << 8 | mix(0);
        }
    }
}

/// Splits a message into lines that fit the panel. Too long, it ends in dots.
fn wrap(message: &str) -> Vec<String> {
    let fits = COLS - 2;
    let mut lines = vec![String::new()];
    for word in message.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        while !word.is_empty() {
            let last = lines.last_mut().unwrap();
            let used = last.chars().count();
            let gap = usize::from(used > 0);
            if used + gap + word.len() <= fits {
                last.extend([' '].iter().take(gap));
                last.extend(word.drain(..));
            } else if used > 0 {
                lines.push(String::new());
            } else {
                last.extend(word.drain(..fits));
            }
        }
    }
    if lines.len() > MESSAGE_LINES {
        lines.truncate(MESSAGE_LINES);
        let last = lines.last_mut().unwrap();
        *last = last.chars().take(fits - 3).chain("...".chars()).collect();
    }
    lines
}

/// A built-in letter with strokes two dots wide, 7 by 7. The ones that turn
/// into something else when thickened are drawn afresh.
fn thick(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        'G' => [0x3C, 0x60, 0x60, 0x6E, 0x66, 0x66, 0x3E],
        'M' => [0x63, 0x77, 0x7F, 0x6B, 0x63, 0x63, 0x63],
        'N' => [0x63, 0x73, 0x7B, 0x6F, 0x67, 0x63, 0x63],
        'W' => [0x63, 0x63, 0x63, 0x6B, 0x7F, 0x77, 0x63],
        '\'' => [0x18, 0x18, 0x30, 0, 0, 0, 0],
        c => glyph_5x7(c).map(|b| b << 2 | b << 1),
    }
}

/// Draws text in thickened built-in letters, `k` pixels to a dot.
fn text(out: &mut Vec<Overlay>, t: &str, x: i32, y: i32, k: i32, rgb: u32) {
    for (i, c) in t.chars().enumerate() {
        for (row, bits) in thick(c).into_iter().enumerate() {
            let mut col = 0;
            while col < 7 {
                let start = col;
                while col < 7 && bits & (0x40 >> col) != 0 {
                    col += 1;
                }
                if col > start {
                    let (x, y) = (x + (i as i32 * 8 + 1 + start) * k, y + row as i32 * k);
                    out.push(Overlay::Fill { x, y, w: (col - start) * k, h: k, rgb });
                }
                col += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_draws_without_roms_and_the_characters_move() {
        let mut s = SetupScreen::new();
        let (mut a, mut b) = (vec![0; WIDTH * HEIGHT], vec![0; WIDTH * HEIGHT]);
        s.draw(None, &mut a);
        for _ in 0..20 {
            s.draw(Some("XBOX"), &mut b);
        }
        assert!(a.contains(&RED) && a.contains(&YELLOW));
        assert_ne!(a[..WIDTH * 380], b[..WIDTH * 380]);
    }

    #[test]
    fn the_logo_fits_above_the_panel() {
        let logo = SetupScreen::new().logo.expect("logo.png can be read");
        assert!(LOGO_TOP + logo.h < PANEL.1 as usize && logo.w < WIDTH);
        let mut out = vec![0x204060; WIDTH * HEIGHT];
        stamp(&logo, 0, 0, &mut out);
        assert_eq!(out[logo.w], 0x204060);
        assert!(out.contains(&0x204060) && out.iter().any(|p| *p != 0x204060));
    }

    #[test]
    fn keys_and_mouse_reach_both_lines() {
        let mut s = SetupScreen::new();
        assert_eq!(s.press(menu::CHOOSE), Some(Choice::ChooseZip));
        assert_eq!(s.press(menu::DOWN), None);
        assert_eq!(s.press(menu::CHOOSE), Some(Choice::Quit));
        assert_eq!(s.press(menu::ESCAPE), Some(Choice::Quit));
        let x = WIDTH as i32 / 2;
        assert_eq!(s.point((x, LINES[0].1 + 5), false), None);
        assert_eq!(s.press(menu::CHOOSE), Some(Choice::ChooseZip));
        assert_eq!(s.point((x, LINES[1].1 + 5), true), Some(Choice::Quit));
        assert_eq!(s.point((x, 100), true), None);
        assert_eq!(s.point((5, LINES[0].1 + 5), true), None);
    }

    #[test]
    fn any_message_fits_the_panel() {
        let long = format!("Could not save {}: {}", "x".repeat(90), "disk full ".repeat(40));
        for m in ["", "This is not a zip file.", long.as_str()] {
            let lines = wrap(m);
            assert!(lines.len() <= MESSAGE_LINES);
            assert!(lines.iter().all(|l| l.chars().count() <= COLS - 2), "{lines:?}");
        }
        assert!(54 + MESSAGE_LINES as i32 * 29 <= LINES[0].1 - PANEL.1);
        assert_eq!(wrap(&SetupScreen::new().message).join(" "), SetupScreen::new().message);
    }
}
