//! Dig Dug, rewritten. With `--features check` the version it came from is
//! built too, to compare it with.
pub mod audio;
pub mod boulder;
pub mod crumbs;
#[cfg(feature = "check")]
pub mod decomp;
#[cfg(feature = "check")]
pub mod disasm;
pub mod detail;
pub mod display;
pub mod figure_files;
pub mod figures;
pub mod frame_clock;
pub mod gpu;
#[cfg(feature = "check")]
pub mod hardware;
pub mod hd;
pub mod hd3d;
#[cfg(any(target_os = "ios", target_os = "android"))]
pub mod ios;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod light;
pub mod menu;
pub mod mobile;
pub mod modes;
#[cfg(feature = "check")]
mod namco51;
pub mod native;
pub mod pad;
#[cfg(feature = "check")]
pub mod player;
pub mod png;
pub mod rom;
pub mod scene;
pub mod scene_dump;
#[cfg(target_os = "linux")]
mod sdl;
pub mod session;
pub mod settings;
pub mod setup_screen;
#[cfg(feature = "check")]
pub mod symbols;
pub mod terrain_mesh;
pub mod texture_pack;
#[cfg(feature = "check")]
pub mod timeline;
#[cfg(feature = "check")]
pub mod timing;
#[cfg(feature = "check")]
pub mod verify;
pub mod video;
#[cfg(feature = "check")]
pub mod z80;
#[cfg(feature = "check")]
pub mod z80_ref;

#[cfg(all(test, feature = "check"))]
mod test_support;
