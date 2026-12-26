//! Tracks merged into one, as Chippy merges a tune's parts: their notes
//! together, in time order, a note both play at once kept once (the
//! louder), fingered afresh on the first track's instrument. Useful for
//! game music, where a tune is often shared between two or three chip
//! channels (a melody passed from one square wave to the other, an echo
//! channel), so no one track has all of it.
//!
//! The notes are taken as they sound (each note's pitch, start and length
//! in the bars), not as written, so effects (bends, slides, hammer-ons)
//! are left behind: the merged track is the notes.

use anyhow::{anyhow, Result};
use tablature::doc::{from_parts, Document, Track, PPQ};
use tablature::meter::{beats_in, Bar as MeterBar, Meter};
use tablature::{Note, Part};

/// Milliseconds a tick lasts on the timeline the notes are put on: a
/// steady 120 beats a minute (the real tempo doesn't matter, as the
/// bars' lengths are what they are put back into).
fn ms_per_tick() -> f64 {
    500.0 / PPQ as f64
}

/// Notes closer together than this count as struck together.
const TOGETHER_MS: f64 = 25.0;

/// The notes of track `i`, as they sound, on the timeline of
/// [`ms_per_tick`]; ties hold the note before them on.
fn notes_of(doc: &Document, i: usize) -> Vec<Note> {
    let t = &doc.tracks[i];
    let k = ms_per_tick();
    let mut out: Vec<Note> = Vec::new();
    let mut bar_start: u32 = 0;
    for (m, head) in doc.measures.iter().enumerate() {
        let Some(bar) = t.bars.get(m) else { break };
        for voice in &bar.voices {
            let mut pos = bar_start;
            for beat in voice {
                // What doesn't fit in the bar isn't played.
                let left = (bar_start + head.ticks()).saturating_sub(pos);
                if left == 0 {
                    break;
                }
                let len = beat.dur.ticks().min(left);
                for n in &beat.notes {
                    if n.fx.dead && !t.drums {
                        continue;
                    }
                    let key = t.key_of(n);
                    let start = pos as f64 * k;
                    let dur = len as f64 * k;
                    if n.tie {
                        // Holds on the same note just before it.
                        if let Some(prev) = out
                            .iter_mut()
                            .rev()
                            .find(|p| p.key == key && (p.start_ms + p.dur_ms - start).abs() < 1.0)
                        {
                            prev.dur_ms += dur;
                            continue;
                        }
                    }
                    out.push(Note {
                        start_ms: start,
                        dur_ms: dur,
                        key,
                        velocity: n.velocity,
                        legato: false,
                    });
                }
                pos += len;
            }
        }
        bar_start += head.ticks();
    }
    out
}

/// Notes from several tracks as one line: in time order, a note struck by
/// two of them at once kept once (the louder, held the longer).
pub fn merge_notes(mut notes: Vec<Note>) -> Vec<Note> {
    notes.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms).then(a.key.cmp(&b.key)));
    let mut out: Vec<Note> = Vec::with_capacity(notes.len());
    for n in notes {
        if let Some(m) = out
            .iter_mut()
            .rev()
            .take_while(|m| n.start_ms - m.start_ms < TOGETHER_MS)
            .find(|m| m.key == n.key)
        {
            let end = (m.start_ms + m.dur_ms).max(n.start_ms + n.dur_ms);
            m.velocity = m.velocity.max(n.velocity);
            m.dur_ms = end - m.start_ms;
            continue;
        }
        out.push(n);
    }
    out
}

/// The song's bars as a meter on the timeline of [`ms_per_tick`], exact.
fn meter_of(doc: &Document) -> Meter {
    let k = ms_per_tick();
    let mut bars = Vec::with_capacity(doc.measures.len());
    let mut start: u32 = 0;
    for head in &doc.measures {
        let len = head.ticks();
        let n = beats_in(head.sig).max(1);
        let s = start as f64 * k;
        let step = len as f64 * k / n as f64;
        bars.push(MeterBar {
            start_ms: s,
            beats: (0..n).map(|b| s + b as f64 * step).collect(),
            sig: head.sig,
        });
        start += len;
    }
    Meter {
        bars,
        end_ms: start as f64 * k,
        exact: true,
    }
}

/// Whether tracks `a` and `b` can be merged: both drums or neither.
pub fn can_merge(doc: &Document, a: usize, b: usize) -> bool {
    match (doc.tracks.get(a), doc.tracks.get(b)) {
        (Some(x), Some(y)) => a != b && x.drums == y.drums,
        _ => false,
    }
}

/// Tracks `sources` (the first one's instrument, name first) merged into
/// one new track, as long as the song.
pub fn merged_track(doc: &Document, sources: &[usize]) -> Result<Track> {
    let Some(&first) = sources.first() else {
        return Err(anyhow!("no tracks to merge"));
    };
    let base = doc
        .tracks
        .get(first)
        .ok_or_else(|| anyhow!("no such track"))?;
    if sources.len() < 2
        || sources
            .iter()
            .any(|&s| !can_merge(doc, first, s) && s != first)
    {
        return Err(anyhow!("drums merge only with drums"));
    }
    let notes = merge_notes(sources.iter().flat_map(|&s| notes_of(doc, s)).collect());
    if notes.is_empty() {
        return Err(anyhow!("those tracks have no notes to merge"));
    }
    let name = sources
        .iter()
        .map(|&s| doc.tracks[s].name.as_str())
        .collect::<Vec<_>>()
        .join(" + ");
    let part = Part {
        name: name.clone(),
        drums: base.drums,
        program: base.program,
        notes,
        // Fingered on the first track's instrument (open strings with
        // the capo counted in).
        strings: if base.drums {
            Vec::new()
        } else {
            base.strings
                .iter()
                .map(|&s| s.saturating_add(base.capo))
                .collect()
        },
        capo: if base.drums { 0 } else { base.capo },
        ..Default::default()
    };
    let made = from_parts(&doc.info.title, &[part], &meter_of(doc));
    let mut t = made
        .tracks
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("the merged notes couldn't be written as tab"))?;
    if t.bars.len() != doc.measures.len() {
        return Err(anyhow!("the merged notes didn't fit the song's bars"));
    }
    t.name = name;
    t.program = base.program;
    t.volume = base.volume;
    t.pan = base.pan;
    t.color = base.color;
    t.frets = base.frets;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tablature::doc::{Beat, Duration, Note as TNote};

    /// A bar of four quarter notes on string `s` at `frets` (0 rests).
    fn bar(s: u8, frets: [u8; 4]) -> tablature::doc::Bar {
        tablature::doc::Bar {
            voices: vec![frets
                .iter()
                .map(|&f| {
                    let mut b = Beat::rest(Duration::new(4));
                    if f > 0 {
                        b.notes.push(TNote::new(s, f));
                    }
                    b
                })
                .collect()],
        }
    }

    #[test]
    fn merges_two_channels() {
        let mut doc = Document::new();
        doc.tracks[0].name = "Square 1".into();
        doc.tracks[0].bars[0] = bar(3, [2, 0, 4, 0]);
        let mut t = Track::guitar("Square 2");
        t.bars = vec![bar(3, [0, 5, 4, 0])];
        doc.tracks.push(t);
        doc.normalize();
        let m = merged_track(&doc, &[0, 1]).unwrap();
        assert_eq!(m.name, "Square 1 + Square 2");
        assert_eq!(m.bars.len(), doc.measures.len());
        // Three notes: the one both play on beat 3 kept once.
        let keys: Vec<u8> = m.bars[0].voices[0]
            .iter()
            .flat_map(|b| b.notes.iter().map(|n| m.key_of(n)))
            .collect();
        let g = &doc.tracks[0];
        let k = |f: u8| g.strings[3] + f;
        assert_eq!(keys, vec![k(2), k(5), k(4)]);
        assert!(!can_merge(&doc, 0, 0));
        doc.tracks.push(Track::drums("Drums"));
        assert!(!can_merge(&doc, 0, 2));
        assert!(merged_track(&doc, &[0, 2]).is_err());
    }
}
