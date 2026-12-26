#[cfg(any(windows, target_os = "linux"))]
mod rom_prompt;

use std::path::Path;
use std::time::Instant;

use digdug_re::audio::NamcoWsgAudio;
use digdug_re::display::{monitor_size, set_fullscreen, show_scaled, DisplayOptions, WidePresenter, SCALE_MODE};
use digdug_re::frame_clock::{FpsMeter, FrameCap, FrameClock};
use digdug_re::gpu::Gpu;
use digdug_re::hardware::{
    DigDugMachine, INPUT_COIN, INPUT_DOWN, INPUT_FIRE, INPUT_RIGHT, INPUT_START1,
    INPUT_START2,
};
use digdug_re::hd3d::{refresh_scene, Hd3d};
use digdug_re::menu::{self, Action, Menu, Presses, Starter};
use digdug_re::modes::{
    MAX_CURVE,
    counter_overlays, draw_counter, is_upright, paint_overlays, ModeRenderer, Motion, Overlay, RelativeControls, ViewMode,
    VoxelCamera, VIEW3D_H, VIEW3D_W,
};
use digdug_re::pad::{self, PadState, Pads};
use digdug_re::rom::DigDugRoms;
use digdug_re::scene::Scene;
use digdug_re::settings::{self, playing, set_switches, Settings};
use digdug_re::texture_pack::TexturePack;
use digdug_re::video::{
    render_arcade_frame, render_workbench_window, save_png, ARCADE_HEIGHT, ARCADE_WIDTH,
    ARCADE_WINDOW_WIDTH, TELEMETRY_WINDOW_WIDTH, WINDOW_HEIGHT,
};
use minifb::{Key, KeyRepeat, Window, WindowOptions};

/// Colour of the frame-rate counter.
const COUNTER_RGB: u32 = 0x60FF60;

// `--3d-4k` lets the 3D views draw up to 3840x2160 with `--cpu` (they stop at
// 1920x1080 otherwise, since the CPU renderer is costly at 4K).
const KEY_HELP: &str =
    "[Esc] Menu  [F1] Classic  [F2] Widescreen  [F3] Voxel  [F4] First-person  [F5] Camera  [F6] Third-person  [Wheel or +/-] Zoom  [Q/E] Orbit  [M] Map  [V] Voxel characters  [N] Detailed dirt  [7] V-curve  [F10] FPS  [F11] Full screen";

/// Draws the open menu for a picture of the given size.
type MenuPainter<'a> = &'a dyn Fn(usize, usize) -> Vec<Overlay>;

fn window_title(renderer: &ModeRenderer) -> String {
    let extra = match renderer.mode {
        ViewMode::Voxel => format!(" ({:?} camera)", renderer.voxel_camera),
        ViewMode::ThirdPerson if renderer.relative_controls => " (camera behind, [T] to switch)".to_string(),
        ViewMode::ThirdPerson => " (fixed camera, [T] to switch)".to_string(),
        _ => String::new(),
    };
    format!(
        "Dig Dug  -  {}{}  -  [5] Coin  [1] Start  {}",
        renderer.mode.label(),
        extra,
        KEY_HELP
    )
}

/// Plays a short scripted game and saves a PNG of every view mode, so the
/// new modes can be checked with real ROMs without a window.
fn snapshot_modes(machine: &mut DigDugMachine, mut hd3d: Option<Hd3d>) {
    let mut arcade_fb = Box::new([0u32; ARCADE_WIDTH * ARCADE_HEIGHT]);
    let mut scene = Scene::new();
    let mut wide = WidePresenter::new(false);
    let (shot_w, shot_h) = (1280usize, 720usize);
    let mut out = vec![0u32; shot_w * shot_h];
    let dir = Path::new("screenshots");
    std::fs::create_dir_all(dir).expect("create screenshots folder");
    // Inputs follow the headless test: coin, start, then dig right and down.
    let shots = [520usize, 600, 660, 760];
    for f in 0..=*shots.last().unwrap() {
        machine.bus.buttons = match f {
            5..=10 => INPUT_COIN,
            25..=30 => INPUT_START1,
            535..=575 => INPUT_RIGHT,
            580..=600 => INPUT_FIRE,
            615..=700 => INPUT_DOWN,
            701..=720 => INPUT_FIRE,
            _ => 0,
        };
        machine.run_frame();
        if !shots.contains(&f) {
            continue;
        }
        render_arcade_frame(
            &machine.bus.shared_ram,
            machine.bus.video_latch,
            &machine.bus.roms,
            &mut arcade_fb,
        );
        scene.update(
            &machine.bus.shared_ram,
            machine.bus.video_latch,
            &machine.bus.roms,
        );
        if let Some(hd) = hd3d.as_mut() {
            hd.apply(
                &mut scene,
                &machine.bus.shared_ram,
                machine.bus.video_latch,
                &machine.bus.roms,
            );
        }
        let wide_frame = wide.present(machine, &arcade_fb, VIEW3D_W, VIEW3D_H);
        save_png(
            &dir.join(format!("frame{f}_widescreen.png")),
            wide_frame,
            VIEW3D_W,
            VIEW3D_H,
        )
        .expect("write screenshot");
        let (over, follow) = (VoxelCamera::Overview, VoxelCamera::Follow);
        let views: [(&str, ViewMode, VoxelCamera, f32); 7] = [
            ("classic", ViewMode::Classic, over, 1.0),
            ("voxel_overview", ViewMode::Voxel, over, 1.0),
            ("voxel_follow", ViewMode::Voxel, follow, 1.0),
            ("voxel_follow_far", ViewMode::Voxel, follow, 2.2),
            ("first_person", ViewMode::FirstPerson, over, 1.0),
            ("third_person", ViewMode::ThirdPerson, over, 1.0),
            ("third_person_far", ViewMode::ThirdPerson, over, 2.2),
        ];
        for (name, mode, cam, zoom) in views {
            for look in ["", "_detailed"] {
                if look != "" && !mode.is_3d() {
                    continue;
                }
                let mut r = ModeRenderer::new(mode);
                r.voxel_camera = cam;
                r.set_zoom(zoom);
                r.detailed = look == "_detailed";
                r.set_output_size(shot_w, shot_h);
                let (w, h) = r.render(&scene, &arcade_fb[..], &mut out);
                save_png(
                    &dir.join(format!("frame{f}_{name}{look}.png")),
                    &out[..w * h],
                    w,
                    h,
                )
                .expect("write screenshot");
            }
        }
        println!(
            "  frame {f}: in_game={} player={:?} sprites={}",
            scene.in_game,
            scene.player,
            scene.sprites.len()
        );
    }
    println!("Saved view-mode screenshots to {}", dir.display());
}

/// Opens the texture pack a second time for the 3D views, if one was chosen.
fn open_hd3d(display: &DisplayOptions) -> Option<Hd3d> {
    let folder = display.texture_pack.as_ref()?;
    match TexturePack::open(folder) {
        Ok(pack) => {
            let hd = Hd3d::new(pack);
            eprintln!("3D views use the texture pack at {}x", hd.scale());
            Some(hd)
        }
        Err(e) => {
            eprintln!("digdug: {e}");
            None
        }
    }
}

/// Starts the graphics card in `window`, unless `--cpu` asks not to. Without
/// a suitable driver the game draws on the processor instead.
fn open_gpu(window: &Window, args: &[String]) -> Option<Gpu> {
    if args.iter().any(|a| a == "--cpu") {
        println!("Drawing on the processor (--cpu)");
        return None;
    }
    match Gpu::new(window) {
        Ok(gpu) => {
            println!("Drawing on the graphics card: {}", gpu.name());
            Some(gpu)
        }
        Err(e) => {
            eprintln!("digdug: drawing on the processor, no graphics card: {e}");
            None
        }
    }
}

/// Shows a finished picture in the window.
fn show_picture(window: &mut Window, gpu: Option<&mut Gpu>, pixels: &[u32], w: usize, h: usize) {
    match gpu {
        Some(gpu) => {
            let size = window.get_size();
            // A minimized window has no size.
            if size.0 > 0 && size.1 > 0 {
                gpu.draw_picture(&pixels[..w * h], (w, h), size);
                gpu.present();
            }
            window.update();
        }
        None => show_scaled(window, pixels, w, h)
            .expect("Failed to update window framebuffer"),
    }
}

/// Draws the frame in the current view mode. The 3D views place the camera
/// and characters `alpha` of the way from the previous tick (`prev`). `fresh`
/// means a tick ran or the view changed since the last frame.
#[allow(clippy::too_many_arguments)]
fn show_frame(
    window: &mut Window,
    mut gpu: Option<&mut Gpu>,
    machine: &DigDugMachine,
    arcade_fb: &[u32; ARCADE_WIDTH * ARCADE_HEIGHT],
    window_fb: &mut [u32],
    wide: &mut WidePresenter,
    renderer: &mut ModeRenderer,
    scene: &Scene,
    mode_fb: &mut Vec<u32>,
    prev: Option<&Motion>,
    alpha: f32,
    frame_dt: f32,
    counter: Option<&str>,
    show_telemetry: bool,
    fresh: bool,
    menu: Option<MenuPainter>,
) {
    if let Some(gpu) = gpu.as_deref_mut().filter(|_| !fresh && !renderer.mode.is_3d()) {
        // The 2D views only change on game ticks: show the same one again.
        let size = window.get_size();
        if size.0 > 0 && size.1 > 0 {
            gpu.redraw_picture(size);
            gpu.present();
        }
        window.update();
        return;
    }
    let (win_w, win_h) = window.get_size();
    // On an upright screen the picture alone fills the width.
    let bare = renderer.fullscreen && is_upright(win_w, win_h) && !wide.has_pack();
    match renderer.mode {
        ViewMode::Classic => present(
            window,
            gpu,
            machine,
            arcade_fb,
            window_fb,
            bare.then_some(wide),
            show_telemetry,
            counter,
            menu,
        ),
        ViewMode::Widescreen => present(
            window,
            gpu,
            machine,
            arcade_fb,
            window_fb,
            Some(wide),
            false,
            counter,
            menu,
        ),
        ViewMode::Voxel | ViewMode::FirstPerson | ViewMode::ThirdPerson => {
            // Draw at the window's own size so 3D stays sharp.
            let (win_w, win_h) = window.get_size();
            renderer.set_output_size(win_w, win_h);
            let (fw, fh) = renderer.frame_size();
            let counter_at = |h: usize| (8, h.saturating_sub(h / 6), (h / 270).max(2));
            if let Some(gpu) = gpu.as_deref_mut().filter(|_| win_w > 0 && win_h > 0) {
                let (terrain, mut plan) = renderer.plan_for_gpu(scene, prev, alpha, frame_dt);
                if let Some(text) = counter {
                    let (x, y, k) = counter_at(fh);
                    counter_overlays(&mut plan.overlays, text, x, y, k, COUNTER_RGB);
                }
                if let Some(paint) = menu {
                    plan.overlays.extend(paint(fw, fh));
                }
                gpu.draw_3d(terrain, &plan, &arcade_fb[..]);
                gpu.present();
                window.update();
                return;
            }
            if gpu.is_some() {
                window.update();
                return;
            }
            if mode_fb.len() < fw * fh {
                mode_fb.resize(fw * fh, 0);
            }
            let (w, h) =
                renderer.render_between(scene, prev, alpha, frame_dt, &arcade_fb[..], mode_fb);
            if let Some(text) = counter {
                let (x, y, k) = counter_at(h);
                draw_counter(mode_fb, w, h, text, x, y, k, COUNTER_RGB);
            }
            if let Some(paint) = menu {
                paint_overlays(&paint(w, h), mode_fb, w, h, &[]);
            }
            show_picture(window, None, mode_fb, w, h);
        }
    }
}

/// Asks for the ROMs, where there is a way to; otherwise says what to do.
#[cfg(any(windows, target_os = "linux"))]
fn missing_roms(err: &str) -> DigDugRoms {
    eprintln!("\n[ERROR] {err}");
    // Must come before any window, so the game's own isn't rescaled.
    let screen = monitor_size();
    rom_prompt::ask(screen, err).unwrap_or_else(|| std::process::exit(1))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn missing_roms(err: &str) -> DigDugRoms {
    eprintln!(
        "\n[ERROR] {err}\n\nHow to fix:\n\
         • Place 'digdug.zip' (MAME Rev 2 ROM set) in the same folder as digdug, OR\n\
         • Extract the ROM files into 'roms/extracted/' next to digdug."
    );
    std::process::exit(1);
}

/// Shows the current frame in the widescreen view, or in the original cabinet window.
fn present(
    window: &mut Window,
    gpu: Option<&mut Gpu>,
    machine: &DigDugMachine,
    arcade_fb: &[u32; ARCADE_WIDTH * ARCADE_HEIGHT],
    window_fb: &mut [u32],
    wide: Option<&mut WidePresenter>,
    show_telemetry: bool,
    counter: Option<&str>,
    menu: Option<MenuPainter>,
) {
    if let Some(wide) = wide {
        // Follows resizing. A minimized window reports no size.
        let (w, h) = window.get_size();
        let (w, h) = (w.max(ARCADE_WIDTH), h.max(ARCADE_HEIGHT));
        let frame = wide.present(machine, arcade_fb, w, h);
        if counter.is_none() && menu.is_none() {
            return show_picture(window, gpu, frame, w, h);
        }
        let mut copy = frame.to_vec();
        if let Some(text) = counter {
            draw_counter(&mut copy, w, h, text, 8, 8, (h / 270).max(2), COUNTER_RGB);
        }
        if let Some(paint) = menu {
            paint_overlays(&paint(w, h), &mut copy, w, h, &[]);
        }
        show_picture(window, gpu, &copy, w, h);
    } else {
        let fb_w = render_workbench_window(machine, arcade_fb, window_fb, show_telemetry);
        if let Some(text) = counter {
            draw_counter(window_fb, fb_w, WINDOW_HEIGHT, text, 8, 40, 3, COUNTER_RGB);
        }
        if let Some(paint) = menu {
            paint_overlays(&paint(fb_w, WINDOW_HEIGHT), window_fb, fb_w, WINDOW_HEIGHT, &[]);
        }
        show_picture(window, gpu, window_fb, fb_w, WINDOW_HEIGHT);
    }
}

/// The menu keys held on the keyboard and controller.
fn menu_keys(window: &Window, pad: &PadState, way: u32) -> u32 {
    let mut held = 0;
    for (keys, bit) in [
        ([Key::Up, Key::W], menu::UP),
        ([Key::Down, Key::S], menu::DOWN),
        ([Key::Left, Key::A], menu::LEFT),
        ([Key::Right, Key::D], menu::RIGHT),
        ([Key::Enter, Key::Space], menu::CHOOSE),
        ([Key::Backspace, Key::Backspace], menu::BACK),
        ([Key::Escape, Key::Escape], menu::ESCAPE),
    ] {
        if keys.iter().any(|k| window.is_key_down(*k)) {
            held |= bit;
        }
    }
    for (button, bit) in [(pad::A, menu::CHOOSE), (pad::B, menu::BACK), (pad::BACK, menu::TOGGLE)] {
        if pad.held(button) {
            held |= bit;
        }
    }
    held | match way {
        pad::UP => menu::UP,
        pad::DOWN => menu::DOWN,
        pad::LEFT => menu::LEFT,
        pad::RIGHT => menu::RIGHT,
        _ => 0,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // The game takes no typed text, and minifb fails if an input method is
    // named here but isn't running.
    #[cfg(target_os = "linux")]
    std::env::set_var("XMODIFIERS", "@im=none");
    let tool = digdug_re::scene_dump::run_from_args(&args[1..]);
    if let Some(code) = tool.or_else(|| digdug_re::texture_pack::run_from_args(&args[1..])) {
        std::process::exit(code);
    }
    let mut display = DisplayOptions::parse(&args[1..]).unwrap_or_else(|message| {
        eprintln!("digdug: {message}");
        std::process::exit(64);
    });
    let rom_dir = Path::new("roms/extracted");

    let t0 = Instant::now();
    let initial_roms = match DigDugRoms::load_from_extracted_dir(rom_dir) {
        Ok(r) => r,
        Err(e) => missing_roms(&e),
    };
    println!("[0a] ROMs loaded in {:?}", t0.elapsed());

    let t1 = Instant::now();
    let mut machine = DigDugMachine::new(initial_roms);
    println!("[0b] Machine booted to title screen in {:?}", t1.elapsed());
    let mut arcade_fb = Box::new([0u32; ARCADE_WIDTH * ARCADE_HEIGHT]);
    let mut window_fb = vec![0u32; TELEMETRY_WINDOW_WIDTH * WINDOW_HEIGHT];
    let mut show_telemetry = false;

    if args.iter().any(|a| a == "--snapshot-modes") {
        snapshot_modes(&mut machine, open_hd3d(&display));
        return;
    }

    // Saved settings first; the command line wins over them.
    let settings_file = args.iter().position(|a| a == "--settings").and_then(|i| args.get(i + 1));
    let settings_file = settings_file.map_or_else(settings::default_file, |f| Path::new(f).to_path_buf());
    let settings_file = settings_file.as_path();
    let mut settings = Settings::load(settings_file);
    // --fullscreen or --window-size start in the widescreen view, as before.
    if display.widescreen() {
        settings.view = ViewMode::Widescreen;
    }
    if display.window_size.is_none() {
        display.fullscreen |= settings.fullscreen;
    }
    settings.fullscreen = display.fullscreen;
    settings.show_fps |= args.iter().any(|a| a == "--show-fps");
    settings.detail &= !args.iter().any(|a| a == "--plain-dirt");
    if settings.detail {
        // Ready before a 3D view first needs it.
        std::thread::spawn(digdug_re::detail::prepare);
    }
    let mut mode = settings.view;
    if let Some(i) = args.iter().position(|a| a == "--mode") {
        match args.get(i + 1).and_then(|m| ViewMode::parse(m)) {
            Some(m) => mode = m,
            None => {
                eprintln!("digdug: --mode needs classic, wide, voxel, fp or third-person");
                std::process::exit(64);
            }
        }
    }

    let frame_cap = FrameCap::parse(&args[1..]).unwrap_or_else(|message| {
        eprintln!("digdug: {message}");
        std::process::exit(64);
    });

    settings.view = mode;
    if args.iter().any(|a| a == "--fps") {
        settings.fps = match frame_cap {
            FrameCap::Unlimited => 0,
            FrameCap::Fps(fps) => fps.round() as u32,
        };
    }

    // Optional automated headless verification mode (`cargo run --release --bin digdug -- --headless-test`)
    if args.iter().any(|a| a == "--headless-test") {
        println!("Running Dig Dug headless verification...");
        // Simulate inserting a coin, starting a 1-Player game, waiting for opening fanfare,
        // and then digging and firing the harpoon during active Round 1 gameplay!
        let mut saw_harpoon = false;
        let mut active_wsg_tick0 = 0usize;
        let mut active_wsg_tick1 = 0usize;
        for f in 0..700 {
            machine.bus.buttons = match f {
                5..=10 => INPUT_COIN,
                25..=30 => INPUT_START1,
                535..=575 => INPUT_RIGHT,
                580..=600 => INPUT_FIRE,
                615..=655 => INPUT_DOWN,
                660..=680 => INPUT_FIRE,
                _ => 0,
            };
            machine.run_frame();
            let s = machine.snapshot();
            if s.harpoon_active {
                saw_harpoon = true;
            }
            if (machine.bus.sound_regs_tick0[0x15] & 0x0F) > 0
                || (machine.bus.sound_regs_tick0[0x1A] & 0x0F) > 0
                || (machine.bus.sound_regs_tick0[0x1F] & 0x0F) > 0
            {
                active_wsg_tick0 += 1;
            }
            if (machine.bus.sound_regs[0x15] & 0x0F) > 0
                || (machine.bus.sound_regs[0x1A] & 0x0F) > 0
                || (machine.bus.sound_regs[0x1F] & 0x0F) > 0
            {
                active_wsg_tick1 += 1;
            }
        }
        println!(
            "  Saw harpoon fire: {} | 120Hz WSG ticks active: ({}, {})",
            saw_harpoon, active_wsg_tick0, active_wsg_tick1
        );
        assert!(
            saw_harpoon,
            "Harpoon / pump must fire and extend during active gameplay!"
        );
        assert!(
            active_wsg_tick0 > 100 && active_wsg_tick1 > 100,
            "Both 120Hz sub-frame Sound CPU ticks must produce active Namco WSG audio!"
        );
        render_arcade_frame(
            &machine.bus.shared_ram,
            machine.bus.video_latch,
            &machine.bus.roms,
            &mut arcade_fb,
        );
        let fb_w = render_workbench_window(&machine, &arcade_fb, &mut window_fb, true);
        assert_eq!(fb_w, TELEMETRY_WINDOW_WIDTH);
        if args.iter().any(|a| a == "--update-screenshots") {
            let _ = std::fs::create_dir_all("docs");
            save_png(
                Path::new("docs/screenshot_inspector.png"),
                &window_fb,
                TELEMETRY_WINDOW_WIDTH,
                WINDOW_HEIGHT,
            )
            .expect("Failed to write docs/screenshot_inspector.png");
        }

        let fb_w_clean = render_workbench_window(&machine, &arcade_fb, &mut window_fb, false);
        assert_eq!(fb_w_clean, ARCADE_WINDOW_WIDTH);
        if args.iter().any(|a| a == "--update-screenshots") {
            save_png(
                Path::new("docs/screenshot_arcade.png"),
                &window_fb,
                ARCADE_WINDOW_WIDTH,
                WINDOW_HEIGHT,
            )
            .expect("Failed to write docs/screenshot_arcade.png");
        }

        let lit_arcade_pixels = arcade_fb.iter().filter(|&&px| px != 0).count();
        let snap = machine.snapshot();
        println!(
            "  Frame #{}: game_started={}, CPU0 PC=${:04X}, CPU1 PC=${:04X}, CPU2 PC=${:04X}",
            machine.frame_count,
            machine.bus.game_started,
            machine.cpus[0].pc,
            machine.cpus[1].pc,
            machine.cpus[2].pc
        );
        println!("  Subroutine calls: {}", machine.decomp.total_rust_calls,);
        println!(
            "  Call breakdown -> RST $08/$10: {}, harpoon_inflate_pop: {}, rock_physics: {}, ghost_dig_ai: {}, bcd_score_1up: {}, dirt_init: {}, hud_lives: {}, round_adv: {}, monster_spd: {}, wsg_snd: {}",
            machine.decomp.rst_table_calls,
            machine.decomp.harpoon_pump_calls,
            machine.decomp.rock_physics_calls,
            machine.decomp.ghost_dig_ai_calls,
            machine.decomp.bcd_score_calls,
            machine.decomp.dirt_init_calls,
            machine.decomp.hud_lives_calls,
            machine.decomp.round_advance_calls,
            machine.decomp.monster_speed_calls,
            machine.decomp.sound_engine_calls,
        );
        println!(
            "  Arcade CRT lit pixels: {} / {} (Active enemies: {}, Round: {}, Lives: {}, High Score: {})",
            lit_arcade_pixels,
            ARCADE_WIDTH * ARCADE_HEIGHT,
            snap.active_enemies,
            snap.p1_round,
            snap.p1_lives,
            snap.high_score
        );
        assert!(
            machine.bus.game_started,
            "Machine should have passed power-on self-test!"
        );
        assert!(
            lit_arcade_pixels > 1000,
            "Arcade CRT framebuffer should have rendered title/in-game graphics!"
        );
        assert!(
            machine.decomp.total_rust_calls > 100,
            "Subroutines should be actively executing!"
        );
        println!("Headless verification PASSED!");
        return;
    }

    // Widescreen modes draw at the window's own size instead of the 720x912 cabinet view.
    let monitor = monitor_size();
    let (window_w, window_h) = if display.fullscreen {
        monitor
    } else {
        display.window_size.unwrap_or(if mode == ViewMode::Classic {
            (ARCADE_WINDOW_WIDTH, WINDOW_HEIGHT)
        } else {
            (1280, 720)
        })
    };
    let mut wide = WidePresenter::from_options(&display).unwrap_or_else(|message| {
        eprintln!("digdug: {message}");
        std::process::exit(64);
    });
    let mut renderer = ModeRenderer::new(mode);
    settings.apply(&mut renderer);
    set_switches(&mut machine, &settings, false);
    let mut scene = Scene::new();
    let mut mode_fb = vec![0u32; VIEW3D_W * VIEW3D_H];
    let mut relative = RelativeControls::default();
    let mut hd3d = open_hd3d(&display);
    if args.iter().any(|a| a == "--3d-4k") {
        renderer.set_max_size(3840, 2160);
    }

    println!(
        "[1/3] ({:?}) Opening Arcade Window ({}x{})...",
        t0.elapsed(),
        window_w,
        window_h
    );

    #[cfg(windows)]
    let (target_x, target_y) = unsafe {
        use windows_sys::Win32::Foundation::{POINT, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect, SM_CXSCREEN,
            SM_CYSCREEN,
        };
        let fg_hwnd = GetForegroundWindow();
        let mut fg_rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if !fg_hwnd.is_null() {
            GetWindowRect(fg_hwnd, &mut fg_rect);
        }
        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);

        let (cx, cy) = if fg_rect.right > fg_rect.left && fg_rect.bottom > fg_rect.top {
            (
                (fg_rect.left + fg_rect.right) / 2,
                (fg_rect.top + fg_rect.bottom) / 2,
            )
        } else if cursor.x != 0 || cursor.y != 0 {
            (cursor.x, cursor.y)
        } else {
            (screen_w / 2, screen_h / 2)
        };
        (
            (cx - (window_w as i32) / 2).max(20),
            (cy - (window_h as i32) / 2).max(20),
        )
    };

    // On Linux the window manager fills the screen, once there is a window.
    let own_popup = display.fullscreen && !cfg!(target_os = "linux");
    let mut window = Window::new(
        &window_title(&renderer),
        window_w,
        window_h,
        WindowOptions {
            resize: !own_popup,
            borderless: own_popup,
            title: !own_popup,
            // On Windows this makes a plain popup window with no frame at all.
            none: own_popup,
            topmost: false,
            scale_mode: SCALE_MODE,
            ..WindowOptions::default()
        },
    )
    .expect("Failed to open arcade window");

    #[cfg(target_os = "linux")]
    {
        if let Some(m) = digdug_re::linux::monitor() {
            let [x, y, ..] = digdug_re::linux::centred(m, window_w as i32, window_h as i32);
            window.set_position(x as isize, y as isize);
        }
        if display.fullscreen {
            set_fullscreen(window.get_window_handle().cast(), true, &mut None);
        }
    }

    // The game keeps its own 60 Hz tick (FrameClock); minifb's own rate
    // limit is off so frames are drawn as fast as wanted (`--fps`).
    window.set_target_fps(0);
    if display.fullscreen {
        window.set_cursor_visibility(false);
    }

    // Declared after the window, so it is closed first.
    let mut gpu = open_gpu(&window, &args);
    if gpu.is_some() {
        // The card draws any window size in full, so 4K needs no flag.
        renderer.set_max_size(7680, 4320);
    }

    // Immediately render and present the first frame so the window appears on screen right away!
    render_arcade_frame(
        &machine.bus.shared_ram,
        machine.bus.video_latch,
        &machine.bus.roms,
        &mut arcade_fb,
    );
    if renderer.mode.is_3d() {
        refresh_scene(&mut scene, &machine, hd3d.as_mut());
    }
    show_frame(
        &mut window,
        gpu.as_mut(),
        &machine,
        &arcade_fb,
        &mut window_fb,
        &mut wide,
        &mut renderer,
        &scene,
        &mut mode_fb,
        None,
        1.0,
        1.0 / 60.0,
        None,
        show_telemetry,
        true,
        None,
    );

    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetForegroundWindow, ShowWindow, SW_SHOWNORMAL,
        };
        let hwnd = window.get_window_handle() as windows_sys::Win32::Foundation::HWND;
        if !hwnd.is_null() {
            if display.fullscreen {
                window.set_position(0, 0);
            } else {
                window.set_position(target_x as isize, target_y as isize);
            }
            ShowWindow(hwnd, SW_SHOWNORMAL);
            SetForegroundWindow(hwnd);
        }
    }

    println!(
        "[2/3] ({:?}) Starting Background Namco WSG Audio Thread...",
        t0.elapsed()
    );
    let mut audio = NamcoWsgAudio::new();
    let test_window_frames = args.iter().any(|a| a == "--test-window");
    let mut loop_frames = 0u32;
    let mut clock = FrameClock::new(settings.frame_cap(), Instant::now());
    let mut meter = FpsMeter::new(Instant::now());
    let mut counter_text = String::new();
    let mut prev_motion: Option<Motion> = None;
    let mut last_frame = Instant::now();
    let pads = Pads::new();
    let mut last_pad = PadState::default();
    let mut way = 0;
    let mut menu = Menu::default();
    let mut presses = Presses::default();
    let mut starter: Option<Starter> = None;
    // Keys that closed the menu must be let go before they reach the game.
    let mut wait_for_release = false;
    let mut saved = settings.clone();
    let mut windowed = None;
    let mut last_size = window.get_size();

    println!(
        "[3/3] ({:?}) Dig Dug Running! (Controls: [5/C] Coin, [1/Enter] Start 1P, [2] Start 2P, [Arrows/WASD] Move, [Space/Z] Pump, [Tab] Telemetry, [R] Reset)",
        t0.elapsed()
    );

    #[cfg(target_os = "linux")]
    digdug_re::linux::quit_when_asked();
    while window.is_open() {
        #[cfg(target_os = "linux")]
        if digdug_re::linux::asked_to_quit() {
            break;
        }
        let frame_start = Instant::now();
        let frame_dt = frame_start
            .saturating_duration_since(last_frame)
            .as_secs_f32();
        last_frame = frame_start;
        // Controllers report to every program, so listen only when in front.
        let pad = if window.is_active() { pads.state() } else { PadState::default() };
        let pad_pressed = |button: u32| pad.held(button) && !last_pad.held(button);
        way = pad.direction(way, settings.dead_zone as f32 / 100.0);
        let before = settings.clone();
        let was_open = menu.is_open();
        let in_game = playing(&machine);

        let mut pressed = presses.of(menu_keys(&window, &pad, way), frame_dt);
        if pad_pressed(pad::START) {
            if was_open || in_game {
                pressed |= menu::TOGGLE;
            } else if starter.is_none() {
                set_switches(&mut machine, &settings, false);
                starter = Some(Starter::new(1));
            }
        }
        // Pause if the controller is unplugged or its battery dies.
        let lost = last_pad.kind.is_some() && pads.state().kind.is_none();
        if lost && in_game && !was_open {
            menu.open();
        }
        match menu.press(pressed, &mut settings, in_game) {
            Some(Action::NewGame(players)) => {
                set_switches(&mut machine, &settings, in_game);
                prev_motion = None;
                starter = Some(Starter::new(players));
            }
            Some(Action::Quit) => break,
            None => {}
        }
        if was_open && !menu.is_open() {
            wait_for_release = true;
            if !in_game && starter.is_none() {
                set_switches(&mut machine, &settings, false);
            }
            if settings != saved {
                settings.save(settings_file);
                saved = settings.clone();
            }
        }

        if window.is_key_pressed(Key::F10, KeyRepeat::No) {
            settings.show_fps = !settings.show_fps;
        }
        if window.is_key_pressed(Key::F11, KeyRepeat::No) {
            settings.fullscreen = !settings.fullscreen;
        }
        if !was_open && !menu.is_open() {
            // View modes
            for (key, m) in [
                (Key::F1, ViewMode::Classic),
                (Key::F2, ViewMode::Widescreen),
                (Key::F3, ViewMode::Voxel),
                (Key::F4, ViewMode::FirstPerson),
                (Key::F6, ViewMode::ThirdPerson),
            ] {
                if window.is_key_pressed(key, KeyRepeat::No) {
                    settings.view = m;
                }
            }
            for (button, by) in [(pad::LB, -1), (pad::RB, 1)] {
                if pad_pressed(button) {
                    settings.view = menu::next_view(settings.view, by);
                }
            }
            if window.is_key_pressed(Key::F5, KeyRepeat::No)
                || (pad_pressed(pad::R3) && settings.view == ViewMode::Voxel)
            {
                settings.camera = match settings.camera {
                    VoxelCamera::Overview => VoxelCamera::Follow,
                    VoxelCamera::Follow => VoxelCamera::Overview,
                };
            }
            // Zoom: the wheel moves in steps, held keys and the stick glide.
            let held = |keys: [Key; 3]| keys.iter().any(|k| window.is_key_down(*k));
            let past_rest = |v: f32| if v.abs() > 0.3 { v } else { 0.0 };
            let mut zoom = 1.0f32;
            if let Some((_, notches)) = window.get_scroll_wheel() {
                // One step of the wheel: 12 on Windows, 1 on Linux.
                let step = if cfg!(target_os = "linux") { 1.0 } else { 12.0 };
                zoom *= 1.15f32.powf(-(notches / step).clamp(-4.0, 4.0));
            }
            // About 4.4 times per second held, whatever the frame rate.
            let glide = 4.4f32.powf(frame_dt.min(0.1));
            if held([Key::Minus, Key::NumPadMinus, Key::PageDown]) {
                zoom *= glide;
            }
            if held([Key::Equal, Key::NumPadPlus, Key::PageUp]) {
                zoom /= glide;
            }
            zoom *= glide.powf(-past_rest(pad.right.1));
            if zoom != 1.0 {
                settings.zoom_by(zoom, &mut renderer);
            }
            if window.is_key_pressed(Key::M, KeyRepeat::No) || pad_pressed(pad::Y) {
                settings.map = !settings.map;
            }
            if window.is_key_pressed(Key::V, KeyRepeat::No) {
                settings.figures = !settings.figures;
            }
            if window.is_key_pressed(Key::N, KeyRepeat::No) {
                settings.detail = !settings.detail;
            }
            if window.is_key_pressed(Key::Key7, KeyRepeat::No) {
                settings.curve = (settings.curve + 1) % (MAX_CURVE + 1);
            }
            if window.is_key_pressed(Key::T, KeyRepeat::No) {
                settings.turn_controls = !settings.turn_controls;
            }
            if settings.view == ViewMode::Voxel {
                // About 1.8 radians a second, whatever the frame rate.
                let keys = f32::from(window.is_key_down(Key::E)) - f32::from(window.is_key_down(Key::Q));
                renderer.orbit_yaw += 1.8 * frame_dt.min(0.1) * (keys + past_rest(pad.right.0));
            }
        }
        if settings.fullscreen != before.fullscreen {
            set_fullscreen(window.get_window_handle().cast(), settings.fullscreen, &mut windowed);
            window.set_cursor_visibility(!settings.fullscreen);
        }
        clock.set_cap(settings.frame_cap());
        audio.set_volume(settings.volume, menu.is_open());
        settings.apply(&mut renderer);
        if before != settings {
            window.set_title(&window_title(&renderer));
        }
        if before.view != settings.view {
            if renderer.mode != ViewMode::Classic {
                show_telemetry = false;
            }
            // Entering a 3D view: start from the current tick, no easing.
            if renderer.mode.is_3d() {
                refresh_scene(&mut scene, &machine, hd3d.as_mut());
                prev_motion = None;
            }
        }

        // Toggle Live Rust Telemetry drawer on [Tab] (classic view only)
        if renderer.mode == ViewMode::Classic
            && !settings.fullscreen
            && window.is_key_pressed(Key::Tab, KeyRepeat::No) {
            show_telemetry = !show_telemetry;
            #[cfg(target_os = "linux")]
            {
                let by = TELEMETRY_WINDOW_WIDTH as i32 - ARCADE_WINDOW_WIDTH as i32;
                let by = if show_telemetry { by } else { -by };
                let handle = window.get_window_handle() as std::ffi::c_ulong;
                digdug_re::linux::widen(handle, by, ARCADE_WINDOW_WIDTH as i32);
            }
            #[cfg(windows)]
            unsafe {
                use windows_sys::Win32::Foundation::RECT;
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    GetSystemMetrics, GetWindowRect, SetWindowPos, SM_CXSCREEN, SWP_NOZORDER,
                    SWP_SHOWWINDOW,
                };
                let hwnd = window.get_window_handle() as windows_sys::Win32::Foundation::HWND;
                if !hwnd.is_null() {
                    let mut rect = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    if GetWindowRect(hwnd, &mut rect) != 0 {
                        let cur_w = rect.right - rect.left;
                        let cur_h = rect.bottom - rect.top;
                        let delta_w =
                            (TELEMETRY_WINDOW_WIDTH as i32) - (ARCADE_WINDOW_WIDTH as i32);
                        let new_w = if show_telemetry {
                            cur_w + delta_w
                        } else {
                            (cur_w - delta_w).max(ARCADE_WINDOW_WIDTH as i32)
                        };
                        let screen_w = GetSystemMetrics(SM_CXSCREEN);
                        let new_x = if show_telemetry && rect.left + new_w > screen_w - 16 {
                            (screen_w - new_w - 16).max(16)
                        } else {
                            rect.left
                        };
                        SetWindowPos(
                            hwnd,
                            std::ptr::null_mut(),
                            new_x,
                            rect.top,
                            new_w,
                            cur_h,
                            SWP_NOZORDER | SWP_SHOWWINDOW,
                        );
                    }
                }
            }
        }

        // Warm-reset cabinet on [R] (preserving non-volatile ER2055 EAROM high-score chip)
        if !menu.is_open() && window.is_key_pressed(Key::R, KeyRepeat::No) {
            machine.warm_reset();
        }

        // Arcade cabinet inputs (4-way priority on joystick)
        let mut buttons = 0u8;
        let steering = renderer.steering();
        let mut ways = [
            (Key::Up, Key::W, pad::UP),
            (Key::Down, Key::S, pad::DOWN),
            (Key::Left, Key::A, pad::LEFT),
            (Key::Right, Key::D, pad::RIGHT),
        ]
        .map(|(arrow, letter, side)| match way {
            0 => window.is_key_down(arrow) || window.is_key_down(letter),
            _ => way == side,
        });

        let any = |keys: [Key; 3]| keys.iter().any(|k| window.is_key_down(*k));
        if any([Key::Space, Key::Z, Key::LeftCtrl]) || pad.held(pad::A | pad::X | pad::RT) {
            buttons |= INPUT_FIRE;
        }
        if any([Key::Key1, Key::Enter, Key::Enter]) {
            buttons |= INPUT_START1;
        }
        if window.is_key_down(Key::Key2) {
            buttons |= INPUT_START2;
        }
        if any([Key::Key5, Key::C, Key::C]) {
            buttons |= INPUT_COIN;
        }
        if wait_for_release {
            wait_for_release = buttons != 0 || ways != [false; 4];
            buttons = 0;
            ways = [false; 4];
        }
        // Run the game ticks that are due (60 per second, however fast frames
        // are drawn). Audio is fed once per tick, so it stays in step.
        // The open menu pauses the game; its share of time is dropped.
        let due = clock.ticks_due(Instant::now());
        let ticks = if menu.is_open() { 0 } else { due };
        let in_3d = renderer.mode.is_3d();
        for _ in 0..ticks {
            // First- and third-person: up/down = forward/back, left/right = turn.
            // Read every tick, as each one can turn Dig Dug.
            let fire = buttons & INPUT_FIRE != 0;
            let facing = scene.player.map(|p| p.facing);
            machine.bus.buttons = buttons | relative.joystick(steering, facing, ways, fire);
            renderer.keep_view = relative.view();
            if let Some(start) = starter.as_mut() {
                match start.step(machine.bus.namco_credit, playing(&machine)) {
                    Some(pressing) => machine.bus.buttons = pressing,
                    None => starter = None,
                }
            }
            machine.run_frame();
            audio.push_frame(
                &machine.bus.sound_regs_tick0,
                &machine.bus.sound_regs,
                &machine.bus.roms.sound_wavetable,
            );
            if in_3d {
                prev_motion = Some(Motion::of(&scene));
                refresh_scene(&mut scene, &machine, hd3d.as_mut());
            }
        }
        if ticks > 0 {
            render_arcade_frame(
                &machine.bus.shared_ram,
                machine.bus.video_latch,
                &machine.bus.roms,
                &mut arcade_fb,
            );
        }

        if meter.frame(ticks, Instant::now()) {
            counter_text = format!("{:.0} FPS", meter.fps);
            if settings.show_fps {
                window.set_title(&format!(
                    "{}  -  {:.0} fps, game {:.0} ticks/s",
                    window_title(&renderer),
                    meter.fps,
                    meter.tps
                ));
            }
        }
        let size = window.get_size();
        let menu_changed = pressed != 0 || was_open != menu.is_open() || pad.kind != last_pad.kind;
        let fresh = ticks > 0 || before != settings || menu_changed || size != last_size;
        (last_size, last_pad) = (size, pad);
        let letters = &machine.bus.roms.chars_decoded;
        let paint = |w: usize, h: usize| menu.draw(&settings, pad.kind.map(|k| k.label()), letters, w, h);
        show_frame(
            &mut window,
            gpu.as_mut(),
            &machine,
            &arcade_fb,
            &mut window_fb,
            &mut wide,
            &mut renderer,
            &scene,
            &mut mode_fb,
            prev_motion.as_ref(),
            if menu.is_open() { 1.0 } else { clock.alpha() },
            frame_dt,
            settings.show_fps.then_some(counter_text.as_str()),
            show_telemetry,
            fresh,
            menu.is_open().then_some(&paint),
        );
        clock.wait_for_next_frame();

        loop_frames += 1;
        if test_window_frames && loop_frames >= 10 {
            println!(
                "({:?}) 10 window frames rendered and presented successfully! Window: {:?}, view: {:?}",
                t0.elapsed(),
                window.get_size(),
                renderer.frame_size()
            );
            break;
        }
    }
    if settings != saved && !test_window_frames {
        settings.save(settings_file);
    }
}
