//! Guitar Pro 3, 4 and 5 files (`.gp3`, `.gp4`, `.gp5`) read into a
//! [`Document`]: the song's details, its bars with their time signatures,
//! repeats, markers and keys, each track's instrument, tuning and capo,
//! and every beat with its notes and their effects.
//!
//! The layout is the one Guitar Pro, TuxGuitar, PyGuitarPro and alphaTab
//! agree on. Chord diagrams, lyrics, page setup and the RSE sound are read
//! past.

use super::{
    Bar, Beat, Bend, Document, Duration, Grace, Harmonic, Info, MeasureHead, Note, Slide, Stroke,
    Technique, Track, DYNAMICS,
};
use crate::song::{err, Result};

pub(super) struct R<'a> {
    pub d: &'a [u8],
    pub p: usize,
}

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        match self.d.get(self.p..self.p + n) {
            Some(b) => {
                self.p += n;
                Ok(b)
            }
            None => err(format!("the file ends early (at byte {})", self.p)),
        }
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n).map(|_| ())
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn i8(&mut self) -> Result<i8> {
        Ok(self.u8()? as i8)
    }
    fn i16(&mut self) -> Result<i16> {
        Ok(i16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn count(&mut self, max: i32, what: &str) -> Result<usize> {
        let n = self.i32()?;
        if !(0..=max).contains(&n) {
            return err(format!("not a Guitar Pro file ({n} {what})"));
        }
        Ok(n as usize)
    }
    fn text(b: &[u8]) -> String {
        // Guitar Pro writes Windows' 8-bit encoding.
        b.iter()
            .map(|&c| super::from_1252(c))
            .collect::<String>()
            .trim_matches(|c: char| c == '\0' || c.is_whitespace())
            .to_string()
    }
    fn byte_string(&mut self, size: usize) -> Result<String> {
        let n = self.u8()? as usize;
        let b = self.take(size)?;
        Ok(Self::text(&b[..n.min(size)]))
    }
    fn int_byte_string(&mut self) -> Result<String> {
        let total = self.i32()?;
        if !(0..=1 << 20).contains(&total) {
            return err("not a Guitar Pro file (bad text)");
        }
        if total == 0 {
            return Ok(String::new());
        }
        let n = self.u8()? as usize;
        let b = self.take(total as usize - 1)?;
        Ok(Self::text(&b[..n.min(b.len())]))
    }
    fn int_string(&mut self) -> Result<String> {
        let n = self.count(1 << 20, "bytes of text")?;
        Ok(Self::text(self.take(n)?))
    }
}

pub(crate) fn version(s: &str) -> Result<(u8, u8)> {
    if !s.starts_with("FICHIER GUITAR PRO") {
        return err("not a Guitar Pro 3 to 5 file");
    }
    let v = s.rsplit(['v', 'L']).next().unwrap_or("");
    let (major, minor) = v.split_once('.').unwrap_or((v, "0"));
    match (major.trim().parse::<u8>(), minor.trim().parse::<u8>()) {
        (Ok(m @ 3..=5), Ok(n)) => Ok((m, n)),
        _ => err(format!("unknown Guitar Pro version ({s})")),
    }
}

/// A dynamic mark (1 ppp to 8 fff) as a velocity.
fn velocity(dynamic: i8) -> u8 {
    DYNAMICS[(dynamic.clamp(1, 8) - 1) as usize].1
}

struct Reader<'a> {
    r: R<'a>,
    major: u8,
    v51: bool,
}

impl Reader<'_> {
    fn v5(&self) -> bool {
        self.major == 5
    }

    fn bend(&mut self) -> Result<Bend> {
        self.r.i8()?; // type
        self.r.i32()?; // value
        let n = self.r.count(1000, "bend points")?;
        let mut points = Vec::with_capacity(n);
        for _ in 0..n {
            let pos = self.r.i32()?.clamp(0, 60) as u8;
            let value = self.r.i32()?.clamp(-1200, 1200) as i16;
            self.r.u8()?; // vibrato
            points.push((pos, value));
        }
        Ok(Bend { points })
    }

    fn chord(&mut self) -> Result<Option<String>> {
        let new_format = self.r.u8()? != 0;
        if !new_format {
            let name = self.r.int_byte_string()?;
            if self.r.i32()? != 0 {
                self.r.skip(6 * 4)?;
            }
            return Ok((!name.is_empty()).then_some(name));
        }
        // The newer diagrams' names sit among fields that differ from
        // version to version; their diagrams aren't kept anyway.
        self.r.skip(if self.major == 3 { 124 } else { 106 })?;
        Ok(None)
    }

    /// A beat's effects; whether its notes are played with vibrato.
    fn beat_effects(&mut self, b: &mut Beat) -> Result<bool> {
        if self.major == 3 {
            let f = self.r.u8()?;
            b.fx.fade_in = f & 0x10 != 0;
            if f & 0x20 != 0 {
                let kind = self.r.i8()?;
                let value = self.r.i32()?;
                match kind {
                    0 => {
                        b.fx.tremolo_bar = Some(Bend {
                            points: vec![
                                (0, 0),
                                (30, (value / 2).clamp(-1200, 1200) as i16),
                                (60, 0),
                            ],
                        })
                    }
                    1 => b.fx.technique = Technique::Tap,
                    2 => b.fx.technique = Technique::Slap,
                    3 => b.fx.technique = Technique::Pop,
                    _ => {}
                }
            }
            if f & 0x40 != 0 {
                self.stroke(b)?;
            }
            return Ok(f & 0x03 != 0);
        }
        let f1 = self.r.u8()?;
        let f2 = self.r.u8()?;
        b.fx.fade_in = f1 & 0x10 != 0;
        if f1 & 0x20 != 0 {
            b.fx.technique = match self.r.i8()? {
                1 => Technique::Tap,
                2 => Technique::Slap,
                3 => Technique::Pop,
                _ => Technique::None,
            };
        }
        if f2 & 0x04 != 0 {
            b.fx.tremolo_bar = Some(self.bend()?);
        }
        if f1 & 0x40 != 0 {
            self.stroke(b)?;
        }
        if f2 & 0x02 != 0 {
            b.fx.pick = match self.r.i8()? {
                1 => 2,
                2 => 1,
                _ => 0,
            };
        }
        Ok(f1 & 0x03 != 0)
    }

    fn stroke(&mut self, b: &mut Beat) -> Result<()> {
        let down = self.r.i8()?;
        let up = self.r.i8()?;
        b.fx.stroke = if up > 0 {
            Stroke::Up
        } else if down > 0 {
            Stroke::Down
        } else {
            Stroke::None
        };
        Ok(())
    }

    /// A mix table change: the tempo it sets, if it does.
    fn mix_table(&mut self) -> Result<Option<i32>> {
        self.r.i8()?;
        if self.v5() {
            self.r.skip(16)?;
        }
        let mut levels = [0i8; 6];
        for l in &mut levels {
            *l = self.r.i8()?;
        }
        if self.v5() {
            self.r.int_byte_string()?;
        }
        let tempo = self.r.i32()?;
        for l in levels {
            if l >= 0 {
                self.r.i8()?;
            }
        }
        if tempo >= 0 {
            self.r.i8()?;
            if self.v51 {
                self.r.u8()?;
            }
        }
        if self.major >= 4 {
            self.r.u8()?;
        }
        if self.v5() {
            self.r.i8()?;
        }
        if self.v51 {
            self.r.int_byte_string()?;
            self.r.int_byte_string()?;
        }
        Ok((tempo > 0).then_some(tempo))
    }

    fn grace(&mut self, n: &mut Note) -> Result<()> {
        let fret = self.r.i8()?.max(0) as u8;
        self.r.u8()?; // dynamic
        let transition = self.r.i8()?.clamp(0, 3) as u8;
        let d = self.r.u8()?.clamp(1, 3);
        let base = 1u8 << (7 - d);
        let mut g = Grace {
            fret,
            base,
            dead: false,
            on_beat: false,
            transition,
        };
        if self.v5() {
            let f = self.r.u8()?;
            g.dead = f & 0x01 != 0;
            g.on_beat = f & 0x02 != 0;
        }
        n.fx.grace = Some(g);
        Ok(())
    }

    fn note_effects(&mut self, n: &mut Note) -> Result<()> {
        if self.major == 3 {
            let f = self.r.u8()?;
            if f & 0x01 != 0 {
                n.fx.bend = Some(self.bend()?);
            }
            n.fx.hammer = f & 0x02 != 0;
            if f & 0x04 != 0 {
                n.fx.slide = Slide::Shift;
            }
            n.fx.let_ring = f & 0x08 != 0;
            if f & 0x10 != 0 {
                self.grace(n)?;
            }
            return Ok(());
        }
        let f1 = self.r.u8()?;
        let f2 = self.r.u8()?;
        if f1 & 0x01 != 0 {
            n.fx.bend = Some(self.bend()?);
        }
        n.fx.hammer = f1 & 0x02 != 0;
        n.fx.let_ring = f1 & 0x08 != 0;
        if f1 & 0x10 != 0 {
            self.grace(n)?;
        }
        n.fx.staccato = f2 & 0x01 != 0;
        n.fx.palm_mute = f2 & 0x02 != 0;
        if f2 & 0x04 != 0 {
            n.fx.tremolo = Some(match self.r.u8()? {
                1 => 8,
                3 => 32,
                _ => 16,
            });
        }
        if f2 & 0x08 != 0 {
            n.fx.slide = if self.v5() {
                let s = self.r.u8()?;
                if s & 0x02 != 0 {
                    Slide::Legato
                } else if s & 0x01 != 0 {
                    Slide::Shift
                } else if s & 0x04 != 0 {
                    Slide::OutDown
                } else if s & 0x08 != 0 {
                    Slide::OutUp
                } else if s & 0x10 != 0 {
                    Slide::InBelow
                } else if s & 0x20 != 0 {
                    Slide::InAbove
                } else {
                    Slide::None
                }
            } else {
                match self.r.i8()? {
                    -2 => Slide::InAbove,
                    -1 => Slide::InBelow,
                    1 => Slide::Shift,
                    2 => Slide::Legato,
                    3 => Slide::OutDown,
                    4 => Slide::OutUp,
                    _ => Slide::None,
                }
            };
        }
        if f2 & 0x10 != 0 {
            let kind = self.r.u8()?;
            n.fx.harmonic = match kind {
                1 => Harmonic::Natural,
                2 => Harmonic::Artificial,
                3 => Harmonic::Tapped,
                4 => Harmonic::Pinch,
                5 => Harmonic::Semi,
                15 | 17 | 22 => Harmonic::Artificial,
                _ => Harmonic::None,
            };
            if self.v5() {
                match kind {
                    2 => self.r.skip(3)?,
                    3 => self.r.skip(1)?,
                    _ => {}
                }
            }
        }
        if f2 & 0x20 != 0 {
            let fret = self.r.i8()?.max(0) as u8;
            let period = match self.r.i8()? {
                1 => 16,
                3 => 64,
                _ => 32,
            };
            n.fx.trill = Some((fret, period));
        }
        n.fx.vibrato = f2 & 0x40 != 0;
        Ok(())
    }

    fn note(&mut self, string: u8) -> Result<Note> {
        let flags = self.r.u8()?;
        let mut n = Note::new(string, 0);
        n.fx.ghost = flags & 0x04 != 0;
        n.fx.accent = flags & 0x40 != 0;
        n.fx.heavy_accent = self.v5() && flags & 0x02 != 0;
        if flags & 0x20 != 0 {
            match self.r.u8()? {
                2 => n.tie = true,
                3 => n.fx.dead = true,
                _ => {}
            }
        }
        if !self.v5() && flags & 0x01 != 0 {
            self.r.skip(2)?;
        }
        if flags & 0x10 != 0 {
            n.velocity = velocity(self.r.i8()?);
        }
        if flags & 0x20 != 0 {
            n.fret = self.r.i8()?.clamp(0, 99) as u8;
        }
        if flags & 0x80 != 0 {
            n.left_finger(self.r.i8()?);
            n.right_finger(self.r.i8()?);
        }
        if self.v5() {
            if flags & 0x01 != 0 {
                self.r.skip(8)?;
            }
            self.r.u8()?;
        }
        if flags & 0x08 != 0 {
            self.note_effects(&mut n)?;
        }
        Ok(n)
    }
}

impl Note {
    fn left_finger(&mut self, f: i8) {
        self.fx.left_finger = if (0..=4).contains(&f) { f as u8 + 1 } else { 0 };
    }
    fn right_finger(&mut self, f: i8) {
        self.fx.right_finger = if (0..=4).contains(&f) { f as u8 + 1 } else { 0 };
    }
}

/// Reads a Guitar Pro 3, 4 or 5 file.
#[allow(clippy::needless_range_loop)]
pub fn read(data: &[u8]) -> Result<Document> {
    let mut r = R { d: data, p: 0 };
    let v = r.byte_string(30)?;
    let (major, minor) = version(&v)?;
    let mut g = Reader {
        r,
        major,
        v51: major == 5 && minor >= 10,
    };
    let v5 = g.v5();
    let r = &mut g.r;
    let mut info = Info {
        title: r.int_byte_string()?,
        subtitle: r.int_byte_string()?,
        artist: r.int_byte_string()?,
        album: r.int_byte_string()?,
        words: r.int_byte_string()?,
        ..Default::default()
    };
    info.music = if v5 {
        r.int_byte_string()?
    } else {
        info.words.clone()
    };
    info.copyright = r.int_byte_string()?;
    info.tab_by = r.int_byte_string()?;
    info.instructions = r.int_byte_string()?;
    let notice = r.count(1000, "lines of notice")?;
    let mut lines = Vec::new();
    for _ in 0..notice {
        lines.push(r.int_byte_string()?);
    }
    info.notice = lines.join("\n").trim().to_string();
    let mut swing = false;
    if !v5 {
        swing = r.u8()? != 0;
    }
    if major >= 4 {
        r.i32()?;
        for _ in 0..5 {
            r.i32()?;
            r.int_string()?;
        }
    }
    if g.v51 {
        r.skip(4 + 4 + 11)?;
    }
    if v5 {
        r.skip(7 * 4 + 2)?;
        for _ in 0..10 {
            r.int_byte_string()?;
        }
        r.int_byte_string()?;
    }
    let bpm = r.i32()?;
    if g.v51 {
        r.u8()?;
    }
    match major {
        5 => {
            r.i8()?;
            r.i32()?;
        }
        4 => {
            r.i32()?;
            r.i8()?;
        }
        _ => {
            r.i32()?;
        }
    }
    // The 64 MIDI channels: program, volume, pan...
    let mut programs = [(0u8, 100u8, 64u8); 64];
    for p in &mut programs {
        let program = r.i32()?.clamp(0, 127) as u8;
        let volume = r.i8()?.clamp(0, 16) as u8;
        let pan = r.i8()?.clamp(0, 16) as u8;
        r.skip(6)?;
        *p = (
            program,
            // (Eighths of MIDI's: 8 is the middle, 64.)
            (volume as u32 * 8).min(127) as u8,
            (pan as u32 * 8).min(127) as u8,
        );
    }
    if v5 {
        r.skip(19 * 2 + 4)?;
    }
    let n_measures = r.count(100_000, "bars")?;
    let n_tracks = r.count(128, "tracks")?;

    let mut measures: Vec<MeasureHead> = Vec::with_capacity(n_measures);
    for i in 0..n_measures {
        if v5 && i > 0 {
            r.u8()?;
        }
        let flags = r.u8()?;
        let prev = measures.last().cloned();
        let mut m = MeasureHead::new(prev.as_ref().map_or((4, 4), |p| p.sig));
        if let Some(p) = &prev {
            m.key = p.key;
            m.minor = p.minor;
            m.swing = p.swing;
        } else {
            m.swing = swing;
        }
        if flags & 0x01 != 0 {
            m.sig.0 = r.i8()?.clamp(1, 32) as u8;
        }
        if flags & 0x02 != 0 {
            m.sig.1 = r.i8()?.clamp(1, 32) as u8;
        }
        m.repeat_open = flags & 0x04 != 0;
        if flags & 0x08 != 0 {
            let n = r.i8()? as i32 - if v5 { 1 } else { 0 };
            m.repeat_close = n.clamp(1, 32) as u8;
        }
        if !v5 && flags & 0x10 != 0 {
            let n = r.u8()?.min(31) as u32;
            let mut taken = 0;
            for p in measures.iter().rev() {
                taken |= p.endings;
                if p.repeat_open {
                    break;
                }
            }
            m.endings = ((1u32 << n) - 1) & !taken;
        }
        if flags & 0x20 != 0 {
            let name = r.int_byte_string()?;
            r.skip(4)?;
            m.marker = Some(name);
        }
        if flags & 0x40 != 0 {
            m.key = r.i8()?.clamp(-7, 7);
            m.minor = r.i8()? != 0;
        }
        if v5 {
            if flags & 0x03 != 0 {
                r.skip(4)?;
            }
            if flags & 0x10 != 0 {
                m.endings = r.u8()? as u32;
            } else {
                r.u8()?;
            }
            m.swing = r.u8()? == 1;
        }
        measures.push(m);
    }

    let mut tracks: Vec<Track> = Vec::with_capacity(n_tracks);
    for i in 0..n_tracks {
        if v5 && (i == 0 || !g.v51) {
            r.u8()?;
        }
        let flags = r.u8()?;
        let name = r.byte_string(40)?;
        let n = r.count(7, "strings")?;
        let mut tuning = [0u8; 7];
        for t in &mut tuning {
            *t = r.i32()?.clamp(0, 127) as u8;
        }
        let port = r.i32()?;
        let channel = r.i32()?;
        r.i32()?;
        let frets = r.i32()?.clamp(0, 36) as u8;
        let capo = r.i32()?.clamp(0, 24) as u8;
        let color = r.take(4)?;
        let color = (color[0], color[1], color[2]);
        if v5 {
            r.skip(2 + 1 + 1 + 1 + 3 * 4 + 12)?;
            r.skip(if g.v51 { 16 } else { 15 })?;
            if g.v51 {
                r.skip(4)?;
                r.int_byte_string()?;
                r.int_byte_string()?;
            }
        }
        let ch = ((port - 1).clamp(0, 3) * 16 + (channel - 1).clamp(0, 15)) as usize;
        let drums = flags & 0x01 != 0 || ch % 16 == 9;
        let mut strings = tuning[..n].to_vec();
        strings.reverse();
        let (program, volume, pan) = programs[ch];
        tracks.push(Track {
            name: if name.is_empty() {
                format!("Track {}", i + 1)
            } else {
                name
            },
            program,
            drums,
            strings,
            capo,
            frets: if frets == 0 { 24 } else { frets },
            volume,
            pan,
            color,
            mute: false,
            solo: false,
            bars: Vec::with_capacity(n_measures),
        });
    }
    if v5 {
        r.skip(if g.v51 { 1 } else { 2 })?;
    }

    let voices = if v5 { 2 } else { 1 };
    let mut complete = n_measures;
    let mut tempos: Vec<(usize, f64, f64)> = Vec::new();
    // The fret last played on each string of each track, in either voice.
    let mut frets = vec![[[None::<u8>; 7]; 2]; tracks.len()];
    for mi in 0..n_measures {
        let result = (|| -> Result<()> {
            for ti in 0..tracks.len() {
                let n_strings = tracks[ti].strings.len();
                let mut bar = Bar { voices: Vec::new() };
                for vi in 0..voices {
                    let beats = g.r.count(10_000, "beats in a bar")?;
                    let mut voice: Vec<Beat> = Vec::with_capacity(beats);
                    for _ in 0..beats {
                        let flags = g.r.u8()?;
                        if flags & 0x40 != 0 {
                            g.r.u8()?;
                        }
                        let d = g.r.i8()?.clamp(-2, 4) as i32;
                        let mut dur = Duration::new(1u8 << (d + 2));
                        if flags & 0x01 != 0 {
                            dur.dots = 1;
                        }
                        if flags & 0x20 != 0 {
                            let n = g.r.i32()?.clamp(1, 64) as u8;
                            let (n, m) = Duration::tuplet_of(n);
                            dur.tuplet = (n, m);
                        }
                        let mut beat = Beat::rest(dur);
                        if flags & 0x02 != 0 {
                            beat.fx.chord = g.chord()?;
                        }
                        if flags & 0x04 != 0 {
                            let t = g.r.int_byte_string()?;
                            if !t.is_empty() {
                                beat.text = Some(t);
                            }
                        }
                        let mut vibrato = false;
                        if flags & 0x08 != 0 {
                            vibrato = g.beat_effects(&mut beat)?;
                        }
                        if flags & 0x10 != 0 {
                            if let Some(bpm) = g.mix_table()? {
                                let at: u32 = voice.iter().map(|b| b.dur.ticks()).sum();
                                let len = measures[mi].ticks().max(1);
                                tempos.push((mi, at as f64 / len as f64, bpm as f64));
                            }
                        }
                        let bits = g.r.u8()?;
                        for s in 1..=7u8 {
                            if bits & (1 << (7 - s)) == 0 {
                                continue;
                            }
                            let su = s as usize;
                            let string = n_strings.saturating_sub(su) as u8;
                            let mut note = g.note(string)?;
                            // A tied note's fret isn't always in the file:
                            // it is the one of the note it holds.
                            let f = &mut frets[ti];
                            if note.tie {
                                if let Some(at) = f[vi][su - 1].or(f[1 - vi][su - 1]) {
                                    note.fret = at;
                                }
                            }
                            f[vi][su - 1] = Some(note.fret);
                            if su <= n_strings {
                                beat.notes.push(note);
                            }
                        }
                        if vibrato {
                            for n in &mut beat.notes {
                                n.fx.vibrato = true;
                            }
                        }
                        if v5 {
                            let f2 = g.r.i16()?;
                            if f2 & 0x0800 != 0 {
                                g.r.u8()?;
                            }
                        }
                        beat.notes.sort_by_key(|n| n.string);
                        voice.push(beat);
                    }
                    bar.voices.push(voice);
                }
                if v5 && g.r.p < g.r.d.len() {
                    g.r.u8()?;
                }
                tracks[ti].bars.push(bar);
            }
            Ok(())
        })();
        if let Err(e) = result {
            if mi == 0 {
                return Err(e);
            }
            complete = mi;
            break;
        }
    }
    measures.truncate(complete);
    super::place_tempos(&mut measures, &tempos);
    for t in &mut tracks {
        t.bars.truncate(complete);
    }
    Ok(Document {
        info,
        tempo: if bpm > 0 { bpm as f64 } else { 120.0 },
        measures,
        tracks,
        format: format!("Guitar Pro {major}"),
    })
}
