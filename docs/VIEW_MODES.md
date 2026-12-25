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
| T | First- and third-person controls: turn-style or screen-direction |
| --fullscreen | Borderless fullscreen at the monitor size (from the voxel branch) |

Turn controls (first- and third-person): Up = walk forward, Down = turn around, Left/Right =
turn. Hold a turn key until Dig Dug reaches the next grid line, just like the
arcade joystick.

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

The 3D views draw at the window size up to 1920x1080. Add `--3d-4k` to allow
up to 3840x2160; the CPU renderer is several times slower there.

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

## Voxel figures

In the 3D views every sprite is drawn as a chunky 3D-pixel figure built from
its own picture (each animation frame and facing, for Dig Dug, Pookas,
Fygars, rocks, vegetables, the hose and fire): each pixel becomes a column of
cubes. Each part gets a rounded cross-section, so a body is about as deep as
it is wide while a one-pixel arm, arrow or tail stays two cubes thin. Holes
closed in by the art are filled dark. Eyes, mouths and other small marks
inside the figure stand one cube out on the front; the back shows the same
picture without them, so a figure keeps its colours from behind. Figures are
drawn at 90% of the cut-out size so they fit inside the tunnel, stand on the
tunnel floor, and sit half sunk when out in the dirt. Models are built once
per picture and cached.

- Voxel overview and follow: figures keep one facing, so turning the camera
  (Q/E) shows their sides and backs. Rocks are figures too.
- Third person: Dig Dug faces where he walks, so the camera sees his back;
  the others face the camera.
- First person: figures face the camera, kept a little way off when close.
- V switches between voxel figures and the flat cut-outs; `--flat-sprites`
  starts with the cut-outs.

