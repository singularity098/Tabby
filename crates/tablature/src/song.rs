//! Songs read from tab files (Guitar Pro, MusicXML, Power Tab, TablEdit): their parts as notes in
//! milliseconds, each note on the string the file puts it on, and the bars
//! they fall in.
//!
//! Files are read into a [`crate::doc::Document`] (the tab as written) and
//! played through into a [`Song`] ([`crate::doc::Document::to_song`]).

use std::fmt;

use crate::meter::Meter;
use crate::Part;

/// A tab file that can't be read.
#[derive(Clone, Debug, PartialEq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error(msg.into()))
}

/// The extensions of the tab files [`read`] knows.
pub const EXTENSIONS: &[&str] = &[
    "gp3", "gp4", "gp5", "gpx", "gp", "musicxml", "mxl", "ptb", "gtp", "tef",
];

/// A song read from a tab file.
#[derive(Clone, Debug, Default)]
pub struct Song {
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub album: String,
    /// Who wrote the words, and the music.
    pub words: String,
    pub music: String,
    pub copyright: String,
    /// Who wrote the tab out.
    pub tab_by: String,
    /// Instructions and notes in the file.
    pub comments: Vec<String>,
    /// "Guitar Pro 5", "MusicXML"...
    pub format: String,
    /// One part per track of the file that has notes, with the strings it
    /// is written for and where each note is played.
    pub parts: Vec<Part>,
    /// The bars as played (repeats written out), from the file.
    pub meter: Meter,
}

impl Song {
    /// When the music ends: the end of the last bar, or of the last note if
    /// that rings on past it.
    pub fn end_ms(&self) -> f64 {
        self.parts
            .iter()
            .flat_map(|p| p.notes.iter())
            .map(|n| n.start_ms + n.dur_ms)
            .fold(self.meter.end_ms, f64::max)
    }
}

/// Reads the tab file called `name` (its extension says how).
pub fn read(name: &str, data: &[u8]) -> Result<Song> {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "gp3" | "gp4" | "gp5" | "gpx" | "gp" | "musicxml" | "mxl" | "ptb" | "gtp" | "tef" => {
            Ok(crate::doc::read(name, data)?.to_song())
        }
        _ => err(format!("can't read .{ext} files as tab")),
    }
}

// ------------------------------------------------- what the readers give

/// A bar as written.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Measure {
    pub sig: (u8, u8),
    /// A repeat starts here.
    pub repeat_open: bool,
    /// A repeat ends here, going back this many times (0: none).
    pub repeat_close: u32,
    /// Alternate ending: the passes through the repeat this bar is played
    /// on, as bits (1 the first pass); 0 on every pass.
    pub endings: u32,
}

#[cfg(test)]
impl Measure {
    pub fn new(sig: (u8, u8)) -> Measure {
        Measure {
            sig,
            repeat_open: false,
            repeat_close: 0,
            endings: 0,
        }
    }
}

/// The most bars a song can play through (repeats included), so a file
/// whose repeats never end still ends.
const MAX_PLAYED: usize = 20_000;

/// The order the bars are played in: repeats taken as often as they ask,
/// the alternate ending of each pass in its place.
pub(crate) fn play_order(measures: &[Measure]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut pass = 1u32;
    let mut i = 0;
    while i < measures.len() && out.len() < MAX_PLAYED {
        let m = &measures[i];
        if m.repeat_open && i != start {
            start = i;
            pass = 1;
        }
        if m.endings != 0 && pass <= 32 && m.endings & (1 << (pass - 1)) == 0 {
            // Another pass's ending. The last ending of a repeat played
            // through ends it, so it stops being one.
            i += 1;
            continue;
        }
        out.push(i);
        if m.repeat_close > 0 && pass <= m.repeat_close {
            pass += 1;
            i = start;
            continue;
        }
        if m.repeat_close > 0 {
            start = i + 1;
            pass = 1;
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(open: bool, close: u32, endings: u32) -> Measure {
        Measure {
            repeat_open: open,
            repeat_close: close,
            endings,
            ..Measure::new((4, 4))
        }
    }

    #[test]
    fn plays_repeats_and_endings() {
        // 0 |: 1 2 :| 3
        let ms = [
            m(false, 0, 0),
            m(true, 0, 0),
            m(false, 1, 0),
            m(false, 0, 0),
        ];
        assert_eq!(play_order(&ms), vec![0, 1, 2, 1, 2, 3]);
        // |: 0 [1. 1 :| [2. 2 ] 3
        let ms = [
            m(true, 0, 0),
            m(false, 1, 0b01),
            m(false, 0, 0b10),
            m(false, 0, 0),
        ];
        assert_eq!(play_order(&ms), vec![0, 1, 0, 2, 3]);
        // A repeat with no start goes back to the beginning; played three
        // times.
        let ms = [m(false, 0, 0), m(false, 2, 0), m(false, 0, 0)];
        assert_eq!(play_order(&ms), vec![0, 1, 0, 1, 0, 1, 2]);
    }
}
