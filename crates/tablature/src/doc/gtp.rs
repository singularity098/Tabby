//! Guitar Pro 1 and 2 files (`.gtp`) read into a [`Document`]: the song's
//! title and author, its tempo and key, the tracks (one in Guitar Pro 1.0
//! to 1.02, eight after) with their tuning and instrument, and the bars
//! with their time signatures, repeats and alternate endings, each beat's
//! notes with the effects these early versions have (vibrato, bends,
//! hammer-ons, slides, harmonics, slapping and tapping...).
//!
//! The layout is the one TuxGuitar reads them with. Chord diagrams and
//! grace notes are read past.

use super::{Bar, Beat, Bend, Document, Duration, Harmonic, Info, MeasureHead, Note, Slide, Track};
use super::{Technique, DYNAMICS, FORTE};
use crate::song::{err, Result};

struct R<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        match self.d.get(self.p..self.p.saturating_add(n)) {
            Some(b) => {
                self.p += n;
                Ok(b)
            }
            None => err(format!("the file ends early (at byte {})", self.p)),
        }
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn i8(&mut self) -> Result<i8> {
        Ok(self.u8()? as i8)
    }

    fn int(&mut self) -> Result<i32> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A string `len` bytes long, Latin-1.
    fn text(&mut self, len: usize) -> Result<String> {
        Ok(self
            .take(len)?
            .iter()
            .map(|&c| super::from_1252(c))
            .collect())
    }

    /// A byte with the length, then the text.
    fn byte_string(&mut self) -> Result<String> {
        let n = self.u8()? as usize;
        self.text(n)
    }

    /// A field: its size in a byte, then a byte with the text's length and
    /// the field (size less one bytes) holding it.
    fn field_string(&mut self) -> Result<String> {
        let size = (self.u8()? as usize).saturating_sub(1);
        let len = self.u8()? as usize;
        let b = self.take(size)?;
        Ok(b[..len.min(size)]
            .iter()
            .map(|&c| super::from_1252(c))
            .collect())
    }
}

/// The version a Guitar Pro 1 or 2 file says it is: 1.00 is 100, 2.21 is
/// 221. None for any other file.
pub fn version(data: &[u8]) -> Option<u32> {
    let n = (*data.first()? as usize).min(30);
    let head = std::str::from_utf8(data.get(1..1 + n)?).ok()?;
    let v = head
        .strip_prefix("FICHIER GUITARE PRO v")
        .or_else(|| head.strip_prefix("FICHIER GUITAR PRO v"))?;
    let (major, minor) = v.split_once('.').unwrap_or((v, "0"));
    let major: u32 = major.parse().ok()?;
    let minor: u32 = minor.parse().ok()?;
    (major == 1 || major == 2).then_some(major * 100 + minor)
}

/// Reads a Guitar Pro 1 or 2 file.
pub fn read(data: &[u8]) -> Result<Document> {
    let Some(v) = version(data) else {
        return err("not a Guitar Pro 1 or 2 file");
    };
    let gp2 = v >= 200;
    let mut r = R { d: data, p: 31 };
    let mut info = Info {
        title: r.field_string()?,
        music: r.field_string()?,
        ..Default::default()
    };
    info.instructions = r.field_string()?;
    let tempo = r.int()?;
    let swing = r.int()? == 1;
    // Guitar Pro 1.03 on: eight tracks, each with its name and mixer.
    let full = gp2 || v >= 103;
    let key = if full { r.int()? } else { 0 };
    let n_tracks = if full { 8 } else { 1 };

    let mut tracks = Vec::with_capacity(n_tracks);
    for i in 0..n_tracks {
        let n = if gp2 || v >= 102 { r.int()? } else { 6 };
        if !(0..=12).contains(&n) {
            return err("a damaged Guitar Pro file (a track with too many strings)");
        }
        let mut strings = Vec::new();
        for _ in 0..n {
            strings.push(r.int()?.clamp(0, 127) as u8);
        }
        strings.reverse();
        let mut t = if i == 7 {
            Track::drums("Drums")
        } else {
            Track::guitar(format!("Track {}", i + 1))
        };
        if !t.drums && !strings.is_empty() {
            t.strings = strings;
        }
        tracks.push(t);
    }
    let n_measures = r.int()?;
    if !(0..=10_000).contains(&n_measures) {
        return err("a damaged Guitar Pro file (too many bars)");
    }
    for t in tracks.iter_mut() {
        t.program = r.int()?.clamp(0, 127) as u8;
        if full {
            let frets = r.int()?;
            t.frets = frets.clamp(0, 36) as u8;
            let name = r.field_string()?;
            if !name.trim().is_empty() {
                t.name = name.trim().to_string();
            }
            t.solo = r.u8()? == 1;
            t.volume = r.int()?.clamp(0, 127) as u8;
            t.pan = r.int()?.clamp(0, 127) as u8;
            r.int()?; // chorus
            r.int()?; // reverb
            let capo = r.int()?;
            t.capo = capo.clamp(0, 24) as u8;
        }
    }
    if full {
        r.take(10)?;
    }

    let mut measures = Vec::with_capacity(n_measures as usize);
    let mut sig = (4, 4);
    // The endings used so far in the current repeat.
    let mut used = 0u32;
    for _ in 0..n_measures {
        let num = r.u8()?;
        let den = r.u8()?;
        if num > 0 && den.is_power_of_two() {
            sig = (num, den);
        }
        let mut head = MeasureHead::new(sig);
        head.key = key.clamp(-7, 7) as i8;
        head.swing = swing;
        r.take(6)?;
        let mut beats = Vec::with_capacity(n_tracks);
        for _ in 0..n_tracks {
            r.take(2)?;
            let b = r.u8()?;
            beats.push(if b > 127 { 0 } else { b as usize });
            r.take(9)?;
        }
        r.take(2)?;
        let flags = r.u8()?;
        head.repeat_open = flags & 0x01 != 0;
        if head.repeat_open {
            used = 0;
        }
        if flags & 0x02 != 0 {
            head.repeat_close = r.u8()?.clamp(1, 32);
        }
        if flags & 0x04 != 0 {
            // The ending's number: it is played on the passes up to it
            // that no ending before took.
            let n = r.u8()?.min(8) as u32;
            let upto = (1u32 << n) - 1;
            head.endings = upto & !used;
            used |= head.endings;
        }
        for (t, &n) in tracks.iter_mut().zip(&beats) {
            let mut voice = Vec::with_capacity(n);
            for _ in 0..n {
                let b = beat(
                    &mut r,
                    gp2,
                    v,
                    t.strings.len(),
                    &voice,
                    t.bars.last(),
                    &mut head,
                )?;
                voice.push(b);
            }
            t.bars.push(Bar {
                voices: vec![voice],
            });
        }
        measures.push(head);
    }

    // Eight tracks are always there: keep the ones with music.
    if tracks.len() > 1 {
        let any = tracks.iter().any(|t| t.bars.iter().any(|b| !b.is_empty()));
        if any {
            tracks.retain(|t| t.bars.iter().any(|b| !b.is_empty()));
        } else {
            tracks.truncate(1);
        }
    }
    Ok(Document {
        info,
        tempo: if tempo > 0 { tempo as f64 } else { 120.0 },
        measures,
        tracks,
        format: format!("Guitar Pro {}", if gp2 { 2 } else { 1 }),
    })
}

fn bend(r: &mut R) -> Result<Bend> {
    r.take(6)?;
    let semitones = (r.u8()? as f64 / 8.0 - 26.0).max(1.0);
    r.take(1)?;
    Ok(Bend::up((semitones * 50.0).round() as i16))
}

/// Reads a beat. `before` is the voice so far in the bar, and `last_bar`
/// the bar before, where a tied beat finds the notes it holds.
fn beat(
    r: &mut R,
    gp2: bool,
    v: u32,
    strings: usize,
    before: &[Beat],
    last_bar: Option<&Bar>,
    head: &mut MeasureHead,
) -> Result<Beat> {
    r.int()?;
    let base = match r.i8()? {
        -2 => 1,
        -1 => 2,
        0 => 4,
        1 => 8,
        2 => 16,
        3 => 32,
        _ => 64,
    };
    let flags = r.u8()?;
    let mut b = Beat::rest(Duration::new(base));
    if gp2 {
        let flags2 = r.u8()?;
        if flags2 & 0x02 != 0 {
            let mix = r.u8()?;
            if mix & 0x20 != 0 {
                let t = r.int()?;
                if t > 0 && head.tempo.is_none() {
                    head.tempo = Some(t as f64);
                }
                r.u8()?;
            }
            for bit in [0x10, 0x08, 0x04, 0x02] {
                if mix & bit != 0 {
                    r.take(2)?;
                }
            }
            if mix & 0x01 != 0 {
                r.u8()?;
            }
        }
        if flags2 & 0x01 != 0 {
            r.take(2)?; // stroke
        }
    }
    if flags & 0x10 != 0 {
        b.dur = b.dur.dotted(1);
    }
    if flags & 0x20 != 0 {
        b.dur = b.dur.tuplet(3, 2);
        r.u8()?;
    }
    // What is done to every note of the beat.
    let mut vibrato = false;
    let mut beat_bend = None;
    let mut harmonic = Harmonic::None;
    if flags & 0x04 != 0 {
        match r.u8()? {
            1 | 2 => vibrato = true,
            3 => beat_bend = Some(bend(r)?),
            4 => b.fx.fade_in = true,
            5 => b.fx.technique = Technique::Tap,
            6 => b.fx.technique = Technique::Slap,
            7 => b.fx.technique = Technique::Pop,
            8 => harmonic = Harmonic::Natural,
            9 => harmonic = Harmonic::Artificial,
            _ => {}
        }
    }
    if flags & 0x02 != 0 {
        if gp2 || v >= 104 {
            let name = r.byte_string()?;
            r.u8()?;
            if r.int()? < 12 {
                r.take(32)?;
            }
            if r.int()? != 0 {
                r.take(6 * 4)?;
            }
            if !name.trim().is_empty() {
                b.fx.chord = Some(name.trim().to_string());
            }
        } else {
            r.field_string()?;
        }
    }
    if flags & 0x01 != 0 {
        let t = r.byte_string()?;
        if !t.trim().is_empty() {
            b.text = Some(t);
        }
    }
    if flags & 0x40 != 0 {
        // Held over from the beat before.
        let prev = before
            .last()
            .or_else(|| last_bar.and_then(|bar| bar.voice(0).last()));
        if let Some(p) = prev {
            for n in &p.notes {
                let mut held = Note::new(n.string, n.fret);
                held.velocity = n.velocity;
                held.tie = true;
                b.notes.push(held);
            }
        }
    } else if flags & 0x08 == 0 {
        let on = r.u8()?;
        let fx = r.u8()?;
        let graces = if gp2 { r.u8()? } else { 0 };
        for i in (0..6).rev() {
            if on & (1 << i) != 0 {
                let fret = r.u8()?;
                let velocity = if gp2 {
                    let d = r.u8()?;
                    DYNAMICS[(d.clamp(1, 8) - 1) as usize].1
                } else {
                    FORTE
                };
                let mut n = Note::new(i, if fret >= 100 { 0 } else { fret });
                n.velocity = velocity;
                n.fx.dead = fret >= 100;
                n.fx.vibrato = vibrato;
                n.fx.harmonic = harmonic;
                n.fx.bend = beat_bend.clone();
                if fx & (1 << i) != 0 {
                    match r.u8()? {
                        1 | 2 => n.fx.hammer = true,
                        3 | 4 => n.fx.slide = Slide::Shift,
                        5 | 6 => n.fx.bend = Some(bend(r)?),
                        _ => {}
                    }
                }
                if (i as usize) < strings {
                    b.notes.push(n);
                }
            }
            if graces & (1 << i) != 0 {
                r.take(3)?;
            }
        }
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a Guitar Pro 1 or 2 file, as these versions lay them out.
    struct W(Vec<u8>);

    impl W {
        fn new(head: &str) -> W {
            let mut w = W(vec![head.len() as u8]);
            w.0.extend(head.bytes());
            w.0.resize(31, 0);
            w
        }
        fn b(&mut self, v: u8) -> &mut Self {
            self.0.push(v);
            self
        }
        fn int(&mut self, v: i32) -> &mut Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        fn field(&mut self, s: &str, size: usize) -> &mut Self {
            self.b(size as u8 + 1).b(s.len() as u8);
            let mut f = s.as_bytes().to_vec();
            f.resize(size, 0);
            self.0.extend(f);
            self
        }
        fn measure(&mut self, sig: (u8, u8), beats: &[u8], flags: u8, extra: &[u8]) -> &mut Self {
            self.b(sig.0).b(sig.1);
            self.0.extend([0; 6]);
            for &n in beats {
                self.0.extend([0, 0, n]);
                self.0.extend([0; 9]);
            }
            self.0.extend([0, 0, flags]);
            self.0.extend(extra);
            self
        }
    }

    const TUNING: [i32; 6] = [64, 59, 55, 50, 45, 40];

    #[test]
    fn reads_versions() {
        assert_eq!(version(&W::new("FICHIER GUITARE PRO v1.04").0), Some(104));
        assert_eq!(version(&W::new("FICHIER GUITAR PRO v2.21").0), Some(221));
        assert_eq!(version(&W::new("FICHIER GUITARE PRO v1").0), Some(100));
        assert_eq!(version(&W::new("FICHIER GUITAR PRO v3.00").0), None);
        assert!(read(b"nothing").is_err());
    }

    #[test]
    fn reads_guitar_pro_1() {
        let mut w = W::new("FICHIER GUITARE PRO v1");
        w.field("Old Song", 40).field("Someone", 40).field("", 40);
        w.int(100).int(0);
        for &k in &TUNING {
            w.int(k);
        }
        w.int(2).int(29);
        // A bar of a quarter note on the low E (fret 3) and a dotted half
        // rest; a bar of a whole-note chord.
        w.measure((4, 4), &[2], 0, &[]);
        w.int(0).b(0).b(0).b(0b000001).b(0).b(3);
        w.int(0).b(-1i8 as u8).b(0x18);
        w.measure((4, 4), &[1], 0, &[]);
        w.int(0).b(-2i8 as u8).b(0).b(0b100001).b(0).b(5).b(7);
        let d = read(&w.0).unwrap();
        assert_eq!(d.format, "Guitar Pro 1");
        assert_eq!(d.info.title, "Old Song");
        assert_eq!(d.info.music, "Someone");
        assert_eq!(d.tempo, 100.0);
        assert_eq!(d.tracks.len(), 1);
        assert_eq!(d.tracks[0].program, 29);
        assert_eq!(d.tracks[0].strings, [40, 45, 50, 55, 59, 64]);
        assert_eq!(d.measures.len(), 2);
        let v = d.tracks[0].bars[0].voice(0);
        assert_eq!((v[0].notes[0].string, v[0].notes[0].fret), (0, 3));
        assert_eq!(v[1].dur, Duration::new(2).dotted(1));
        assert!(v[1].is_rest());
        let c = &d.tracks[0].bars[1].voice(0)[0];
        assert_eq!(c.dur, Duration::new(1));
        // High E fret 5, low E fret 7.
        let frets: Vec<(u8, u8)> = c.notes.iter().map(|n| (n.string, n.fret)).collect();
        assert_eq!(frets, vec![(5, 5), (0, 7)]);
    }

    #[test]
    fn reads_guitar_pro_2() {
        let mut w = W::new("FICHIER GUITAR PRO v2.21");
        w.field("New Song", 40)
            .field("Author", 40)
            .field("Notes", 40);
        w.int(140).int(1).int(-2);
        for _ in 0..8 {
            w.int(6);
            for &k in &TUNING {
                w.int(k);
            }
        }
        w.int(2);
        for i in 0..8 {
            w.int(if i == 0 { 30 } else { 0 })
                .int(24)
                .field(if i == 0 { "Lead" } else { "" }, 40)
                .b(0)
                .int(100)
                .int(64)
                .int(0)
                .int(0)
                .int(if i == 0 { 2 } else { 0 });
        }
        w.0.extend([0; 10]);
        // |: a bar in 3/4 of two beats in track 1, the first with a tempo
        // change and a hammer-on, the second held over.
        w.measure((3, 4), &[2, 0, 0, 0, 0, 0, 0, 0], 0x01, &[]);
        w.int(0).b(0).b(0).b(0x02).b(0x20).int(160).b(0);
        w.b(0b000100).b(0b000100).b(0).b(5).b(7).b(1);
        w.int(0).b(-1i8 as u8).b(0x40).b(0);
        // [1. a bar of a whole rest :| (played twice)
        w.measure((3, 4), &[1, 0, 0, 0, 0, 0, 0, 0], 0x06, &[1, 1]);
        w.int(0).b(-2i8 as u8).b(0x08).b(0);
        let d = read(&w.0).unwrap();
        assert_eq!(d.format, "Guitar Pro 2");
        assert_eq!(d.info.instructions, "Notes");
        assert_eq!(d.tracks.len(), 1);
        let t = &d.tracks[0];
        assert_eq!((t.name.as_str(), t.program, t.capo), ("Lead", 30, 2));
        let m = &d.measures;
        assert_eq!(m[0].sig, (3, 4));
        assert_eq!((m[0].key, m[0].swing, m[0].repeat_open), (-2, true, true));
        assert_eq!(m[0].tempo, Some(160.0));
        assert_eq!((m[1].repeat_close, m[1].endings), (1, 1));
        let v = t.bars[0].voice(0);
        let n = &v[0].notes[0];
        assert_eq!((n.string, n.fret, n.velocity), (2, 5, DYNAMICS[6].1));
        assert!(n.fx.hammer);
        assert_eq!(v[1].dur, Duration::new(2));
        assert!(v[1].notes[0].tie);
        assert_eq!(v[1].notes[0].fret, 5);
        assert!(t.bars[1].voice(0)[0].is_rest());
    }
}
