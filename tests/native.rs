//! Plays the game beside the one it was rewritten from, and looks for any
//! difference. Needs your ROMs in `roms/extracted`.
use digdug_re::decomp::decomp_cpu2_nmi_audio_tick;
use digdug_re::hardware::DigDugMachine;
use digdug_re::native::sound::{Mood, Sounds};
use digdug_re::rom::DigDugRoms;
use digdug_re::z80::{Z80Bus, Z80};
use std::path::Path;

struct Luck(u32);

impl Luck {
    fn next(&mut self, below: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) % below
    }
}

/// Every sound, alone and cutting into others, in every mood.
#[test]
#[ignore = "needs roms/extracted"]
fn the_same_notes() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("roms/extracted");
    let roms = DigDugRoms::load_from_extracted_dir(&folder).unwrap();
    let mut ends = [0u32; 0x16];
    for seed in 1..=40u32 {
        let mut luck = Luck(seed.wrapping_mul(0x9E37_79B9) | 1);
        let mut old = DigDugMachine::new(roms.clone()).bus;
        (0x9A80..0x9B40).for_each(|at| old.write_byte(2, at, 0));
        (0..21).for_each(|i| old.write_byte(2, 0x9B0A + i, roms.cpu2[0x07E7 + usize::from(i)]));
        let mut cpu = Z80::new(2);
        let mut new = Sounds::new(&roms.cpu2);
        let mut mood = Mood::default();
        let often = [6, 40, 300, 1500][seed as usize % 4];
        for tick in 0..60_000 {
            if luck.next(often) == 0 {
                let (sound, on) = (luck.next(0x16) as usize, luck.next(4) as u8);
                new.asked[sound] = on;
                old.write_byte(2, 0x9A80 + sound as u16, on);
            }
            if luck.next(900) == 0 {
                new.coins = 1;
                old.write_byte(2, 0x9B33, 1);
            }
            if luck.next(often * 2) == 0 {
                let mut any = |of| luck.next(of) == 0;
                mood = Mood { demo: any(8), silent_demo: any(3), hit: any(5), dying: any(5), hurry: any(2) };
            }
            old.write_byte(2, 0x8657, u8::from(mood.demo) << 1);
            old.write_byte(2, 0x87CF, u8::from(mood.silent_demo) << 4);
            old.write_byte(2, 0x8646, u8::from(mood.hit));
            old.write_byte(2, 0x8401, u8::from(mood.dying) << 7 | u8::from(mood.hurry) << 5);
            cpu.sp = 0x8B70;
            decomp_cpu2_nmi_audio_tick(&mut cpu, &mut old, &roms);
            let before = new.playing;
            new.play(&roms.cpu2, mood);
            (0..0x16).for_each(|i| ends[i] += u32::from(before[i] && !new.playing[i]));

            let at = format!("seed {seed} tick {tick} {mood:?}");
            for i in 0..0x16u16 {
                assert_eq!(new.asked[usize::from(i)], old.read_byte(2, 0x9A80 + i), "asked {i:X}, {at}");
                assert_eq!(new.playing[usize::from(i)], old.read_byte(2, 0x9A96 + i) != 0, "playing {i:X}, {at}");
            }
            for (i, voice) in new.voices.iter().enumerate() {
                let r = &old.sound_regs;
                let pitch = (0..4).fold(0, |p, n| p | u16::from(r[0x11 + i * 5 + n]) << (4 * n));
                let theirs = (pitch, r[0x15 + i * 5], r[5 + i * 5]);
                assert_eq!((voice.pitch, voice.volume, voice.wave), theirs, "voice {i}, {at}");
            }
        }
    }
    println!("ended: {ends:?}");
}
