//! Keeps the best scores from one session to the next, in
//! `digdug-highscores.txt` beside the settings: a line for each of the five
//! places with its score, round and name.
use std::path::{Path, PathBuf};

use crate::native::Entry;

pub const FILE: &str = "digdug-highscores.txt";

/// What a name can be made of, as its tiles from `FIRST_TILE` on. A space is
/// written as a line, so that it shows.
const LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ!.'_";
const FIRST_TILE: u8 = 0x10;
const MOST_POINTS: u32 = 999_999;

fn to_text(best: &[Entry; 5]) -> String {
    let letter = |tile: u8| {
        let at = (tile & 0x3F).checked_sub(FIRST_TILE).map(usize::from);
        char::from(*at.and_then(|at| LETTERS.get(at)).unwrap_or(&b'_'))
    };
    best.iter().map(|e| format!("{} {} {}\n", e.score, e.round, e.name.map(letter).iter().collect::<String>())).collect()
}

/// Five places in order, or nothing.
fn parse(text: &str) -> Option<[Entry; 5]> {
    let entry = |line: &str| {
        let mut parts = line.split_whitespace();
        let score = parts.next()?.parse().ok().filter(|s| *s <= MOST_POINTS)?;
        let round = parts.next()?.parse().ok()?;
        let name: [u8; 3] = parts.next()?.as_bytes().try_into().ok()?;
        let mut tiles = [0; 3];
        for (tile, letter) in tiles.iter_mut().zip(name) {
            *tile = FIRST_TILE + LETTERS.iter().position(|l| *l == letter)? as u8;
        }
        parts.next().is_none().then_some(Entry { score, name: tiles, round })
    };
    let best: Vec<Entry> = text.lines().filter(|l| !l.trim().is_empty()).map(entry).collect::<Option<_>>()?;
    let best: [Entry; 5] = best.try_into().ok()?;
    best.is_sorted_by(|a, b| a.score >= b.score).then_some(best)
}

pub struct HighScores {
    file: PathBuf,
    saved: Option<[Entry; 5]>,
}

impl HighScores {
    /// Reads the scores in `file`. One that can't be read is renamed rather
    /// than written over.
    pub fn open(file: &Path) -> Self {
        let bytes = std::fs::read(file).ok();
        let saved = bytes.as_deref().and_then(|b| parse(std::str::from_utf8(b).ok()?));
        if bytes.is_some() && saved.is_none() {
            let aside = file.with_extension("bad");
            eprintln!("digdug: the high scores can't be read; moving them to {}", aside.display());
            let _ = std::fs::rename(file, aside);
        }
        Self { file: file.to_path_buf(), saved }
    }

    /// The scores from before, if there are any.
    pub fn best(&self) -> Option<[Entry; 5]> {
        self.saved
    }

    /// Writes the scores if they have changed. Call it after each tick: it
    /// costs one comparison when they have not. The old file is only
    /// replaced once the new one is complete.
    pub fn keep(&mut self, best: &[Entry; 5]) {
        if self.saved.as_ref() == Some(best) {
            return;
        }
        self.saved = Some(*best);
        let part = self.file.with_extension("new");
        let done = std::fs::write(&part, to_text(best)).and_then(|()| std::fs::rename(&part, &self.file));
        if let Err(e) = done {
            eprintln!("digdug: couldn't save the high scores: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "54320 7 DIG\n10000 1 A_.\n9000 1 1!'\n8000 1 ___\n0 0 ZZZ\n";

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("digdug-scores-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn scores_are_there_for_the_next_session() {
        let folder = folder("kept");
        let file = folder.join(FILE);
        let mut scores = HighScores::open(&file);
        assert_eq!(scores.best(), None);
        let best = parse(TEXT).unwrap();
        // D, I and G, where A is tile 0x1A.
        assert_eq!(best[0], Entry { score: 54_320, name: [0x1D, 0x22, 0x20], round: 7 });
        scores.keep(&best);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), TEXT);
        assert_eq!(HighScores::open(&file).best(), Some(best));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "nothing else is left behind");
        // The same scores are not written again.
        std::fs::remove_file(&file).unwrap();
        scores.keep(&best);
        assert!(!file.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_that_makes_no_sense_is_set_aside() {
        let folder = folder("bad");
        let file = folder.join(FILE);
        let bad = [
            "", "54320 7 DIG\n", "one 7 DIG\n1 1 AAA\n1 1 AAA\n1 1 AAA\n1 1 AAA\n",
            "1 7 DIG\n2 1 AAA\n1 1 AAA\n1 1 AAA\n1 1 AAA\n", "1000000 7 DIG\n1 1 AAA\n1 1 AAA\n1 1 AAA\n1 1 AAA\n",
            "9 7 dig\n1 1 AAA\n1 1 AAA\n1 1 AAA\n1 1 AAA\n",
        ];
        for text in bad {
            std::fs::write(&file, text).unwrap();
            assert_eq!(HighScores::open(&file).best(), None, "{text:?}");
            assert!(!file.exists());
            assert_eq!(std::fs::read_to_string(file.with_extension("bad")).unwrap(), text);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
