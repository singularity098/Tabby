//! Notes found some other way (a MIDI file, a chiptune's channels) made
//! into a [`Document`]: each part fingered on an instrument
//! ([`crate::tab`]), its notes put in the bars of the meter as note values
//! ([`crate::score`]), and those written as beats.

use super::{
    Bar, Beat, Document, Duration, Info, MeasureHead, Note, Track, BASS, DRUM_STRINGS, STANDARD,
};
use crate::meter::Meter;
use crate::score::{self, PartTab};
use crate::tab::{self, Tab, TabNote, Tuning};
use crate::Part;

/// The instrument a part is fingered on: the strings it was written for,
/// else a bass for bass sounds and low parts, else a guitar.
pub fn tuning_for(p: &Part) -> Vec<u8> {
    if !p.strings.is_empty() {
        return p
            .strings
            .iter()
            .map(|&s| s.saturating_sub(p.capo))
            .collect();
    }
    let low = p.notes.iter().map(|n| n.key).min().unwrap_or(60);
    let mid = {
        let mut k: Vec<u8> = p.notes.iter().map(|n| n.key).collect();
        k.sort_unstable();
        k.get(k.len() / 2).copied().unwrap_or(60)
    };
    if (32..=39).contains(&p.program) || (mid < 45 && low < 40) {
        BASS.to_vec()
    } else {
        STANDARD.to_vec()
    }
}

/// The parts as a document, in the bars of `meter`.
pub fn from_parts(title: &str, parts: &[Part], meter: &Meter) -> Document {
    // Played from 0 ms, as the music is.
    let meter = &meter.from_zero();
    let mut tabs: Vec<(Tab, Tuning, usize)> = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        if p.notes.is_empty() {
            continue;
        }
        if p.drums {
            // A drum's "fret" is its General MIDI key, a chord's hits
            // spread over the six lines.
            let mut notes: Vec<TabNote> = Vec::new();
            let mut sorted = p.notes.clone();
            sorted.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
            let mut chord_start = f64::MIN;
            let mut k = 0u8;
            for n in &sorted {
                if n.start_ms - chord_start > 20.0 {
                    chord_start = n.start_ms;
                    k = 0;
                }
                if k >= 6 {
                    continue;
                }
                notes.push(TabNote {
                    start_ms: n.start_ms,
                    dur_ms: n.dur_ms.min(120.0),
                    string: k,
                    fret: n.key,
                    key: n.key,
                    soft: false,
                    velocity: n.velocity,
                });
                k += 1;
            }
            tabs.push((
                Tab {
                    notes,
                    ..Default::default()
                },
                Tuning::new("Drums", DRUM_STRINGS.to_vec()),
                i,
            ));
            continue;
        }
        let strings = tuning_for(p);
        let open: Vec<u8> = strings.iter().map(|&s| s.saturating_add(p.capo)).collect();
        let tuning = Tuning::new("Written", open.clone());
        let tab = tab::written(&p.notes, &p.written, &tuning)
            .unwrap_or_else(|| tab::arrange(&p.notes, &tuning));
        tabs.push((tab, Tuning::new("Strings", strings), i));
    }
    let part_tabs: Vec<PartTab> = tabs
        .iter()
        .map(|(tab, tuning, i)| PartTab {
            name: parts[*i].name.clone(),
            program: parts[*i].program,
            tuning,
            tab,
        })
        .collect();
    let s = score::build(title, meter, &part_tabs);

    let mut doc = Document {
        info: Info {
            title: title.to_string(),
            ..Default::default()
        },
        tempo: s.heads.first().map_or(120.0, |h| h.bpm.round()),
        measures: Vec::new(),
        tracks: Vec::new(),
        format: String::new(),
    };
    let mut bpm = doc.tempo;
    for h in &s.heads {
        let mut m = MeasureHead::new(h.sig);
        let b = h.bpm.round();
        if (b - bpm).abs() >= 1.0 {
            m.tempo = Some(b);
            bpm = b;
        }
        doc.measures.push(m);
    }
    let factor = super::PPQ / score::DIVISIONS;
    for ((st, (_, _, i)), _) in s.tracks.iter().zip(&tabs).zip(0..) {
        let p = &parts[*i];
        let mut t = if p.drums {
            Track::drums(&p.name)
        } else {
            let mut t = Track::guitar(&p.name);
            t.strings = tuning_for(p);
            t.capo = if p.strings.is_empty() { 0 } else { p.capo };
            t
        };
        t.program = p.program;
        if let Some(v) = p.volume {
            t.volume = v.min(127);
        }
        // A track has one pan: the part's as its first note starts.
        if let Some(n) = p.notes.first() {
            t.pan = p.pan_at(n.start_ms);
        }
        for events in &st.bars {
            let mut voice = Vec::new();
            for e in events {
                let d = Duration {
                    base: e.value.base.max(1),
                    dots: e.value.dotted as u8,
                    tuplet: if e.value.triplet { (3, 2) } else { (1, 1) },
                };
                debug_assert_eq!(d.ticks(), e.value.ticks() * factor);
                let mut beat = Beat::rest(d);
                for n in &e.notes {
                    let mut note = Note::new(n.string, n.fret);
                    note.tie = n.tie_in;
                    note.velocity = n.velocity.clamp(1, 127);
                    beat.notes.push(note);
                }
                beat.notes.sort_by_key(|n| n.string);
                voice.push(beat);
            }
            t.bars.push(Bar {
                voices: vec![voice],
            });
        }
        doc.tracks.push(t);
    }
    if doc.tracks.is_empty() {
        doc.tracks.push(Track::guitar("Guitar"));
    }
    doc.normalize();
    doc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meter::{Bar as MBar, Meter};
    use crate::Note as N;

    #[test]
    fn makes_tab_from_notes() {
        let bars = (0..2)
            .map(|i| MBar {
                start_ms: i as f64 * 2000.0,
                beats: (0..4)
                    .map(|b| i as f64 * 2000.0 + b as f64 * 500.0)
                    .collect(),
                sig: (4, 4),
            })
            .collect();
        let meter = Meter {
            bars,
            end_ms: 4000.0,
            exact: true,
        };
        let n = |t: f64, key: u8| N {
            start_ms: t,
            dur_ms: 480.0,
            key,
            // Each its own: they stay as loud as they were.
            velocity: key + 20,
            legato: false,
        };
        let mut lead = Part::new(
            "Lead",
            29,
            vec![n(0.0, 64), n(500.0, 67), n(1000.0, 69), n(2000.0, 71)],
        );
        lead.pans = vec![(0.0, 30), (1000.0, 90)];
        lead.volume = Some(70);
        let parts = vec![
            lead,
            Part::drums("Drums", vec![n(0.0, 36), n(0.0, 42), n(1000.0, 38)]),
        ];
        let d = from_parts("Song", &parts, &meter);
        assert_eq!(d.measures.len(), 2);
        assert_eq!(d.tracks.len(), 2);
        assert_eq!(d.tempo, 120.0);
        let v = &d.tracks[0].bars[0].voices[0];
        assert_eq!(v[0].dur, Duration::new(4));
        assert_eq!(d.tracks[0].key_of(&v[0].notes[0]), 64);
        assert!(d.tracks[1].drums);
        assert_eq!(d.tracks[1].bars[0].voices[0][0].notes.len(), 2);
        for t in &d.tracks {
            for n in t
                .bars
                .iter()
                .flat_map(|b| &b.voices[0])
                .flat_map(|b| &b.notes)
            {
                assert_eq!(n.velocity, t.key_of(n) + 20);
            }
        }
        let usual = Track::drums("").volume;
        assert_eq!((d.tracks[0].volume, d.tracks[1].volume), (70, usual));
        // Panned as the part starts; the drums in the middle.
        assert_eq!((d.tracks[0].pan, d.tracks[1].pan), (30, 64));
        assert_eq!(parts[0].pan_at(-1.0), 64);
        assert_eq!(parts[0].pan_at(1500.0), 90);
    }
}
