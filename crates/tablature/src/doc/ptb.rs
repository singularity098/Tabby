//! Power Tab files (`.ptb`, written by Power Tab Editor 1.5 and 1.7) read
//! into a [`Document`]: the song's details, its bars with their time
//! signatures, keys, repeats, alternate endings, rehearsal signs and tempo
//! markers, and for each staff its beats and notes with their effects.
//!
//! A Power Tab file is an MFC archive holding two scores (guitar and bass),
//! each a list of guitars and of systems (the lines of the printed page);
//! a system has staves of two voices of positions, cut into bars by the
//! system's barlines. Each staff of a score becomes a track, played by the
//! guitar first put on it (a "Guitar In"); the bass score's staves follow
//! the guitar score's, bar for bar. Chord names, rhythm slashes, floating
//! text and directions (coda, segno) are read past. The layout is the one
//! Power Tab Editor 2 reads its old files with.

use super::{
    Bar, Beat, Bend, Document, Duration, Grace, Harmonic, Info, MeasureHead, Note, Slide, Stroke,
    Technique, Track, BASES, BASS, DYNAMICS, FORTE, STANDARD,
};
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

    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// An MFC `CString`: its length in a byte (or a word, or a double word,
    /// when the shorter is all ones), then Latin-1 text.
    fn string(&mut self) -> Result<String> {
        let mut n = self.u8()? as usize;
        if n == 0xff {
            n = self.u16()? as usize;
            if n == 0xffff {
                n = self.u32()? as usize;
            }
        }
        Ok(self.take(n)?.iter().map(|&c| super::from_1252(c)).collect())
    }

    /// The bytes of a small array: a count, then that many items `size`
    /// bytes long.
    fn small(&mut self, size: usize) -> Result<&'a [u8]> {
        let n = self.u8()? as usize;
        self.take(n * size)
    }

    fn small_u32(&mut self) -> Result<Vec<u32>> {
        Ok(self
            .small(4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect())
    }

    /// What MFC writes before each object of an array: the class, named the
    /// first time it is seen, referred to by number after that.
    fn class(&mut self) -> Result<()> {
        match self.u16()? {
            0x7fff => {
                self.u32()?;
            }
            0xffff => {
                self.u16()?; // schema
                let n = self.u16()? as usize;
                self.take(n)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// An MFC array of objects, each read by `f`.
    fn array<T>(&mut self, mut f: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let mut n = self.u16()? as usize;
        if n == 0xffff {
            n = self.u32()? as usize;
        }
        // Every object takes two bytes at least: a count past that is a
        // damaged file.
        if n > (self.d.len() - self.p) / 2 {
            return err(format!("a damaged Power Tab file (at byte {})", self.p));
        }
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            self.class()?;
            v.push(f(self)?);
        }
        Ok(v)
    }
}

// ------------------------------------------------------- what is read

struct Guitar {
    name: String,
    preset: u8,
    volume: u8,
    pan: u8,
    capo: u8,
    /// Open strings, highest first, as Power Tab keeps them.
    tuning: Vec<u8>,
}

struct GuitarIn {
    system: u16,
    staff: u8,
    position: u8,
    /// The guitars put on the staff, a bit each (bit 0 guitar 0).
    guitars: u8,
}

/// A tempo marker or alternate ending: where it is, and its data.
struct Symbol {
    system: u16,
    position: u8,
    data: u32,
}

struct Dynamic {
    system: u16,
    staff: u8,
    position: u8,
    volume: u8,
}

struct Barline {
    position: u8,
    /// Top three bits the type, the rest the repeat count.
    data: u8,
    key: u8,
    time: u32,
    letter: i8,
    sign: String,
}

struct PNote {
    /// 0 is the highest string.
    string: u8,
    fret: u8,
    flags: u16,
    symbols: Vec<u32>,
}

struct Position {
    position: u8,
    beaming: u16,
    data: u32,
    symbols: Vec<u32>,
    notes: Vec<PNote>,
}

struct Staff {
    strings: u8,
    voices: [Vec<Position>; 2],
}

struct System {
    start: Barline,
    end: u8,
    bars: Vec<Barline>,
    staves: Vec<Staff>,
}

struct Score {
    guitars: Vec<Guitar>,
    ins: Vec<GuitarIn>,
    tempos: Vec<Symbol>,
    dynamics: Vec<Dynamic>,
    endings: Vec<Symbol>,
    systems: Vec<System>,
}

// Position flags.
const DOTTED: u32 = 0x01;
const DOUBLE_DOTTED: u32 = 0x02;
const REST: u32 = 0x04;
const VIBRATO: u32 = 0x18;
const ARPEGGIO_UP: u32 = 0x20;
const ARPEGGIO_DOWN: u32 = 0x40;
const PICK_UP: u32 = 0x80;
const PICK_DOWN: u32 = 0x100;
const STACCATO: u32 = 0x200;
const ACCENT: u32 = 0x400;
const HEAVY_ACCENT: u32 = 0x800;
const TREMOLO_PICKING: u32 = 0x1000;
const PALM_MUTE: u32 = 0x2000;
const TAP: u32 = 0x4000;
const GRACE: u32 = 0x10000;
const LET_RING: u32 = 0x80000;
const GROUP_START: u32 = 0x200000;
const GROUP: u32 = 0xe00000;

// Note flags.
const TIED: u16 = 0x01;
const MUTED: u16 = 0x02;
const HAMMER_PULL: u16 = 0x18;
const NATURAL_HARMONIC: u16 = 0x40;
const GHOST: u16 = 0x80;

/// A complex symbol's type: its top byte.
fn kind(s: u32) -> u8 {
    (s >> 24) as u8
}

const NOT_SET: u8 = 0xff;

fn header_17(r: &mut R) -> Result<Info> {
    let mut info = Info::default();
    match r.u8()? {
        0 => {
            r.u8()?; // content
            info.title = r.string()?;
            info.artist = r.string()?;
            match r.u8()? {
                0 => {
                    r.u8()?;
                    info.album = r.string()?;
                    r.u16()?;
                    r.u8()?;
                }
                1 => {
                    info.album = r.string()?;
                    r.u8()?;
                }
                2 => {
                    info.album = r.string()?;
                    r.take(6)?;
                }
                _ => {}
            }
            if r.u8()? == 0 {
                info.music = r.string()?;
                info.words = r.string()?;
            }
            r.string()?; // arranger
            let guitar = r.string()?;
            let bass = r.string()?;
            info.tab_by = join(guitar, bass, ", ");
            info.copyright = r.string()?;
            r.string()?; // lyrics
            let guitar = r.string()?;
            let bass = r.string()?;
            info.instructions = join(guitar, bass, "\n");
        }
        1 => {
            info.title = r.string()?;
            info.subtitle = r.string()?;
            r.u16()?; // style
            r.u8()?; // level
            info.music = r.string()?;
            info.instructions = r.string()?;
            info.copyright = r.string()?;
        }
        t => return err(format!("a Power Tab file of an unknown kind ({t})")),
    }
    Ok(info)
}

fn header_15(r: &mut R) -> Result<Info> {
    let mut info = Info {
        title: r.string()?,
        artist: r.string()?,
        ..Default::default()
    };
    r.u8()?; // released on
    info.album = r.string()?;
    r.u8()?; // live
    info.music = r.string()?;
    info.words = r.string()?;
    r.string()?; // arranger
    r.u16()?; // year
    if r.u8()? == 1 {
        // Traditional.
        info.music.clear();
        info.words.clear();
    }
    info.copyright = r.string()?;
    r.string()?; // lyrics
    Ok(info)
}

fn join(a: String, b: String, sep: &str) -> String {
    match (a.trim().is_empty(), b.trim().is_empty() || a == b) {
        (_, true) => a,
        (true, false) => b,
        _ => format!("{a}{sep}{b}"),
    }
}

fn font(r: &mut R) -> Result<()> {
    r.string()?;
    r.take(4 + 4 + 3 + 4)?;
    Ok(())
}

fn barline(r: &mut R) -> Result<Barline> {
    let position = r.u8()?;
    let data = r.u8()?;
    let key = r.u8()?;
    let time = r.u32()?;
    r.u8()?; // pulses
    let letter = r.u8()? as i8;
    let sign = r.string()?;
    Ok(Barline {
        position,
        data,
        key,
        time,
        letter,
        sign,
    })
}

fn position(r: &mut R) -> Result<Position> {
    let position = r.u8()?;
    let beaming = r.u16()?;
    let data = r.u32()?;
    let symbols = r.small_u32()?;
    let notes = r.array(|r| {
        let s = r.u8()?;
        let flags = r.u16()?;
        let symbols = r.small_u32()?;
        Ok(PNote {
            string: s >> 5,
            fret: s & 0x1f,
            flags,
            symbols,
        })
    })?;
    Ok(Position {
        position,
        beaming,
        data,
        symbols,
        notes,
    })
}

fn system(r: &mut R) -> Result<System> {
    r.take(16)?; // where it is on the page
    let end = r.u8()?;
    r.take(4)?; // spacing
    let start = barline(r)?;
    r.array(|r| {
        r.u8()?;
        r.small(2)?;
        Ok(())
    })?; // directions
    r.array(|r| {
        r.take(7)?;
        Ok(())
    })?; // chord names
    r.array(|r| {
        r.take(6)?;
        Ok(())
    })?; // rhythm slashes
    let staves = r.array(|r| {
        let data = r.u8()?;
        r.take(4)?;
        let a = r.array(position)?;
        let b = r.array(position)?;
        Ok(Staff {
            strings: data & 0x0f,
            voices: [a, b],
        })
    })?;
    let mut bars = r.array(barline)?;
    bars.sort_by_key(|b| b.position);
    Ok(System {
        start,
        end,
        bars,
        staves,
    })
}

fn score(r: &mut R) -> Result<Score> {
    let guitars = r.array(|r| {
        r.u8()?; // number
        let name = r.string()?;
        let preset = r.u8()?;
        let volume = r.u8()?;
        let pan = r.u8()?;
        r.take(4)?; // reverb, chorus, tremolo, phaser
        let capo = r.u8()?;
        r.string()?; // tuning name
        r.u8()?;
        let tuning = r.small(1)?.to_vec();
        Ok(Guitar {
            name,
            preset,
            volume,
            pan,
            capo,
            tuning,
        })
    })?;
    r.array(|r| {
        r.take(6)?; // chord name
        r.u8()?;
        r.small(1)?;
        Ok(())
    })?; // chord diagrams
    r.array(|r| {
        r.string()?;
        r.take(17)?;
        font(r)
    })?; // floating text
    let ins = r.array(|r| {
        let system = r.u16()?;
        let staff = r.u8()?;
        let position = r.u8()?;
        let data = r.u16()?;
        Ok(GuitarIn {
            system,
            staff,
            position,
            guitars: (data >> 8) as u8,
        })
    })?;
    let symbol = |r: &mut R| -> Result<Symbol> {
        Ok(Symbol {
            system: r.u16()?,
            position: r.u8()?,
            data: r.u32()?,
        })
    };
    let tempos = r.array(|r| {
        let s = symbol(r)?;
        r.string()?;
        Ok(s)
    })?;
    let dynamics = r.array(|r| {
        let system = r.u16()?;
        let staff = r.u8()?;
        let position = r.u8()?;
        let data = r.u16()?;
        Ok(Dynamic {
            system,
            staff,
            position,
            volume: (data >> 8) as u8,
        })
    })?;
    let endings = r.array(symbol)?;
    let systems = r.array(system)?;
    Ok(Score {
        guitars,
        ins,
        tempos,
        dynamics,
        endings,
        systems,
    })
}

/// Reads a Power Tab file.
pub fn read(data: &[u8]) -> Result<Document> {
    let mut r = R { d: data, p: 0 };
    if data.get(..4) != Some(b"ptab") {
        return err("not a Power Tab file");
    }
    r.p = 4;
    let (info, version) = match r.u16()? {
        4 => (header_17(&mut r)?, "1.7"),
        3 => (header_15(&mut r)?, "1.5"),
        1 | 2 => {
            return err("Power Tab 1.0 files aren't read: open and save it in Power Tab 1.7 first")
        }
        v => return err(format!("a Power Tab file of an unknown version ({v})")),
    };
    let guitar = score(&mut r)?;
    let bass = score(&mut r)?;
    let mut doc = build(info, &guitar, &bass);
    doc.format = format!("Power Tab {version}");
    Ok(doc)
}

// ------------------------------------------------- made into a document

/// One score made into bars: the heads of its bars and its tracks.
struct Built {
    heads: Vec<MeasureHead>,
    tracks: Vec<Track>,
    tempo: Option<f64>,
    has_tempo: bool,
}

fn build(info: Info, guitar: &Score, bass: &Score) -> Document {
    let g = build_score(guitar, false);
    let b = build_score(bass, true);
    let n = g.heads.len().max(b.heads.len());
    let mut measures = Vec::with_capacity(n);
    for i in 0..n {
        let mut h = match (g.heads.get(i), b.heads.get(i)) {
            (Some(h), _) | (None, Some(h)) => h.clone(),
            (None, None) => unreachable!(),
        };
        if !g.has_tempo {
            h.tempo = b.heads.get(i).and_then(|b| b.tempo);
            h.swing = b.heads.get(i).is_some_and(|b| b.swing);
        }
        measures.push(h);
    }
    let tempo = if g.has_tempo { g.tempo } else { b.tempo };
    let mut tracks = g.tracks;
    tracks.extend(b.tracks);
    Document {
        info,
        tempo: tempo.unwrap_or(120.0),
        measures,
        tracks,
        format: String::new(),
    }
}

/// Tempo marker parts: beats a minute, beat type, triplet feel, type.
fn tempo_of(data: u32) -> (f64, u8, u8, u8) {
    (
        (data & 0xffff) as f64,
        ((data >> 23) & 0xf) as u8,
        ((data >> 16) & 0x7) as u8,
        ((data >> 27) & 0x3) as u8,
    )
}

/// A tempo in beats of a type, as quarter notes a minute.
fn quarters_a_minute(bpm: f64, beat: u8) -> f64 {
    let base = match beat / 2 {
        0 => 2.0,
        1 => 1.0,
        2 => 0.5,
        3 => 0.25,
        _ => 0.125,
    };
    let dotted = if beat % 2 == 1 { 1.5 } else { 1.0 };
    bpm * base * dotted
}

fn time_sig(data: u32) -> Option<(u8, u8)> {
    if data == 0 {
        None
    } else if data & 0x400000 != 0 {
        Some((4, 4))
    } else if data & 0x800000 != 0 {
        Some((2, 2))
    } else {
        Some((((data >> 27) + 1) as u8, 1 << ((data >> 24) & 7)))
    }
}

/// A key signature byte as sharps (or flats, below 0) and minor.
fn key_of(data: u8) -> (i8, bool) {
    let minor = data & 0x40 != 0;
    let acc = if data & 0x20 != 0 { 0 } else { data & 0x0f };
    let key = if acc <= 7 {
        acc as i8
    } else {
        -((acc.min(14) - 7) as i8)
    };
    (key, minor)
}

/// The velocity of a Power Tab volume level.
fn velocity_of(volume: u8) -> Option<u8> {
    if volume == NOT_SET || volume == 0 {
        return None;
    }
    // ppp 13, pp 26 ... fff 104: one of the eight marks.
    let i = ((volume as usize + 6) / 13).clamp(1, 8) - 1;
    Some(DYNAMICS[i].1)
}

/// The tuning of a staff with no guitar to say: standard for its strings.
fn default_strings(n: u8, bass: bool) -> Vec<u8> {
    match (n, bass) {
        (4, _) => BASS.to_vec(),
        (5, true) | (5, false) => [23].into_iter().chain(BASS).collect(),
        (7, _) => [35].into_iter().chain(STANDARD).collect(),
        (8, _) => [30, 35].into_iter().chain(STANDARD).collect(),
        _ => STANDARD.iter().copied().take(n.max(1) as usize).collect(),
    }
}

fn build_score(score: &Score, bass: bool) -> Built {
    let n_tracks = score
        .systems
        .iter()
        .map(|s| s.staves.len())
        .max()
        .unwrap_or(0);
    let strings_of = |t: usize| -> u8 {
        score
            .systems
            .iter()
            .find_map(|s| s.staves.get(t).map(|st| st.strings))
            .filter(|&n| (1..=8).contains(&n))
            .unwrap_or(if bass { 4 } else { 6 })
    };

    // Each staff's track, from the guitar first put on it.
    let mut ins: Vec<&GuitarIn> = score.ins.iter().collect();
    ins.sort_by_key(|g| (g.system, g.position));
    let mut tracks = Vec::with_capacity(n_tracks);
    for t in 0..n_tracks {
        let n = strings_of(t);
        let first = ins
            .iter()
            .filter(|g| g.staff as usize == t && g.guitars != 0)
            .map(|g| g.guitars.trailing_zeros() as usize)
            .find(|&i| i < score.guitars.len())
            .or_else(|| ins.is_empty().then_some(t));
        let guitar = first
            .and_then(|i| score.guitars.get(i))
            .filter(|g| g.tuning.len() == n as usize)
            .or_else(|| score.guitars.iter().find(|g| g.tuning.len() == n as usize));
        let mut track = if bass {
            Track::bass(format!("Bass {}", t + 1))
        } else {
            Track::guitar(format!("Guitar {}", t + 1))
        };
        track.strings = default_strings(n, bass);
        if let Some(g) = guitar {
            if !g.name.trim().is_empty() {
                track.name = g.name.trim().to_string();
            }
            track.program = if g.preset > 127 { 0 } else { g.preset };
            track.volume = g.volume.min(127);
            track.pan = g.pan.min(127);
            track.capo = g.capo;
            track.strings = g.tuning.iter().rev().copied().collect();
        }
        tracks.push(track);
    }

    let mut heads: Vec<MeasureHead> = Vec::new();
    let mut sig = (4, 4);
    let mut swing = false;
    let mut first_tempo = None;
    let mut velocity = vec![FORTE; n_tracks];

    for (si, sys) in score.systems.iter().enumerate() {
        let si = si as u16;
        let mut starts = vec![0usize];
        starts.extend(sys.bars.iter().map(|b| b.position as usize));
        let mut tempos: Vec<&Symbol> = score.tempos.iter().filter(|t| t.system == si).collect();
        tempos.sort_by_key(|t| t.position);
        let dynamics: Vec<&Dynamic> = score.dynamics.iter().filter(|d| d.system == si).collect();

        for k in 0..starts.len() {
            let begin = starts[k];
            let end = starts.get(k + 1).copied().unwrap_or(usize::MAX);
            let within = |p: u8| (begin..end).contains(&(p as usize));
            let open = if k == 0 { &sys.start } else { &sys.bars[k - 1] };
            let close = if k + 1 < starts.len() {
                sys.bars[k].data
            } else {
                sys.end
            };
            if let Some(s) = time_sig(open.time) {
                sig = s;
            }
            let mut head = MeasureHead::new(sig);
            (head.key, head.minor) = key_of(open.key);
            head.repeat_open = open.data >> 5 == 3;
            if close >> 5 == 4 {
                head.repeat_close = ((close & 0x1f).clamp(2, 33) - 1) as u8;
            }
            if (open.letter != 0x7f && open.letter != 0) || !open.sign.trim().is_empty() {
                let sign = open.sign.trim();
                head.marker = Some(if sign.is_empty() {
                    (open.letter as u8 as char).to_string()
                } else {
                    sign.to_string()
                });
            }
            for t in tempos.iter().filter(|t| within(t.position)) {
                let (bpm, beat, feel, ty) = tempo_of(t.data);
                if ty <= 1 && bpm > 0.0 {
                    let q = quarters_a_minute(bpm, beat);
                    head.tempo = Some(q);
                    if heads.is_empty() && first_tempo.is_none() {
                        first_tempo = Some(q);
                    }
                }
                swing = feel == 1 || feel == 3;
            }
            head.swing = swing;
            for e in score.endings.iter() {
                if e.system == si && within(e.position) {
                    head.endings |= (e.data >> 16) & 0xff;
                }
            }

            // A rest over several bars stands for them all.
            let multibar = sys
                .staves
                .iter()
                .flat_map(|s| s.voices[0].iter())
                .filter(|p| within(p.position))
                .flat_map(|p| p.symbols.iter())
                .filter(|&&s| kind(s) == b'j')
                .map(|&s| (s & 0xff) as usize)
                .max()
                .unwrap_or(1)
                .max(1);

            for (t, track) in tracks.iter_mut().enumerate() {
                let bar = match sys.staves.get(t) {
                    Some(staff) if multibar == 1 => {
                        let mut dyns: Vec<(u8, u8)> = dynamics
                            .iter()
                            .filter(|d| d.staff as usize == t)
                            .map(|d| (d.position, d.volume))
                            .collect();
                        dyns.sort();
                        let start_vel = velocity[t];
                        let mut voices = Vec::new();
                        for v in &staff.voices {
                            let ps: Vec<&Position> =
                                v.iter().filter(|p| within(p.position)).collect();
                            voices.push(beats(&ps, staff.strings, start_vel, &dyns));
                        }
                        let end_vel = dyns
                            .iter()
                            .rev()
                            .filter(|d| (d.0 as usize) < end)
                            .find_map(|d| velocity_of(d.1));
                        if let Some(v) = end_vel {
                            velocity[t] = v;
                        }
                        Bar { voices }
                    }
                    _ => Bar::rests(head.ticks()),
                };
                track.bars.push(bar);
                for _ in 1..multibar {
                    track.bars.push(Bar::rests(head.ticks()));
                }
            }
            if multibar > 1 {
                let mut first = head.clone();
                first.repeat_close = 0;
                let mut rest = head.clone();
                rest.marker = None;
                rest.tempo = None;
                rest.repeat_open = false;
                let last = rest.clone();
                rest.repeat_close = 0;
                heads.push(first);
                for _ in 2..multibar {
                    heads.push(rest.clone());
                }
                heads.push(last);
            } else {
                heads.push(head);
            }
        }
    }
    Built {
        has_tempo: !score.tempos.is_empty(),
        tempo: first_tempo,
        heads,
        tracks,
    }
}

/// A bend's points from Power Tab's bend: its type, and the pitches bent
/// to and released to (in quarter tones).
fn bend_of(s: u32) -> Option<Bend> {
    let up = ((s >> 4) & 0xf) as i16 * 25;
    let down = (s & 0xf) as i16 * 25;
    let points = match (s >> 20) & 0xf {
        0 | 2 => vec![(0, 0), (15, up), (60, up)],
        1 => vec![(0, 0), (15, up), (30, up), (45, down), (60, down)],
        3 | 5 => vec![(0, up), (60, up)],
        4 => vec![(0, up), (20, up), (40, down), (60, down)],
        6 => vec![(0, up), (60, down)],
        7 => vec![(0, down), (60, down)],
        _ => return None,
    };
    points.iter().any(|p| p.1 != 0).then_some(Bend { points })
}

/// The whammy bar's dip or dive: its type, and how far (quarter tones).
fn whammy_of(s: u32) -> Option<Bend> {
    let p = (s & 0xff) as i16 * 25;
    let points = match (s >> 16) & 0xff {
        0 => vec![(0, 0), (30, -p), (60, 0)],
        1 => vec![(0, 0), (40, -p), (60, 0)],
        2 => vec![(0, 0), (30, -p), (60, -p)],
        3 => vec![(0, -p), (60, 0)],
        4 => vec![(0, -p), (30, 0), (60, 0)],
        5 => vec![(0, -p), (60, -p)],
        6 => vec![(0, 0), (30, p), (60, 0)],
        _ => return None,
    };
    (p != 0).then_some(Bend { points })
}

/// One voice's positions in a bar as beats: grace notes go to the note
/// on their string in the beat after, tuplets are worked out from the
/// groups they start, and the staff's dynamics give the velocities.
fn beats(ps: &[&Position], strings: u8, start_vel: u8, dyns: &[(u8, u8)]) -> Vec<Beat> {
    let mut out = Vec::with_capacity(ps.len());
    let mut graces: Vec<(u8, Grace)> = Vec::new();
    let mut group = (1u8, 1u8);
    let to_string = |s: u8| strings.checked_sub(1 + s);
    for p in ps {
        if p.symbols.iter().any(|&s| kind(s) == b'j') {
            continue;
        }
        let d = p.data;
        if d & GRACE != 0 {
            for n in &p.notes {
                if let Some(s) = to_string(n.string) {
                    let slide = n.symbols.iter().any(|&s| kind(s) == b'd');
                    graces.push((
                        s,
                        Grace {
                            fret: n.fret,
                            base: 32,
                            dead: n.flags & MUTED != 0,
                            on_beat: false,
                            transition: if slide {
                                1
                            } else if n.flags & HAMMER_PULL != 0 {
                                3
                            } else {
                                0
                            },
                        },
                    ));
                }
            }
            continue;
        }
        let vel = dyns
            .iter()
            .rev()
            .filter(|x| x.0 <= p.position)
            .find_map(|x| velocity_of(x.1))
            .unwrap_or(start_vel);
        let base = (d >> 24) as u8;
        let mut dur = Duration::new(if BASES.contains(&base) { base } else { 4 });
        if d & DOUBLE_DOTTED != 0 {
            dur = dur.dotted(2);
        } else if d & DOTTED != 0 {
            dur = dur.dotted(1);
        }
        if d & GROUP_START != 0 {
            group = (
                (((p.beaming & 0x78) >> 3) + 1) as u8,
                ((p.beaming & 0x07) + 1) as u8,
            );
        }
        if d & GROUP != 0 && group.0 != group.1 {
            dur = dur.tuplet(group.0, group.1);
        }
        let mut beat = Beat::rest(dur);
        if d & ARPEGGIO_UP != 0 {
            beat.fx.stroke = Stroke::Down;
        } else if d & ARPEGGIO_DOWN != 0 {
            beat.fx.stroke = Stroke::Up;
        }
        if d & PICK_DOWN != 0 {
            beat.fx.pick = 1;
        } else if d & PICK_UP != 0 {
            beat.fx.pick = 2;
        }
        if d & TAP != 0 {
            beat.fx.technique = Technique::Tap;
        }
        for &s in &p.symbols {
            match kind(s) {
                b'a' => beat.fx.fade_in = ((s >> 8) & 0xff) < (s & 0xff),
                b'c' => beat.fx.tremolo_bar = whammy_of(s),
                _ => {}
            }
        }
        if d & REST == 0 {
            for n in &p.notes {
                let Some(string) = to_string(n.string) else {
                    continue;
                };
                let mut note = Note::new(string, n.fret);
                note.velocity = vel;
                note.tie = n.flags & TIED != 0;
                let fx = &mut note.fx;
                fx.dead = n.flags & MUTED != 0;
                fx.ghost = n.flags & GHOST != 0;
                fx.hammer = n.flags & HAMMER_PULL != 0;
                if n.flags & NATURAL_HARMONIC != 0 {
                    fx.harmonic = Harmonic::Natural;
                }
                fx.vibrato = d & VIBRATO != 0;
                fx.staccato = d & STACCATO != 0;
                fx.accent = d & ACCENT != 0;
                fx.heavy_accent = d & HEAVY_ACCENT != 0;
                fx.palm_mute = d & PALM_MUTE != 0;
                fx.let_ring = d & LET_RING != 0;
                if d & TREMOLO_PICKING != 0 {
                    fx.tremolo = Some(16);
                }
                for &s in &n.symbols {
                    match kind(s) {
                        b'd' => {
                            let into = (s >> 16) & 0xff;
                            fx.slide = match ((s >> 8) & 0xff, into) {
                                (1, _) => Slide::Shift,
                                (2, _) => Slide::Legato,
                                (3, _) => Slide::OutDown,
                                (4, _) => Slide::OutUp,
                                (_, 1) => Slide::InBelow,
                                (_, 2) => Slide::InAbove,
                                _ => Slide::None,
                            };
                        }
                        b'e' => fx.bend = bend_of(s),
                        b'f' => fx.harmonic = Harmonic::Tapped,
                        b'g' => fx.trill = Some((((s >> 16) & 0xff) as u8, 16)),
                        b'h' => fx.harmonic = Harmonic::Artificial,
                        _ => {}
                    }
                }
                if let Some(i) = graces.iter().position(|g| g.0 == string) {
                    note.fx.grace = Some(graces.remove(i).1);
                }
                beat.notes.push(note);
            }
        }
        graces.clear();
        out.push(beat);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Document {
        let path = format!("{}/testdata/ptb/{name}", env!("CARGO_MANIFEST_DIR"));
        let data = std::fs::read(&path).unwrap();
        let mut d = read(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
        d.normalize();
        d
    }

    /// Reads a file to its very end (the font settings and spacing after
    /// the scores), to check nothing was misread on the way.
    fn read_to_end(data: &[u8]) -> usize {
        let mut r = R { d: data, p: 6 };
        header_17(&mut r).unwrap();
        score(&mut r).unwrap();
        score(&mut r).unwrap();
        for _ in 0..3 {
            font(&mut r).unwrap();
        }
        r.take(12).unwrap();
        data.len() - r.p
    }

    /// Every test file reads to its end without trouble.
    #[test]
    fn reads_every_test_file() {
        let dir = format!("{}/testdata/ptb", env!("CARGO_MANIFEST_DIR"));
        let mut n = 0;
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "ptb") {
                file(p.file_name().unwrap().to_str().unwrap());
                assert_eq!(read_to_end(&std::fs::read(&p).unwrap()), 0, "{p:?}");
                n += 1;
            }
        }
        assert!(n > 5);
    }

    #[test]
    fn reads_the_header() {
        let d = file("song_header.ptb");
        assert_eq!(d.info.title, "Some Title");
        assert_eq!(d.info.artist, "Some Artist");
        assert_eq!(d.info.album, "Some Live Video");
        assert_eq!(d.info.music, "Some Author");
        assert_eq!(d.info.words, "Some Lyricist");
        assert_eq!(d.info.tab_by, "Some Transcriber");
        assert_eq!(d.info.copyright, "2001");
        assert_eq!(d.info.instructions, "Some notes.");
        assert_eq!(d.format, "Power Tab 1.7");
    }

    #[test]
    fn reads_barlines() {
        let d = file("barlines.ptb");
        let m = d
            .measures
            .iter()
            .find(|m| m.marker.is_some())
            .expect("a rehearsal sign");
        assert_eq!(m.marker.as_deref(), Some("Intro"));
        assert_eq!(m.sig, (5, 8));
        assert_eq!((m.key, m.minor), (2, true));
    }

    #[test]
    fn reads_tempo_markers() {
        let d = file("tempo_markers.ptb");
        // 99 half notes a minute.
        assert!((0..d.measures.len()).any(|m| d.tempo_at(m) == 198.0));
    }

    #[test]
    fn reads_alternate_endings() {
        let d = file("alternate_endings.ptb");
        assert!(d.measures.iter().any(|m| m.endings != 0));
    }

    #[test]
    fn reads_guitars_and_staves() {
        let d = file("staves.ptb");
        assert_eq!(d.tracks.len(), 3);
        assert_eq!(d.tracks[0].strings.len(), 6);
        assert_eq!(d.tracks[1].strings.len(), 7);
        let d = file("guitars.ptb");
        assert_eq!(d.tracks[0].name, "First Player");
        assert_eq!(d.tracks[0].strings, STANDARD.to_vec());
    }

    #[test]
    fn reads_positions() {
        let d = file("positions.ptb");
        let b = &d.tracks[0].bars[0].voices[0][0];
        assert_eq!(b.dur, Duration::new(2).dotted(2));
        assert_eq!(b.fx.stroke, Stroke::Up);
        assert_eq!(b.fx.pick, 2);
        assert!(b.notes.iter().all(|n| n.fx.vibrato && n.fx.let_ring));
        assert!(d.tracks[0].bars[0].voices[0][1].is_rest());
        // The rest over three bars makes three.
        assert!(d.measures.len() >= 3);
    }

    #[test]
    fn reads_notes() {
        let d = file("notes.ptb");
        let v = &d.tracks[0].bars[0].voices[0];
        let n1 = &v[0].notes[0];
        // String 3 from the top of six: the third from the bottom.
        assert_eq!((n1.string, n1.fret), (2, 3));
        assert_eq!(n1.fx.harmonic, Harmonic::Tapped);
        assert!(n1.fx.ghost && n1.fx.hammer);
        let n2 = &v[1].notes[0];
        assert_eq!(n2.fx.trill, Some((1, 16)));
        assert_eq!(n2.fx.harmonic, Harmonic::Natural);
    }

    #[test]
    fn reads_bends() {
        let d = file("bends.ptb");
        let v = &d.tracks[0].bars[0].voices[0];
        // Three quarter tones, bent and held.
        assert_eq!(v[0].notes[0].fx.bend.as_ref().unwrap().peak(), 75);
    }

    #[test]
    fn refuses_other_files() {
        assert!(read(b"FICHIER GUITAR PRO").is_err());
        assert!(read(b"ptab\x04\x00").is_err());
    }
}
