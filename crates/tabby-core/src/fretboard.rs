//! The fretboard shown under the tab (as Chippy shows one): a guitar's
//! neck with the notes of the bar playing on it, the ones sounding lit and
//! the rest of the bar's dimmed, each named.

use tablature::doc::{Document, Performance};

/// The neck at a moment: the cursor's track, the bar playing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    /// String names, lowest first.
    pub strings: Vec<String>,
    /// How many frets to draw (the highest fret the track uses, 12 to 36).
    pub frets: u8,
    pub dots: Vec<Dot>,
}

/// A note on the neck: sounding now, or (dimmed) played elsewhere in the
/// same bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Dot {
    /// 0 is the lowest string.
    pub string: u8,
    pub fret: u8,
    /// "Bb".
    pub name: String,
    pub now: bool,
}

const NAMES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];

/// A note's name as a guitarist reads it, without its octave: sharps for
/// F# and C#, flats for the others ("Bb", "Eb").
pub fn note_name(key: u8) -> &'static str {
    NAMES[key as usize % 12]
}

/// Track `track` on the neck at `ms`: the notes of the bar played then
/// (this time round, with repeats), those sounding at `ms` lit. None for a
/// drum track, or one that isn't there.
pub fn board(doc: &Document, perf: &Performance, track: usize, ms: f64) -> Option<Board> {
    let t = doc.tracks.get(track)?;
    if t.drums || t.strings.is_empty() {
        return None;
    }
    let mut strings: Vec<String> = t
        .strings
        .iter()
        .map(|&k| note_name(k).to_string())
        .collect();
    // The top string lower-case where it is named as the bottom one ("e").
    if strings.len() > 1 && strings[0] == strings[strings.len() - 1] {
        let last = strings.len() - 1;
        strings[last] = strings[last].to_lowercase();
    }
    let highest = t
        .bars
        .iter()
        .flat_map(|b| b.voices.iter().flatten())
        .flat_map(|b| b.notes.iter())
        .map(|n| n.fret)
        .max()
        .unwrap_or(0);
    let mut out = Board {
        strings,
        frets: highest.clamp(12, 36),
        dots: Vec::new(),
    };
    // The bar playing (the first before the song starts, the last after).
    let bar = match perf.bar_at(ms) {
        Some(i) => perf.bars.get(i),
        None => perf.bars.first(),
    };
    let Some(bar) = bar else { return Some(out) };
    for b in perf.beats.iter().filter(|b| {
        b.track == track && b.start_ms >= bar.start_ms - 0.5 && b.start_ms < bar.end_ms - 0.5
    }) {
        let Some(beat) = t
            .bars
            .get(b.measure)
            .and_then(|m| m.voices.get(b.voice))
            .and_then(|v| v.get(b.beat))
        else {
            continue;
        };
        let now = ms >= b.start_ms && ms < b.end_ms;
        for n in &beat.notes {
            if (n.string as usize) >= t.strings.len() || n.fret > out.frets {
                continue;
            }
            match out
                .dots
                .iter_mut()
                .find(|d| d.string == n.string && d.fret == n.fret)
            {
                Some(d) => d.now |= now,
                None => out.dots.push(Dot {
                    string: n.string,
                    fret: n.fret,
                    name: note_name(t.key_of(n)).to_string(),
                    now,
                }),
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tablature::doc::{perform, Beat, Duration, Note};

    #[test]
    fn shows_the_bar_playing() {
        let mut d = Document::new();
        let q = Duration::new(4);
        let bar = &mut d.tracks[0].bars[0];
        bar.voices[0] = vec![
            Beat {
                dur: q,
                notes: vec![Note::new(0, 3)],
                ..Default::default()
            },
            Beat {
                dur: q,
                notes: vec![Note::new(1, 0), Note::new(2, 2)],
                ..Default::default()
            },
            Beat::rest(q),
            Beat::rest(q),
        ];
        let perf = perform(&d);
        let b = board(&d, &perf, 0, 1.0).unwrap();
        assert_eq!(b.strings, ["E", "A", "D", "G", "B", "e"]);
        assert_eq!(b.frets, 12);
        assert_eq!(b.dots.len(), 3);
        let g = b.dots.iter().find(|d| d.string == 0).unwrap();
        assert_eq!((g.name.as_str(), g.fret, g.now), ("G", 3, true));
        let a = b.dots.iter().find(|d| d.string == 1).unwrap();
        assert_eq!((a.name.as_str(), a.now), ("A", false));
    }

    #[test]
    fn the_neck_is_as_long_as_the_notes_need() {
        let mut d = Document::new();
        for (fret, frets, dots) in [(3, 12, 1), (15, 15, 1), (27, 27, 1), (90, 36, 0)] {
            d.tracks[0].bars[0].voices[0] = vec![Beat {
                dur: Duration::new(1),
                notes: vec![Note::new(5, fret)],
                ..Default::default()
            }];
            let b = board(&d, &perform(&d), 0, 1.0).unwrap();
            assert_eq!((b.frets, b.dots.len()), (frets, dots), "fret {fret}");
        }
    }
}
