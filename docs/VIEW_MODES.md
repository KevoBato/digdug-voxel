# Dig Dug: widescreen, voxel 3D and first-person modes (prototype)

Built on top of the Rust Dig Dug decomp (github.com/Suspence00/digdug-decomp,
commit 447efad5). Gameplay is still the decomp's own translated game code;
the new modes only read the game's memory and draw it differently.
No new libraries were added, so `Cargo.lock` is unchanged.

## What's here

- Branch `voxel-modes` of this repo, on top of `voxel`.

## Build and run on Windows

Needs Rust (MSVC) and your own Dig Dug Rev 2 ROMs in `roms\extracted\`
(or `digdug.zip` next to the program), same as the original project.


Then:

```powershell
cargo test --locked --release
cargo run --locked --release --bin digdug -- --mode voxel --fullscreen
```

Other ways to start:

```powershell
cargo run --locked --release --bin digdug                 # classic, as before
cargo run --locked --release --bin digdug -- --mode wide  # widescreen 2D
cargo run --locked --release --bin digdug -- --mode fp    # first-person
```

Check the modes with real ROMs without opening a window (saves PNGs to `screenshots\`):

```powershell
cargo run --locked --release --bin digdug -- --snapshot-modes
```

Preview the renderers with no ROMs at all:

```powershell
cargo run --locked --release --bin mode_preview
```

## Keys

All the original keys still work (5 coin, 1 start, arrows/WASD, Space pump, R reset, Esc quit).

| Key | What it does |
| --- | --- |
| F1 | Classic arcade view (Tab inspector works here only) |
| F2 | Widescreen 2D at the window size, dirt art continued to the sides |
| F3 | Voxel 3D diorama |
| F4 | First-person from Dig Dug's eyes |
| F5 | Voxel camera: whole field or follow Dig Dug |
| F6 | Third-person: a chase camera behind Dig Dug (`--mode third-person`) |
| Mouse wheel, + / -, Page Up / Page Down | Zoom the follow and third-person cameras; each keeps its own level while the game runs |
| Q / E | Turn the voxel camera around the field |
| M | Map of the original screen in the corner (3D modes) |
| T | Third-person camera: behind Dig Dug, or fixed |
| --fullscreen | Borderless fullscreen at the monitor size (from the voxel branch) |

In first and third person, directions are as seen from the camera. A push
turns Dig Dug once and he walks on while it is held. He turns only at grid
lines, so a tap is remembered and he turns at the next one; pumping calls it
off. In third person, Down walks him toward the camera, which swings behind
him when it is let go. With the fixed camera, the default, nothing swings: it always looks
up the arcade screen, so left is left and rocks fall down the picture.

## How it works

- `src/scene.rs` turns each frame's memory into layers: per-pixel dirt colour,
  tunnel/dirt/sky/text classes from the tile codes (7F solid, 0C open, 00-0B
  tunnel edges), every sprite as a small image, and Dig Dug's position
  ($98A2/$98A3, drawn at x-16, y+16) and facing ($85AE).
- `src/modes.rs` draws the modes. The 3D views use a CPU height-field
  ("voxel space") renderer: each arcade pixel of the field is a column, tall
  for dirt, flat for tunnels, raised for sprites. First-person draws enemies
  as upright cut-outs with depth testing.
- Everything runs on the CPU, split across cores, into the existing minifb
  window. The 3D views draw at the window's own size up to 1920x1080 (larger
  windows are stretched), with the score and lives copied from the arcade
  HUD into the corners.
- In first-person the strip Dig Dug is about to dig is lowered to knee height
  and lightened, so a dirt wall never fills the screen while digging. The
  arcade's flat hose sprite is hidden there; the pump line replaces it.
- In the voxel view the dirt is lower and Pookas, Fygars and Dig Dug stand up
  as cut-out figures; rocks stay as raised blocks.

## Not tested yet

- Nothing has run with real ROMs or on Windows yet. The tile classes, the
  sprite slot used for Dig Dug and the 40-pixel sky band are taken from the
  decomp's code and a real-ROM memory check, but the pictures in `previews/`
  come from a fake level.
- Fullscreen was compile-checked for Windows only, not run.
- The game window loop was compile-checked, not run (no ROMs here).

## Where this goes next

The CPU renderer proves the idea and needs nothing extra installed. For real
cube voxels with lighting, smooth camera angles and higher resolutions, the
next step is a GPU renderer with wgpu (plus winit for the window), fed by the
same `Scene`. Suggested order: check these modes with real ROMs, tune the
first-person controls, then move the 3D views to wgpu.

## Texture packs in 3D

With `--texture-pack FOLDER` (see the widescreen HD view), the voxel and
first-person views also use the pack: dirt and sky tops are coloured from
the pack's background picture at full detail, and every character cut-out is
rebuilt from the pack's sprites. Heights still follow the arcade's 8x8 tiles.

```powershell
cargo run --locked --release --bin digdug -- --texture-pack packs\scale4x --mode fp --fullscreen
cargo run --locked --release --bin digdug -- --texture-pack packs\scale4x --snapshot-modes
```

## Graphics card

On Windows the game draws with the graphics card (OpenGL 3.3), at the window's
full size, 4K included. It prints the card's name when it starts. The terrain
is a mesh rebuilt only when it changes; pixels are never smoothed.

`--cpu` draws on the processor instead, which also happens by itself where no
suitable driver is found. There the 3D views stop at 1920x1080 unless
`--3d-4k` allows up to 3840x2160.

## Frame rate

The game itself always runs at the arcade's 60 ticks a second, and sound is
fed once per tick, so speed and timing never change. Drawing is separate:

- `--fps unlimited` (the default) draws as fast as the computer can;
  `--fps 144` (or any number) caps it. minifb's own 60 fps limit is off.
- The 3D views place the camera and characters between ticks by how far
  into the next tick each frame is, so frames beyond 60 are smoother, not
  repeats. The 2D views show each tick exactly as the arcade drew it.
- F10 (or `--show-fps`) shows the frame rate on screen and the frame and
  game-tick rates in the title bar.
- The voxel overview reuses its terrain picture while the terrain hasn't
  changed (walking in dug tunnels), and redraws only the characters.

## Voxel characters

In the 3D views Dig Dug, Pooka, Fygar and the rocks are solid figures,
with four cubes to an arcade pixel (`assets/figures`, read by
`src/figure_files.rs`). The eyes are made from the arcade picture. They turn to face the way they move, and enemies swell,
burst and flatten. The eyes that drift through the dirt always face you. V
switches to the flat arcade pictures and back. Fire, prizes and scores are
still flat.

## Detailed dirt and rocks

The 3D views draw the dirt and the rocks in cubes a quarter and a third of an
arcade pixel wide. N, or "Dirt and rocks" in the menu, switches back to the
plain ones; `--plain-dirt` starts that way.

- `src/detail.rs` turns the height field into fine heights and colours: the
  arcade's specks as set-in stones, pebbles, cracks, broken tunnel edges with
  crumbs at their foot, stones in the walls, roots, and soft shade. Where
  tunnels are never changes, and the game never reads any of it. After
  digging, only the 8x8 blocks around the change are worked out again.
- `src/boulder.rs` makes the rocks: three shapes, whole, split and rubble.
- `src/crumbs.rs` throws dirt when a tunnel gets longer, and bits off rocks
  that rock, fall or break.
- `src/light.rs` has the shadows of characters and rocks, the light Dig Dug
  carries, and the glow of fire. Only the ground is lit by his light; the
  characters keep their colours, apart from the glow of fire.
- The graphics card and the processor draw from the same heights, colours and
  lights. Far away the card leaves out bumps too small to see and uses
  smaller copies of the colours.

To look at it without ROMs, on a made-up level:

```powershell
cargo run --locked --release --example terrain_preview -- screenshots\terrain
cargo run --locked --release --example terrain_preview -- screenshots\terrain-plain plain
```

## Menu and controllers

Esc, or Back on a controller, opens a menu over any view and pauses the game.
It changes the view, picture, sound, lives, difficulty and controls. Changes
are kept in `digdug-settings.txt`, in the folder the game runs in
(`--settings FILE` uses another). Command-line options win over it. Lives and
difficulty are the cabinet's own switches, so they count from the next new
game started from the menu, or with Start on a controller.

| Controller | Does |
|---|---|
| D-pad or left stick | Move |
| A, X or right trigger | Pump |
| LB / RB | Previous / next view |
| Right stick up / down | Zoom |
| Right stick left / right | Turn the voxel camera |
| Click right stick | Change the voxel camera |
| Y | Small map |
| Start | Begin a game (coin included), or pause |
| Back | Menu |

Buttons are named as on an Xbox controller; PlayStation and Nintendo ones
match by position. Quit from the menu: Esc no longer closes the game. F11
switches full screen.
