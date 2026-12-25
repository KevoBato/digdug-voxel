//! Needs the user's own ROMs. The dumped art goes to a temporary folder and is deleted.
use digdug_re::display::{DisplayOptions, WidePresenter};
use digdug_re::hardware::DigDugMachine;
use digdug_re::rom::DigDugRoms;
use digdug_re::texture_pack::dump_art;
use digdug_re::video::{render_arcade_frame, ARCADE_HEIGHT, ARCADE_WIDTH};
use std::path::Path;

#[test]
#[ignore = "requires user-supplied Dig Dug Rev 2 ROMs; run with --include-ignored"]
fn original_art_as_a_pack_draws_the_original_picture() {
    let roms = DigDugRoms::load_from_extracted_dir(Path::new("roms/extracted")).unwrap();
    let folder = std::env::temp_dir().join(format!("digdug-pack-{}", std::process::id()));
    dump_art(&roms, &folder).unwrap();
    // Without the whole pictures, the single tiles and sprites must give the same result.
    let parts = folder.with_extension("parts");
    for kind in ["char", "dirt", "sprite"] {
        std::fs::create_dir_all(parts.join(kind)).unwrap();
        for file in std::fs::read_dir(folder.join(kind)).unwrap().flatten() {
            std::fs::copy(file.path(), parts.join(kind).join(file.file_name())).unwrap();
        }
    }
    let presenter = |pack: Option<&Path>| {
        WidePresenter::from_options(&DisplayOptions { texture_pack: pack.map(Into::into), ..Default::default() }).unwrap()
    };
    let mut views = [presenter(Some(&folder)), presenter(Some(&parts))];
    let mut original = presenter(None);

    let mut machine = DigDugMachine::new_unbooted(roms);
    let script = include_str!("../tools/mame/pump_interaction.txt");
    let mut presses = script.lines().filter_map(|line| {
        let (buttons, frames) = line.split('#').next()?.trim().split_once(char::is_whitespace)?;
        Some((u8::from_str_radix(buttons, 16).ok()?, frames.trim().parse::<usize>().ok()?))
    }).flat_map(|(buttons, frames)| std::iter::repeat_n(buttons, frames));
    let mut arcade = Box::new([0; ARCADE_WIDTH * ARCADE_HEIGHT]);
    let mut result = Ok(());
    for frame in 1..=1500 {
        machine.bus.buttons = if frame < 200 { 0 } else { presses.next().unwrap_or(0) };
        machine.run_frame();
        if frame % 7 != 0 {
            continue;
        }
        render_arcade_frame(&machine.bus.shared_ram, machine.bus.video_latch, &machine.bus.roms, &mut arcade);
        let expected = original.present(&machine, &arcade, 1280, 720).to_vec();
        for (view, name) in views.iter_mut().zip(["whole", "parts"]) {
            if view.present(&machine, &arcade, 1280, 720) != expected {
                result = Err(format!("{name} pack differs at frame {frame}"));
            }
        }
    }
    for used in [&folder, &parts] {
        std::fs::remove_dir_all(used).unwrap();
    }
    result.unwrap();
}
