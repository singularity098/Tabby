//! Reading Guitar Pro 3, 4 and 5 files (`.gp3`, `.gp4`, `.gp5`) as a
//! [`Song`]: read into a [`crate::doc::Document`] (with every effect),
//! then played through.

use crate::song::{Result, Song};

#[cfg(test)]
use crate::doc::gp_read::version;

/// Reads a Guitar Pro 3, 4 or 5 file.
pub fn read(data: &[u8]) -> Result<Song> {
    let mut d = crate::doc::gp_read::read(data)?;
    d.normalize();
    Ok(d.to_song())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meter::{beats_in, Bar, Meter};
    use crate::score::{build as score, PartTab};
    use crate::tab::{self, TUNINGS};
    use crate::Note;

    fn note(t: f64, key: u8, dur: f64) -> Note {
        Note {
            start_ms: t,
            dur_ms: dur,
            key,
            velocity: 100,
            legato: false,
        }
    }

    /// Four bars of 4/4 at 120 bpm.
    fn meter() -> Meter {
        let bars = (0..4)
            .map(|b| Bar {
                start_ms: b as f64 * 2000.0,
                beats: (0..beats_in((4, 4)))
                    .map(|k| b as f64 * 2000.0 + k as f64 * 500.0)
                    .collect(),
                sig: (4, 4),
            })
            .collect();
        Meter {
            bars,
            end_ms: 8000.0,
            exact: true,
        }
    }

    #[test]
    fn reads_files_cut_short() {
        let lead: Vec<Note> = (0..8)
            .map(|i| note(i as f64 * 1000.0, 64 + i as u8, 500.0))
            .collect();
        let lt = tab::arrange(&lead, &TUNINGS[0]);
        let s = score(
            "Short",
            &meter(),
            &[PartTab {
                name: "Lead".into(),
                program: 29,
                tuning: &TUNINGS[0],
                tab: &lt,
            }],
        );
        let full = crate::gp5::write(&s);
        // Without the last bar's line break, as some programs save them.
        let song = read(&full[..full.len() - 1]).unwrap();
        assert_eq!(song.meter.bars.len(), 4);
        assert_eq!(song.parts[0].notes.len(), 8);
        // Ending inside the last bar: the three bars before it.
        let song = read(&full[..full.len() - 12]).unwrap();
        assert_eq!(song.meter.bars.len(), 3);
        assert_eq!(song.parts[0].notes.len(), 6);
    }

    #[test]
    fn reads_what_chippy_writes() {
        let lead: Vec<Note> = [64, 67, 69, 71, 72, 74, 76, 79]
            .iter()
            .enumerate()
            .map(|(i, &k)| note(i as f64 * 1000.0, k, 500.0))
            .collect();
        let bass: Vec<Note> = (0..4)
            .map(|i| note(i as f64 * 2000.0, 40 + i as u8 * 2, 1900.0))
            .collect();
        let lt = tab::arrange(&lead, &TUNINGS[0]);
        let bt = tab::arrange(&bass, &TUNINGS[5]);
        let s = score(
            "Round Trip",
            &meter(),
            &[
                PartTab {
                    name: "Lead".into(),
                    program: 29,
                    tuning: &TUNINGS[0],
                    tab: &lt,
                },
                PartTab {
                    name: "Bass".into(),
                    program: 33,
                    tuning: &TUNINGS[5],
                    tab: &bt,
                },
            ],
        );
        let song = read(&crate::gp5::write(&s)).unwrap();
        assert_eq!(song.title, "Round Trip");
        assert_eq!(song.format, "Guitar Pro 5");
        assert_eq!(song.parts.len(), 2);
        assert_eq!(song.meter.bars.len(), 4);
        assert!((song.meter.end_ms - 8000.0).abs() < 1.0);

        let p = &song.parts[0];
        assert_eq!((p.name.as_str(), p.program), ("Lead", 29));
        assert_eq!(p.strings, TUNINGS[0].strings.to_vec());
        let keys: Vec<u8> = p.notes.iter().map(|n| n.key).collect();
        assert_eq!(keys, lead.iter().map(|n| n.key).collect::<Vec<_>>());
        for (n, w) in p.notes.iter().zip(&lead) {
            assert!((n.start_ms - w.start_ms).abs() < 1.0, "{n:?}");
        }
        // On the strings the tab put them on.
        let strings: Vec<Option<u8>> = lt.notes.iter().map(|n| Some(n.string)).collect();
        assert_eq!(p.written, strings);
        let t = tab::written(
            &p.notes,
            &p.written,
            &tab::Tuning::new("", p.strings.clone()),
        )
        .unwrap();
        let frets: Vec<u8> = t.notes.iter().map(|n| n.fret).collect();
        assert_eq!(frets, lt.notes.iter().map(|n| n.fret).collect::<Vec<_>>());

        let b = &song.parts[1];
        assert_eq!(b.strings, TUNINGS[5].strings.to_vec());
        assert_eq!(b.notes.len(), 4);
        // Held most of the bar (rounded to sixteenths).
        assert!(
            (1800.0..=2000.0).contains(&b.notes[0].dur_ms),
            "{:?}",
            b.notes[0]
        );
    }

    /// Writes a Guitar Pro 3 or 4 file, as the format says.
    struct W(Vec<u8>);

    impl W {
        fn u8(&mut self, v: u8) -> &mut Self {
            self.0.push(v);
            self
        }
        fn i32(&mut self, v: i32) -> &mut Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        fn byte_string(&mut self, s: &str, size: usize) -> &mut Self {
            self.u8(s.len() as u8);
            self.0.extend(s.bytes());
            self.0.resize(self.0.len() + size - s.len(), 0);
            self
        }
        fn int_byte_string(&mut self, s: &str) -> &mut Self {
            self.i32(s.len() as i32 + 1).u8(s.len() as u8);
            self.0.extend(s.bytes());
            self
        }
    }

    /// A Guitar Pro 3 or 4 file: a guitar (capo 2) and drums, three bars
    /// of 3/4 at 100 bpm, the second repeated, with a tie, a chord, a
    /// ghost note, a dead note and a change to 200 bpm.
    fn gp34(major: u8) -> Vec<u8> {
        let mut w = W(Vec::new());
        w.byte_string(&format!("FICHIER GUITAR PRO v{major}.00"), 30);
        for s in [
            "Song", "Sub", "Band", "Record", "Words", "(c)", "Tabber", "Play it",
        ] {
            w.int_byte_string(s);
        }
        w.i32(1).int_byte_string("A note");
        w.u8(0); // triplet feel
        if major == 4 {
            w.i32(0);
            for _ in 0..5 {
                w.i32(0).i32(0);
            }
        }
        w.i32(100).i32(0);
        if major == 4 {
            w.u8(0);
        }
        for c in 0..64 {
            w.i32(if c == 0 { 27 } else { 0 });
            w.0.extend([13, 8, 0, 0, 0, 0, 0, 0]);
        }
        w.i32(3).i32(2);
        // Bars: 3/4; one repeated once; one more.
        w.u8(0x03).u8(3).u8(4);
        w.u8(0x04 | 0x08).u8(1);
        w.u8(0x00);
        // Tracks: a guitar on channel 1, capo 2; drums on channel 10.
        w.u8(0).byte_string("Gtr", 40).i32(6);
        for k in [64, 59, 55, 50, 45, 40, 0] {
            w.i32(k);
        }
        w.i32(1).i32(1).i32(2).i32(24).i32(2).i32(0);
        w.u8(1).byte_string("Kit", 40).i32(6);
        for k in [64, 59, 55, 50, 45, 40, 0] {
            w.i32(k);
        }
        w.i32(1).i32(10).i32(10).i32(24).i32(0).i32(0);
        let effects_note = |w: &mut W| {
            // Note effects: a hammer-on (GP3: one byte; GP4: two).
            if major == 3 {
                w.u8(0x02);
            } else {
                w.u8(0x02).u8(0);
            }
        };
        // Bar 1, guitar: a half note, fret 3 on the top string, tied into
        // a quarter; then nothing more.
        w.i32(2);
        w.u8(0x00).u8(0xFF).u8(1 << 6); // half note, top string
        w.u8(0x20 | 0x08).u8(1).u8(3);
        effects_note(&mut w);
        w.u8(0x00).u8(0).u8(1 << 6);
        w.u8(0x20).u8(2).u8(3);
        // Bar 1, drums: a quarter note kick, a dotted half rest.
        w.i32(2);
        w.u8(0x00).u8(0).u8(1 << 1);
        w.u8(0x20).u8(1).u8(36);
        w.u8(0x41).u8(2).u8(0xFF).u8(0);
        // Bar 2, guitar: a chord (strings 5 and 6, frets 2 and 0) as a
        // quarter with a tempo change, a ghost note, a dead note.
        w.i32(3);
        w.u8(0x10).u8(0);
        // Mix table: only the tempo.
        w.u8(0xFF);
        for _ in 0..6 {
            w.u8(0xFF);
        }
        w.i32(200).u8(0);
        if major == 4 {
            w.u8(0);
        }
        w.u8((1 << 2) | (1 << 1));
        w.u8(0x20).u8(1).u8(2);
        w.u8(0x20).u8(1).u8(0);
        w.u8(0x00).u8(0).u8(1 << 6);
        w.u8(0x20 | 0x04 | 0x10).u8(1).u8(4).u8(5);
        w.u8(0x00).u8(0).u8(1 << 6);
        w.u8(0x20).u8(3).u8(0);
        // Bar 2, drums: empty.
        w.i32(0);
        // Bar 3, guitar: a whole-bar rest (dotted half); drums empty.
        w.i32(1);
        w.u8(0x41).u8(2).u8(0xFF).u8(0);
        w.i32(0);
        w.0
    }

    #[test]
    fn reads_guitar_pro_3_and_4() {
        for major in [3, 4] {
            let song = read(&gp34(major)).unwrap();
            assert_eq!(song.format, format!("Guitar Pro {major}"));
            assert_eq!(
                (
                    song.title.as_str(),
                    song.artist.as_str(),
                    song.album.as_str()
                ),
                ("Song", "Band", "Record")
            );
            assert_eq!(song.tab_by, "Tabber");
            assert_eq!(song.comments, vec!["Play it".to_string(), "A note".into()]);
            // 1, 2, 2 (repeated), 3.
            let starts: Vec<f64> = song.meter.bars.iter().map(|b| b.start_ms).collect();
            // 100 bpm: 1800 ms a bar; 200 bpm from bar 2: 900.
            assert_eq!(starts, vec![0.0, 1800.0, 2700.0, 3600.0]);
            assert!(song.meter.bars.iter().all(|b| b.sig == (3, 4)));

            let g = &song.parts[0];
            assert_eq!((g.name.as_str(), g.program, g.capo), ("Gtr", 27, 2));
            assert_eq!(g.strings, vec![42, 47, 52, 57, 61, 66]);
            let got: Vec<(f64, f64, u8, Option<u8>)> = g
                .notes
                .iter()
                .zip(&g.written)
                .map(|(n, s)| (n.start_ms, n.dur_ms, n.key, *s))
                .collect();
            assert_eq!(
                got,
                vec![
                    // Fret 3 on the top string, capo 2: held 1.2 s + 0.6 s.
                    (0.0, 1800.0, 69, Some(5)),
                    // The chord, twice (the bar repeats).
                    (1800.0, 300.0, 42, Some(0)),
                    (1800.0, 300.0, 49, Some(1)),
                    (2100.0, 300.0, 71, Some(5)),
                    (2700.0, 300.0, 42, Some(0)),
                    (2700.0, 300.0, 49, Some(1)),
                    (3000.0, 300.0, 71, Some(5)),
                ]
            );
            // The ghost note is played softer.
            assert!(g.notes[3].velocity < g.notes[2].velocity);

            let d = &song.parts[1];
            assert!(d.drums);
            assert!(d.written.is_empty() && d.strings.is_empty());
            assert_eq!(d.notes.len(), 1);
            assert_eq!(d.notes[0].key, 36);
        }
    }

    #[test]
    fn knows_versions() {
        assert_eq!(version("FICHIER GUITAR PRO v3.00").unwrap(), (3, 0));
        assert_eq!(version("FICHIER GUITAR PRO L4.06").unwrap(), (4, 6));
        assert_eq!(version("FICHIER GUITAR PRO v5.10").unwrap(), (5, 10));
        assert!(version("CLIPBOARD GUITAR PRO 5").is_err());
        assert!(read(b"not a tab file at all, just some words").is_err());
        assert!(read(&gp34(4)[..200]).is_err());
    }
}
