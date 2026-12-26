//! Plays the game beside the one it was rewritten from, and looks for any
//! difference. Needs your ROMs in `roms/extracted`.
#![cfg(feature = "check")]
use digdug_re::decomp::{decomp_cpu2_nmi_audio_tick, step_human_cpu0, step_human_cpu1, DecompStats};
use digdug_re::hardware::{DigDugBus, DigDugMachine};
use digdug_re::native::sound::{Mood, Sounds};
use digdug_re::native::{Controls, Rules, Stick, Tables, World};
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

/// The old game, played one part after the other.
struct Old {
    bus: DigDugBus,
    cpus: [Z80; 2],
    roms: std::sync::Arc<DigDugRoms>,
}

const BACK: u16 = 0x3FFF;

impl Old {
    fn new(roms: &DigDugRoms) -> Self {
        let bus = DigDugMachine::new(roms.clone()).bus;
        let mut old = Old { roms: bus.roms.clone(), bus, cpus: [Z80::new(0), Z80::new(1)] };
        (0x8000..0x8400).for_each(|at| old.bus.write_byte(0, at, 0x7F));
        old.cpus[0].pc = 0x011C;
        old.cpus[1].sp = 0x9A80;
        let mut steps = 0;
        (0x9A80..0x9B40).for_each(|at| old.bus.write_byte(2, at, 0));
        (0..21).for_each(|i| old.bus.write_byte(2, 0x9B0A + i, roms.cpu2[0x07E7 + usize::from(i)]));
        while old.cpus[0].pc != 0x0238 {
            old.step(0);
            steps += 1;
            assert!(steps < 400_000, "stuck starting at {:04X}, sp {:04X}", old.cpus[0].pc, old.cpus[0].sp);
        }
        old
    }

    fn step(&mut self, n: usize) {
        let (cpu, bus, stats) = (&mut self.cpus[n], &mut self.bus, &mut DecompStats::new());
        match n {
            0 => step_human_cpu0(cpu, bus, &self.roms, stats),
            _ => step_human_cpu1(cpu, bus, &self.roms, stats),
        };
    }

    /// Runs what an interrupt would, to its end.
    fn call(&mut self, n: usize, at: u16) {
        let kept = self.cpus[n].clone();
        let mut cpu = kept.clone();
        cpu.push(&mut self.bus, BACK);
        cpu.pc = at;
        self.cpus[n] = cpu;
        let mut steps = 0;
        while self.cpus[n].pc != BACK {
            self.step(n);
            steps += 1;
            assert!(steps < 200_000, "stuck at {:04X}", self.cpus[n].pc);
        }
        self.cpus[n] = kept;
    }

    fn tick(&mut self, credits: u8, stick: Stick) {
        let raw = 0xC0 | u8::from(!stick.held) << 5 | u8::from(!stick.fire) << 4 | stick.way;
        let bus = &mut self.bus;
        bus.write_byte(0, 0x85A7, credits / 10 << 4 | credits % 10);
        bus.write_byte(0, 0x85A8, raw);
        bus.write_byte(0, 0x85A9, raw);
        bus.write_byte(0, 0x87CE, 0x99);
        bus.write_byte(0, 0x87CF, 0x24);
        bus.write_word(0, 0x8900, 0x8800);
        bus.write_word(0, 0x8902, 0x8800);
        self.call(0, 0x0280);
        self.call(1, 0x0080);
        for _ in 0..120 {
            self.step(0);
            // The chip that keeps the scores is always ready.
            self.bus.write_byte(0, 0x9B3D, 0);
        }
    }

    fn play_sounds(&mut self) {
        let mut cpu = Z80::new(2);
        cpu.sp = 0x8B70;
        decomp_cpu2_nmi_audio_tick(&mut cpu, &mut self.bus, &self.roms);
    }

    /// Pitch, volume and wave of the three voices.
    fn voices(&self) -> [(u16, u8, u8); 3] {
        let r = &self.bus.sound_regs;
        std::array::from_fn(|i| {
            let pitch = (0..4).fold(0, |p, n| p | u16::from(r[0x11 + i * 5 + n]) << (4 * n));
            (pitch, r[0x15 + i * 5], r[5 + i * 5])
        })
    }
}

fn number(name: &str, or: u32) -> u32 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(or)
}

/// Made-up players from the title on: every tick, everything is the same.
#[test]
#[ignore = "needs roms/extracted"]
fn the_same_game() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("roms/extracted");
    let roms = DigDugRoms::load_from_extracted_dir(&folder).unwrap();
    let tables = std::sync::Arc::new(Tables::new(&roms));
    let first = number("SEED", 1);
    for seed in first..first + number("COUNT", 1) {
        let mut luck = Luck(seed.wrapping_mul(0x9E37_79B9) | 1);
        let mut old = Old::new(&roms);
        let mut new = World::new(tables.clone(), Rules { pause: 0, ..Rules::default() });
        let start = 5 + luck.next(400);
        let (mut credits, mut stick, mut before) = (0u8, Stick::default(), Vec::new());
        let (mut played, mut best, mut far) = (0, 0, 0);
        for tick in 0..number("TICKS", 20_000) {
            if tick >= start && !new.playing {
                if credits == 0 && luck.next(60) == 0 {
                    credits = 2;
                } else if credits > 0 && luck.next(90) == 0 {
                    credits -= 1 + luck.next(2).min(u32::from(credits) - 1) as u8;
                }
            }
            if luck.next(14) == 0 {
                stick.way = [0, 2, 4, 6, 8][luck.next(5) as usize];
            }
            let held = if stick.held { luck.next(8) != 0 } else { luck.next(12) == 0 };
            stick.fire = held && !stick.held;
            stick.held = held;
            old.tick(credits, stick);
            new.tick(Controls { credits, stick });
            let memory = new.as_memory();
            let wrong: Vec<_> = memory.iter().filter(|(at, mask, byte, _)| old.bus.read_byte(0, *at) & mask != *byte).collect();
            if !wrong.is_empty() {
                for (at, mask, byte, name) in wrong.iter().take(24) {
                    let was = before.iter().find(|(a, m, _, _): &&(u16, u8, u8, String)| (a, m) == (at, mask)).map(|w| w.2);
                    println!("{at:04X} {name}: ours {byte:02X}, theirs {:02X}, before {was:02X?}", old.bus.read_byte(0, *at) & mask);
                }
                panic!("seed {seed} tick {tick}: {} differ, {credits} credits, {stick:?}", wrong.len());
            }
            assert_eq!(new.latch(), old.bus.video_latch & 0x3B, "backdrop, seed {seed} tick {tick}");
            before = memory;
            for _ in 0..2 {
                old.play_sounds();
                new.play_sounds();
                let ours: Vec<_> = new.sounds.voices.iter().map(|v| (v.pitch, v.volume, v.wave)).collect();
                assert_eq!(ours, old.voices(), "voices, seed {seed} tick {tick}");
            }
            played += u32::from(new.playing);
            (best, far) = (best.max(new.players[0].score.max(new.players[1].score)), far.max(new.players[0].round));
        }
        println!("seed {seed}: played {played} ticks, up to round {far} and {best} points");
    }
}
