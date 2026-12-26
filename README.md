<h1 align="center">
  <img src="docs/logo.png" alt="Dig Dug Voxel, with voxel models of Dig Dug, a Pooka and Fygar" width="640" />
</h1>

<p align="center"><em>An unofficial fan project, not affiliated with or endorsed by Bandai Namco.</em></p>

<p align="center"><strong>This project is made with the help of AI.</strong></p>

Play the 1982 arcade classic **Dig Dug** in 3D on Windows, Linux and iPhone. Dig through a voxel world, go down the
tunnels in first or third person, or play it the original way. Bring your own `digdug.zip`.

<p align="center">
  <img src="docs/screenshot_voxel.png" alt="Voxel view: Dig Dug digging between two Pookas" width="460" />
  &nbsp;
  <img src="docs/screenshot_first_person.png" alt="First-person view: harpooning a Pooka" width="460" />
</p>
<p align="center">
  <img src="docs/screenshot_third_person.png" alt="Third-person view: Dig Dug pumping up a Fygar" width="460" />
  &nbsp;
  <img src="docs/screenshot_rom_screen.png" alt="The Windows screen that asks for digdug.zip" width="345" />
</p>

- **Five views:** classic, widescreen, voxel, first person and third person, with solid voxel characters
- **Controllers** on Windows, Linux and iPhone, and touch controls on iPhone
- **In-game menu** for the view, volume, lives, difficulty and more
- **Support for high-resolution texture packs** (none are included)

Built on [Suspence00/digdug-decomp](https://github.com/Suspence00/digdug-decomp), which translated the
arcade game to Rust.

---

## Quick start

You need your own `digdug.zip` (the MAME set, Rev 2). Downloads are on this repository's Releases page.

- **Windows:** put `digdug-windows-x86_64.exe` in a folder of its own, such as in Documents, and run it.
  Choose your `digdug.zip` when it asks. It only asks once.
- **Linux and Batocera:** see [Linux](#linux).
- **iPhone:** see [iPhone](#iphone).

Press **`Esc`**, or **Back** on a controller, for the menu, and choose **NEW GAME**. It puts the coins in
for you.

---

## Controls

### Keyboard

| Key | Action |
| :--- | :--- |
| **`Esc`** | Open or close the menu, which pauses the game |
| **`Arrow Keys`** or **`WASD`** | Move Dig Dug, or move around the menu |
| **`Space`**, **`Z`**, or **`Left Ctrl`** | Throw the harpoon and pump |
| **`5`** or **`C`** | Insert a coin |
| **`1`** or **`Enter`** | Start a 1-player game (needs 1 credit) |
| **`2`** | Start a 2-player game, taking turns (needs 2 credits) |
| **`R`** | Restart the arcade machine, keeping high scores |

### Views

| Key | Action |
| :--- | :--- |
| **`F1`** | Classic arcade view |
| **`F2`** | Widescreen |
| **`F3`** | Voxel |
| **`F4`** | First person |
| **`F6`** | Third person |
| **`F5`** | Voxel camera: the whole field, or following Dig Dug |
| **Mouse wheel**, **`+`** / **`-`**, or **`Page Up`** / **`Page Down`** | Zoom in the voxel and third-person views |
| **`Q`** / **`E`** | Turn the voxel camera |
| **`M`** | Show or hide the small map in the 3D views |
| **`V`** | 3D or flat characters |
| **`N`** | Detailed or plain dirt and rocks in the 3D views, with soft shadows and glow |
| **`7`** | V-curve: bends the 3D world down into the distance (off, 1, 2 or 3; starts at 3) |
| **`T`** | Third-person camera: behind Dig Dug, or fixed so rocks fall down the screen |
| **`Tab`** | Show or hide the hardware and memory inspector (classic view, in a window) |
| **`F10`** | Show or hide the frame rate |
| **`F11`** | Full screen |

### Controller (Windows, Linux and iPhone)

Buttons are named as on an Xbox controller; PlayStation, Nintendo and other controllers use the ones in
the same places.

| Button | Action |
| :--- | :--- |
| **D-pad** or **left stick** | Move |
| **A**, **X**, or **right trigger** | Throw the harpoon and pump |
| **Start** | Start a game, or pause |
| **Back** | Open or close the menu |
| **LB** / **RB** | Change the view |
| **Right stick** | Zoom (up and down) and turn the voxel camera (sideways) |
| **Click right stick** | Change the voxel camera |
| **Y** | Show or hide the small map |

In the menu, **A** chooses and **B** goes back.

### The menu

The menu also sets the volume, picture, frame rate limit, lives, difficulty, third-person camera and stick dead
zone. Lives and difficulty change with the next new game. Settings are kept in `digdug-settings.txt`,
which on Linux is in `~/.local/share/digdug-voxel`.

### Command-line options

| Option | Effect |
| :--- | :--- |
| `--mode VIEW` | Start in `classic`, `wide`, `voxel`, `fp` or `third-person` |
| `--fullscreen` | Borderless full screen on the primary monitor, starting in the widescreen view |
| `--window-size 1280x720` | Start in the widescreen view in a window of this size |
| `--integer-scale` | Whole-number scaling only in the widescreen view (black bars above and below on 1080p) |
| `--texture-pack FOLDER` | Replace the art in the widescreen and 3D views with high-resolution PNGs |
| `--fps N` | Limit the frame rate, or `unlimited`; the game itself always runs at arcade speed |
| `--show-fps` | Show the frame rate |
| `--cpu` | Draw on the processor instead of the graphics card |
| `--3d-4k` | With `--cpu`, draw the 3D views at up to 3840x2160 instead of 1920x1080 |
| `--plain-dirt` | Start with the plain dirt and rocks |
| `--settings FILE` | Keep settings in another file |

To make a pack, run `digdug --dump-art art_dump`, then replace the PNGs with larger ones of the same
name; `manifest.json` in the dump explains the names. `digdug --upscale-art art_dump texture_packs/scale4x`
makes a simple 4x pack for testing. Dumps and packs made from them contain copyrighted art, so both
folders are ignored by Git.

`--dump-scene FRAMES` prints the decoded scene as JSON
without opening a window; see [`src/scene_dump.rs`](src/scene_dump.rs) for its options.

---

## ROM Setup (Required at Runtime)

> **Note:** No copyrighted ROM or PROM data is included in this repository or embedded in compiled binaries. You must supply your own legally obtained **Dig Dug (Rev 2)** arcade ROM set.

On Windows and Linux, just start the game: it asks for your `digdug.zip` and remembers the ROMs. You can also
provide them in either of two ways:

1. **Drop in `digdug.zip` directly:** Place your MAME `digdug.zip` archive in the project root (or in the same folder as the `digdug` executable). On first launch, it will automatically extract the required ROM chips into `roms/extracted/`.
2. **Pre-extracted directory:** Extract your Dig Dug ROM/PROM files into `roms/extracted/` at the root of the repository (or next to the `digdug` executable):

```text
roms/extracted/
├── dd1a.1       (4096 bytes) - CPU 0 Main Program ROM 0 ($0000-$0FFF)
├── dd1a.2       (4096 bytes) - CPU 0 Main Program ROM 1 ($1000-$1FFF)
├── dd1a.3       (4096 bytes) - CPU 0 Main Program ROM 2 ($2000-$2FFF)
├── dd1a.4       (4096 bytes) - CPU 0 Main Program ROM 3 ($3000-$3FFF)
├── dd1a.5       (4096 bytes) - CPU 1 Sub/AI ROM 0 ($0000-$0FFF)
├── dd1a.6       (4096 bytes) - CPU 1 Sub/AI ROM 1 ($1000-$1FFF)
├── dd1.7        (4096 bytes) - CPU 2 Sound ROM ($0000-$0FFF)
├── dd1.9        (2048 bytes) - Foreground 8x8 1bpp Character/HUD Tiles
├── dd1.10b      (4096 bytes) - Playfield Dirt Tilemap Lookup ROM
├── dd1.11       (4096 bytes) - Background 8x8 2bpp Dirt Tiles
├── dd1.12       (4096 bytes) - 16x16 2bpp Sprite Graphics 3
├── dd1.13       (4096 bytes) - 16x16 2bpp Sprite Graphics 2
├── dd1.14       (4096 bytes) - 16x16 2bpp Sprite Graphics 1
├── dd1.15       (4096 bytes) - 16x16 2bpp Sprite Graphics 0
├── 136007.110   ( 256 bytes) - Namco WSG 8x32 4-bit Sound Wavetable PROM
├── 136007.111   ( 256 bytes) - Sprite Color Lookup Table (CLUT) PROM
├── 136007.112   ( 256 bytes) - Background Tile CLUT PROM
└── 136007.113   (  32 bytes) - Master 32-Entry RGB Resistor-Network Palette PROM
```

Normal gameplay executes Rust functions. These files remain necessary for sprite/tile bitmaps, color PROM lookup tables, WSG audio waveforms, stage/music data tables, and startup checks. The differential verifier also reads program ROM bytes as its reference input.

---

## How it works

A native Rust translation of Namco's **Dig Dug** (1982, Rev 2), paired with an implementation of its triple-Z80 arcade hardware interfaces.

The gameplay path executes translated Rust routines in [`src/decomp.rs`](src/decomp.rs), using the original register and memory layouts. Hardware support includes Namco `06XX`/`51XX`/`53XX` I/O, ER2055 high-score EAROM state, video, and Namco WSG audio. The project targets a native port; rebuilding the original ROM binary is outside its scope. Translation completeness and full hardware equivalence have not been established.

---

## Building & Running

### Run the Arcade Cabinet Window

```powershell
cargo run --locked --release --bin digdug
```
*(Once built, you can also double-click `target\release\digdug.exe` directly in Windows Explorer.)*

### Check a change

The normal tests use synthetic data and need no arcade ROMs:

```sh
cargo test --locked --all-targets
```

With your own ROMs installed, run the gameplay and translation regressions:

```sh
cargo test --locked --release --all-targets -- --include-ignored
```

A quick game smoke check is also available:

```sh
cargo run --locked --release --bin digdug -- --headless-test
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for development, the
[player code guide](docs/PLAYER_SYSTEM.md) for the extracted rules, and the
[optional routine verifier](docs/VERIFICATION.md) for investigating translation
errors. Passing these checks does not establish complete arcade accuracy.
See the [known limitations](docs/KNOWN_ISSUES.md) for unresolved timing and coverage.
The [MAME frame timeline](docs/MAME_TIMELINE.md) measures boot and gameplay timing
against an independently running reference machine.
The [pump behavior guide](docs/PUMP_SYSTEM.md) explains hooking, inflating,
releasing and scoring, with repeatable gameplay checks.
The [recorded-game test](docs/REPLAY_TESTING.md) imports a public 47-minute input
recording, reports actual gameplay coverage, and explains the measured route drift.

---

## Linux

`digdug-linux-x86_64.AppImage` on the Releases page is for 64-bit Intel and AMD computers with X11 or Wayland
(through Xwayland). It needs glibc 2.35 or later, which Ubuntu 22.04, Debian 12 and current Fedora, Arch and
openSUSE have; Debian 11, Rocky Linux 9 and Alpine are not supported. Make it executable and run it:

```sh
chmod +x digdug-linux-x86_64.AppImage
./digdug-linux-x86_64.AppImage
```

It uses a `digdug.zip` in its own folder, or asks for one if it can show a file box (`zenity`, `kdialog` or
`yad`). It keeps the ROMs and settings in `~/.local/share/digdug-voxel`. If your system has no FUSE, add
`--appimage-extract-and-run`.

### Batocera

1. Have `digdug.zip` (the MAME set, Rev 2) in the `mame` or `fbneo` ROM folder. The game finds it there.
2. Put the AppImage in `/userdata/system/add-ons/digdug-voxel/` and make it executable.
3. Put both files from [`linux/batocera`](linux/batocera) in `/userdata/roms/ports/`, and make the `.sh` one
   executable.
4. Choose **Main Menu > Game Settings > Update Gamelists**, then start it from **Ports**.

**Hotkey + Start** closes the game. Its messages go to `/userdata/system/logs/digdug-voxel.log`.

### Building it

On Ubuntu 22.04, or in its container, with Rust installed, run `sudo linux/build.sh packages` once and then
`linux/build.sh`. It makes `target/linux/digdug-linux-x86_64.AppImage`.

---

## iPhone

The app needs iOS 15 or later. `digdug-iphone.ipa` on the Releases page is unsigned, so install it with a
sideloading app. It has no ROMs: it asks for your `digdug.zip` when it first starts, so put that in the
Files app beforehand.

| Touch | Action |
| :--- | :--- |
| Touch the right side | Start a game, then throw the harpoon and pump |
| Drag on the left side | Move |
| **MENU** | Open the menu, which pauses the game; tap a line to choose or change it |
| **VIEW** | Next view |

The on-screen buttons hide while you use a controller. A texture pack goes in a `texture_pack` folder in
the app's folder in Files.

To build it yourself, run `bash ios/build.sh` on a Mac, which makes `target/ios/DigDug.ipa`; the "iPhone
app" workflow builds the same file on GitHub.

The simulator's software renderer drops some triangles that reach past the screen's edge, so gaps
in `ios/simulator-test.sh` pictures are not the game's doing.

---

## Architecture & Source Layout

| File | Description |
| :--- | :--- |
| [`src/main.rs`](src/main.rs) | Window creation, keyboard and controller input, 60 Hz game ticks, and `--headless-test` runner |
| [`src/hardware.rs`](src/hardware.rs) | Triple-CPU scheduler (`CPU 0`, `CPU 1`, `CPU 2`), shared 8 KB RAM (`$8000-$9FFF`), and Namco `06XX`/`51XX`/`53XX` custom I/O chips |
| [`src/decomp.rs`](src/decomp.rs) | Translated CPU 0, CPU 1, and CPU 2 routines (`step_human_cpu0`, `step_human_cpu1`, `step_human_cpu2`) and `GameStateSnapshot` |
| [`src/player.rs`](src/player.rs) | Directions, positions, turns, two-pixel movement, bounds and rock probes; [`src/player/tunnels.rs`](src/player/tunnels.rs) handles tile sampling/contact and [`src/player/legacy.rs`](src/player/legacy.rs) preserves the processor boundary |
| [`src/verify.rs`](src/verify.rs) | Differential verification comparator, dead-stack filter, and onward liveness analyzer |
| [`src/z80_ref.rs`](src/z80_ref.rs) | Separate Z80 interpreter used for bounded differential checks |
| [`src/bin/verify_decomp.rs`](src/bin/verify_decomp.rs) | Differential verification CLI driver with scripted input playback |
| [`src/bin/replay.rs`](src/bin/replay.rs) | Long input replay runner with explicit cabinet switches, compact CSV output and actual gameplay coverage totals |
| [`src/video.rs`](src/video.rs) | Upright `224x288` CRT scanline renderer (36x28 tilemap + 64 hardware sprites in `16x16`/`32x32` flip modes), top control bar, and `[Tab]` hardware/memory inspector |
| [`src/audio.rs`](src/audio.rs) | Real-time 44.1 kHz 3-channel Namco WSG wavetable synthesizer driven by dual 120 Hz sub-frame register snapshots |
| [`src/rom.rs`](src/rom.rs) | Runtime loader, `digdug.zip` auto-extractor, and ROT90 tile/sprite/PROM decoder |
| [`src/menu.rs`](src/menu.rs) | In-game menu for keyboard, controller and touch |
| [`src/pad.rs`](src/pad.rs) | Controller input |
| [`src/linux.rs`](src/linux.rs), [`src/sdl.rs`](src/sdl.rs), [`linux/`](linux) | Linux graphics, full screen, files, sound and controllers, and the AppImage |
| [`src/modes.rs`](src/modes.rs) | Widescreen, voxel, first-person and third-person views and their cameras |
| [`src/figures.rs`](src/figures.rs) | Voxel characters and rocks |
| [`src/detail.rs`](src/detail.rs) | Detailed dirt: pebbles, cracks, rough walls, roots and soft shade |
| [`src/boulder.rs`](src/boulder.rs), [`src/crumbs.rs`](src/crumbs.rs) | Detailed rocks, and loose bits that fly and settle |
| [`src/light.rs`](src/light.rs) | Shadows and glows that move with the characters |
| [`src/gpu.rs`](src/gpu.rs) | Drawing the 3D views on the graphics card |
| [`src/setup_screen.rs`](src/setup_screen.rs) | The Windows and Linux screen that asks for `digdug.zip` |
| [`src/mobile.rs`](src/mobile.rs), [`src/ios.rs`](src/ios.rs), [`ios/`](ios) | iPhone app |
| [`src/z80.rs`](src/z80.rs) | Z80 register file, ALU flag helpers, and `Z80Bus` trait |
| [`src/bin/analyze.rs`](src/bin/analyze.rs) | Control-flow analyzer that generates annotated Z80 listings and the reverse-engineering report |
| [`disasm/REVERSE_ENGINEERING_REPORT.md`](disasm/REVERSE_ENGINEERING_REPORT.md) | Reverse-engineered memory map (`$6800-$B840`), hardware register reference, and Round 256 kill-screen analysis |

---

## License

Released under the [MIT License](LICENSE).

