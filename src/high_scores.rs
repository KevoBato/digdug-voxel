//! Keeps the cabinet's high scores from one session to the next.
//!
//! The arcade board stores its table in an ER2055 chip that remembers it
//! without power. The game reads and writes that chip itself, so all this does
//! is keep the chip's 64 bytes in a file.
use std::path::{Path, PathBuf};

pub const FILE: &str = "digdug-highscores.bin";

/// Five scores of three bytes each, two decimal digits to a byte.
const SCORE_BYTES: usize = 15;

pub struct HighScores {
    file: PathBuf,
    saved: [u8; 64],
}

fn read(bytes: &[u8]) -> Option<[u8; 64]> {
    let chip: [u8; 64] = bytes.try_into().ok()?;
    let digits = |b: &u8| b & 0x0F <= 9 && b >> 4 <= 9;
    chip[..SCORE_BYTES].iter().all(digits).then_some(chip)
}

impl HighScores {
    /// Reads the scores in `file`. Without any, the chip is blank and the
    /// game fills in its own table when it starts. A damaged file is renamed
    /// rather than written over.
    pub fn open(file: &Path) -> Self {
        let saved = std::fs::read(file).ok().and_then(|bytes| {
            let chip = read(&bytes);
            if chip.is_none() {
                let aside = file.with_extension("bad");
                eprintln!("digdug: the high scores can't be read; moving them to {}", aside.display());
                let _ = std::fs::rename(file, aside);
            }
            chip
        });
        Self { file: file.to_path_buf(), saved: saved.unwrap_or([0; 64]) }
    }

    pub fn chip(&self) -> [u8; 64] {
        self.saved
    }

    /// Writes the scores if the game has changed them. Call after each tick:
    /// it costs one comparison when nothing has. The old file is only
    /// replaced once the new one is complete.
    pub fn keep(&mut self, chip: &[u8; 64]) {
        if *chip == self.saved {
            return;
        }
        self.saved = *chip;
        let part = self.file.with_extension("new");
        let done = std::fs::write(&part, chip).and_then(|()| std::fs::rename(&part, &self.file));
        if let Err(e) = done {
            eprintln!("digdug: couldn't save the high scores: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decomp::decomp_cpu1_service_earom_highscore_io;
    use crate::hardware::DigDugBus;
    use crate::z80::{Z80, Z80Bus};

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("digdug-scores-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Has the translated high-score routine carry out `command`. The table of
    /// its commands is in the ROMs, so a made-up one stands in for it.
    fn command(bus: &mut DigDugBus, routine: u16) {
        let mut roms = crate::test_support::roms(&[]);
        roms.cpu1[0x1DF8..0x1DFA].copy_from_slice(&routine.to_le_bytes());
        bus.roms = std::sync::Arc::new(roms);
        let mut cpu = Z80::new(1);
        cpu.sp = 0x9A80;
        bus.write_byte(1, 0x9B3D, 1);
        decomp_cpu1_service_earom_highscore_io(&mut cpu, bus);
        assert_eq!(bus.read_byte(1, 0x9B3D), 0, "the command finished");
    }

    #[test]
    fn a_table_the_game_saves_is_there_for_the_next_session() {
        let folder = folder("kept");
        let file = folder.join(FILE);
        let table: [u8; 0x25] = std::array::from_fn(|i| if i < SCORE_BYTES { 0x90 + i as u8 % 10 } else { i as u8 });

        let mut scores = HighScores::open(&file);
        assert_eq!(scores.chip(), [0; 64]);
        let mut bus = DigDugBus::new(crate::test_support::roms(&[]));
        bus.shared_ram[0x9A0..0x9A0 + 0x25].copy_from_slice(&table);
        command(&mut bus, 0x1E6F); // Table to chip.
        scores.keep(&bus.earom);

        let mut bus = DigDugBus::new(crate::test_support::roms(&[]));
        bus.earom = HighScores::open(&file).chip();
        command(&mut bus, 0x1E3A); // Chip to table.
        assert_eq!(bus.shared_ram[0x9A0..0x9A0 + 0x25], table);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "nothing else is left behind");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn unchanged_scores_are_not_written_again() {
        let folder = folder("same");
        let file = folder.join(FILE);
        let mut scores = HighScores::open(&file);
        scores.keep(&[0; 64]);
        assert!(!file.exists());
        scores.keep(&[1; 64]);
        std::fs::remove_file(&file).unwrap();
        scores.keep(&[1; 64]);
        assert!(!file.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let folder = folder("bad");
        let file = folder.join(FILE);
        for bad in [vec![0; 63], vec![0xFF; 64]] {
            std::fs::write(&file, &bad).unwrap();
            assert_eq!(HighScores::open(&file).chip(), [0; 64]);
            assert!(!file.exists());
            assert_eq!(std::fs::read(file.with_extension("bad")).unwrap(), bad);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
