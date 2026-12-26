//! TablEdit files (`.tef`) read into a [`Document`]: the song's title,
//! author and notes, its tempo, the bars with their time signatures, keys
//! and repeats, and for each instrument its tuning, capo and sound, and
//! its notes with the effects TablEdit gives them (hammer-ons, slides,
//! bends, harmonics, grace notes, ties, strums...), chord names and text.
//!
//! There are two generations of the format. TablEdit 2 wrote a fixed
//! header and then each note as six bytes placed by bar, string and
//! position (four bytes, on a coarser grid, in its earlier files);
//! TablEdit 3 and later (the "tbed" header, "debt" from 3.06) write
//! blocks for the bars and instruments, then every note, rest, chord and
//! mark as twelve bytes, placed by one number counting through the bars,
//! positions and strings of all the instruments together.
//!
//! Either way, notes are placed by position rather than one after
//! another, and in a bar's beats they are made into here: each voice's
//! notes at one position are a beat (as long as the shortest of them, and
//! cut short by the next beat or the bar's end), with rests filling the
//! gaps. The layouts are the ones TuxGuitar reads them with. Lyrics,
//! fingering and the print layout are read past.

use std::collections::{BTreeMap, HashMap};

use super::{
    Bar, Beat, Bend, Document, Duration, Grace, Harmonic, Info, MeasureHead, Note, Slide, Stroke,
    Technique, Track, DYNAMICS, PPQ,
};
use crate::song::{err, Result};

/// Ticks in a whole note.
const WHOLE: u32 = PPQ * 4;

/// The drums a TablEdit drum track's strings are, for 3 to 7 strings,
/// the top string first: a hit's "fret" counts up from them.
const DRUM_KITS: [&[u8]; 5] = [
    &[49, 41, 32],
    &[49, 51, 42, 50],
    &[49, 42, 50, 37, 32],
    &[49, 51, 42, 50, 45, 37],
    &[49, 51, 42, 50, 45, 37, 41],
];

struct R<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> R<'a> {
    fn new(d: &'a [u8]) -> R<'a> {
        R { d, p: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.p.checked_add(n).filter(|&e| e <= self.d.len());
        match end {
            Some(e) => {
                let b = &self.d[self.p..e];
                self.p = e;
                Ok(b)
            }
            None => err("the TablEdit file ends too soon"),
        }
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n).map(|_| ())
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    /// Text of up to `n` bytes (as TablEdit 3 writes it: a length, then the
    /// text, which may end early at a zero).
    fn short_string(&mut self) -> Result<String> {
        let n = self.u16()? as usize;
        let mut s = Vec::new();
        for _ in 0..n {
            match self.u8()? {
                0 => break,
                c => s.push(c),
            }
        }
        Ok(text(&s))
    }
}

/// Text as TablEdit writes it: in UTF-8 where it is valid UTF-8 (as the
/// later versions write it, and some files saved by them under the older
/// layouts), else in the Windows (Latin-1) characters of the older ones.
fn text(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| super::from_1252(c)).collect(),
    }
}

/// The text in `b` up to its first zero.
fn cstr(b: &[u8]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    text(&b[..n]).trim().to_string()
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Whether `data` is a TablEdit 3 (or later) file: the header TuxGuitar
/// knows them by, its mark "tbed" (written "debt" from version 3.06 on,
/// the layout otherwise the same).
pub fn is_v3(data: &[u8]) -> bool {
    data.len() >= 256
        && data[3] == 3
        && data[16..24].iter().all(|&b| b == 0)
        && matches!(&data[56..60], b"tbed" | b"debt")
        && le16(data, 202) == 4
        && data[204] == 4
        && data[205] == 10
}

/// Reads a TablEdit file (either generation).
pub fn read(data: &[u8]) -> Result<Document> {
    let song = if is_v3(data) {
        read_v3(data)?
    } else {
        read_v2(data)?
    };
    Ok(song.into_document())
}

// ---------------------------------------------------------------- the song

/// An instrument, and which of the song's strings are its (TablEdit
/// numbers them through all the instruments, top string first).
struct Instrument {
    track: Track,
    first: usize,
}

/// What is at a place in the song.
enum What {
    Note {
        note: Note,
        /// TablEdit's duration code.
        dur: u8,
        voice: usize,
        stroke: Stroke,
        technique: Technique,
        fade_in: bool,
    },
    Rest {
        dur: u8,
        voice: usize,
    },
    Chord(String),
    /// A chord by its number in TablEdit 2's list (named once read).
    ChordNumber(usize),
    Text(String),
    Tempo(u16),
    Ending {
        open: bool,
        close: bool,
        number: u8,
    },
    /// How long the grace note on the note just before on this string is,
    /// and its fret if it's too high for the note's own bits.
    GraceInfo {
        base: u8,
        fret: Option<u8>,
    },
}

impl What {
    /// What comes first at one place (a note before the grace note that
    /// goes with it).
    fn order(&self) -> u8 {
        match self {
            What::Note { .. } => 0,
            What::Chord(_) | What::ChordNumber(_) => 1,
            What::Rest { .. } => 2,
            What::GraceInfo { .. } => 3,
            What::Tempo(_) => 4,
            What::Text(_) => 5,
            What::Ending { .. } => 6,
        }
    }
}

/// Something placed in the song.
struct Item {
    bar: usize,
    /// Where in the bar, in ticks.
    at: u32,
    /// The song's string it's on (all instruments', top first).
    string: usize,
    what: What,
}

struct Song {
    info: Info,
    tempo: f64,
    heads: Vec<MeasureHead>,
    instruments: Vec<Instrument>,
    items: Vec<Item>,
    format: &'static str,
}

/// A TablEdit duration code as a note value: whole note to 64th, each
/// plain, dotted or a triplet; then some double-dotted ones and fillers.
fn duration(code: u8) -> Duration {
    match code {
        20 | 23 | 26 | 29 => return Duration::new(16),
        21 | 24 | 27 | 30 => return Duration::new(64),
        31 => return Duration::new(1).dotted(1),
        _ => {}
    }
    let (code, double) = if code > 18 {
        (code - 18, true)
    } else {
        (code, false)
    };
    let mut base = 1u8 << (code / 3).min(6);
    let mut d = Duration::new(base);
    match code % 3 {
        1 => {
            base = (base * 2).min(64);
            d = Duration::new(base).dotted(if double { 2 } else { 1 });
        }
        2 => d = d.tuplet(3, 2),
        _ => {
            if double {
                d = d.dotted(2);
            }
        }
    }
    d
}

/// A TablEdit dynamic (0 fff to 7 ppp) as a velocity.
fn velocity(dynamic: u8) -> u8 {
    DYNAMICS[7 - dynamic.min(7) as usize].1
}

/// Where a note of value `dur` starts, given where TablEdit put it: the
/// second and third notes of a triplet are written on the plain grid (a
/// 16th and an 8th after an eighth-note triplet's first), not where they
/// fall.
fn place(at: u32, dur: Option<Duration>) -> u32 {
    let Some(d) = dur.filter(Duration::is_tuplet) else {
        return at;
    };
    let half = d.ticks() * 3 / 4;
    if half == 0 {
        return at;
    }
    match (at / half) % 4 {
        i @ (1 | 2) => at + i * d.ticks() / 4,
        _ => at,
    }
}

/// A note's effects, as TablEdit 3 writes them (TablEdit 2's are the same
/// but for the third set, which shares its byte with the second).
struct Effects {
    one: u8,
    two: u8,
    three: u8,
}

impl Effects {
    /// Puts them on the note, and gives what they do to its beat (tapped
    /// or slapped, faded in).
    fn apply(&self, n: &mut Note) -> (Technique, bool) {
        let mut technique = Technique::None;
        let mut fade_in = false;
        let fx = &mut n.fx;
        match self.one {
            1 | 2 => fx.hammer = true,
            3 => fx.slide = Slide::Shift,
            6 => fx.harmonic = Harmonic::Natural,
            7 => fx.harmonic = Harmonic::Artificial,
            8 => fx.palm_mute = true,
            9 => technique = Technique::Tap,
            10 => fx.vibrato = true,
            // No speed is written: 16ths.
            11 => fx.tremolo = Some(16),
            12 => fx.bend = Some(Bend::up(100)),
            13 => fx.bend = Some(Bend::up_release(100)),
            15 => fx.dead = true,
            // 4 choke, 5 brush, 14 roll: nothing like them here.
            _ => {}
        }
        match self.two {
            1 => fx.let_ring = true,
            2 => technique = Technique::Slap,
            4 => fx.ghost = true,
            7 => fx.staccato = true,
            8 => fade_in = true,
            _ => {}
        }
        // Rasgueado (two 3) says how it's strummed in the third set.
        if self.two != 3 {
            match self.three {
                1 | 2 => fx.hammer = true,
                6 => fx.harmonic = Harmonic::Natural,
                7 => fx.harmonic = Harmonic::Artificial,
                8 => fx.let_ring = true,
                9 => fx.ghost = true,
                10 => fx.dead = true,
                _ => {}
            }
        }
        (technique, fade_in)
    }
}

impl Song {
    /// The instrument a song string is on, and the string on it (Tabby's
    /// numbering: 0 the lowest).
    fn string_of(&self, s: usize) -> Option<(usize, u8)> {
        self.instruments.iter().enumerate().find_map(|(i, ins)| {
            let n = ins.track.strings.len();
            (s >= ins.first && s < ins.first + n).then(|| (i, (n - 1 - (s - ins.first)) as u8))
        })
    }

    fn into_document(mut self) -> Document {
        // Notes first at a place, then what goes with them.
        self.items
            .sort_by_key(|it| (it.bar, it.at, it.what.order()));
        let bars = self.heads.len();
        let mut slots: Vec<Vec<[BTreeMap<u32, Slot>; 2]>> = self
            .instruments
            .iter()
            .map(|_| (0..bars).map(|_| Default::default()).collect())
            .collect();
        // The last note on each string, for its grace note's details.
        let mut last: HashMap<(usize, u8), (usize, usize, u32)> = HashMap::new();
        for it in std::mem::take(&mut self.items) {
            if it.bar >= bars {
                continue;
            }
            match it.what {
                What::Tempo(bpm) => {
                    if bpm > 0 {
                        if it.bar == 0 {
                            self.tempo = bpm as f64;
                        } else {
                            self.heads[it.bar].tempo = Some(bpm as f64);
                        }
                    }
                    continue;
                }
                What::Ending {
                    open,
                    close,
                    number,
                } => {
                    let h = &mut self.heads[it.bar];
                    if open {
                        h.repeat_open = true;
                    }
                    if close && number >= 2 {
                        h.repeat_close = number - 1;
                    } else if h.repeat_close == 0 && number != 0 {
                        h.endings = 1 << (number - 1);
                    }
                    continue;
                }
                _ => {}
            }
            let Some((ins, string)) = self.string_of(it.string) else {
                continue;
            };
            let voices = &mut slots[ins][it.bar];
            match it.what {
                What::Note {
                    note,
                    dur,
                    voice,
                    stroke,
                    technique,
                    fade_in,
                } => {
                    let mut note = note;
                    note.string = string;
                    let track = &self.instruments[ins].track;
                    if track.drums {
                        let n = track.strings.len();
                        let kit = DRUM_KITS[n.clamp(3, 7) - 3];
                        let s = n - 1 - string as usize;
                        note.fret = note.fret.saturating_add(kit.get(s).copied().unwrap_or(0));
                    }
                    let slot = voices[voice].entry(it.at).or_default();
                    slot.shortest(duration(dur));
                    if stroke != Stroke::None {
                        slot.beat.fx.stroke = stroke;
                    }
                    if technique != Technique::None {
                        slot.beat.fx.technique = technique;
                    }
                    slot.beat.fx.fade_in |= fade_in;
                    slot.beat.notes.retain(|n| n.string != string);
                    slot.beat.notes.push(note);
                    last.insert((ins, string), (it.bar, voice, it.at));
                }
                What::Rest { dur, voice } => {
                    voices[voice]
                        .entry(it.at)
                        .or_default()
                        .shortest(duration(dur));
                }
                What::Chord(name) => {
                    voices[0].entry(it.at).or_default().beat.fx.chord = Some(name);
                }
                What::Text(text) => {
                    voices[0].entry(it.at).or_default().beat.text = Some(text);
                }
                What::GraceInfo { base, fret } => {
                    let Some(&(bar, voice, at)) = last.get(&(ins, string)) else {
                        continue;
                    };
                    let note = slots[ins][bar][voice]
                        .get_mut(&at)
                        .and_then(|s| s.beat.note_on_mut(string));
                    if let Some(n) = note {
                        let g = n.fx.grace.get_or_insert(Grace {
                            fret: 0,
                            base: 32,
                            dead: false,
                            on_beat: false,
                            transition: 0,
                        });
                        g.base = base;
                        if let Some(f) = fret {
                            g.fret = f;
                        }
                    }
                }
                What::Tempo(_) | What::Ending { .. } | What::ChordNumber(_) => {}
            }
        }
        let mut tracks = Vec::new();
        for (ins, bars_slots) in self.instruments.into_iter().zip(slots) {
            let mut track = ins.track;
            for (head, voices) in self.heads.iter().zip(bars_slots) {
                let mut bar = Bar { voices: Vec::new() };
                for (v, voice) in voices.into_iter().enumerate() {
                    if v > 0 && voice.values().all(|s| s.beat.notes.is_empty()) {
                        continue;
                    }
                    bar.voices.push(beats(voice, head.ticks()));
                }
                track.bars.push(bar);
            }
            tracks.push(track);
        }
        Document {
            info: self.info,
            tempo: self.tempo,
            measures: self.heads,
            tracks,
            format: self.format.into(),
        }
    }
}

/// The notes (or rest) one voice has at one place in a bar.
#[derive(Default)]
struct Slot {
    dur: Option<Duration>,
    beat: Beat,
}

impl Slot {
    /// Notes of different lengths at one place: the beat is the shortest.
    fn shortest(&mut self, d: Duration) {
        if self.dur.is_none_or(|have| d.ticks() < have.ticks()) {
            self.dur = Some(d);
        }
    }
}

/// A voice's slots in a bar (by where TablEdit put them) as beats: each
/// cut short by the next or the bar's end, rests filling the gaps.
fn beats(slots: BTreeMap<u32, Slot>, bar_ticks: u32) -> Vec<Beat> {
    let mut placed: Vec<(u32, Slot)> = slots
        .into_iter()
        .map(|(at, s)| (place(at, s.dur), s))
        .collect();
    placed.sort_by_key(|p| p.0);
    let mut out = Vec::new();
    let mut cursor = 0u32;
    for i in 0..placed.len() {
        let start = placed[i].0;
        if start < cursor || start >= bar_ticks {
            continue;
        }
        let next = placed.get(i + 1).map_or(bar_ticks, |p| p.0).min(bar_ticks);
        if start > cursor {
            out.extend(Duration::fill(start - cursor).into_iter().map(Beat::rest));
        }
        let room = next.saturating_sub(start);
        let slot = &mut placed[i].1;
        let want = slot.dur.map_or(room, |d| d.ticks());
        let dur = match slot.dur {
            Some(d) if want <= room => d,
            // Too long for its room (or nothing said how long): the
            // longest value that fits.
            _ => match Duration::fill(room.min(want)).first() {
                Some(&d) => d,
                None => continue,
            },
        };
        let mut beat = std::mem::take(&mut slot.beat);
        beat.dur = dur;
        cursor = start + dur.ticks();
        out.push(beat);
    }
    if cursor < bar_ticks {
        out.extend(
            Duration::fill(bar_ticks - cursor)
                .into_iter()
                .map(Beat::rest),
        );
    }
    out
}

/// A track for a TablEdit instrument: `tuning` its strings top first, as
/// TablEdit writes them (96 less the MIDI key).
#[allow(clippy::too_many_arguments)]
fn instrument(
    name: String,
    tuning: &[u8],
    drums: bool,
    program: u8,
    capo: u8,
    volume: u8,
    pan: u8,
) -> Track {
    let strings: Vec<u8> = tuning
        .iter()
        .rev()
        .map(|&t| {
            if drums {
                0
            } else {
                96u8.saturating_sub(t).min(127)
            }
        })
        .collect();
    let mut t = if drums {
        Track::drums(name)
    } else {
        Track::guitar(name)
    };
    t.strings = strings;
    t.program = if drums { 0 } else { program.min(127) };
    t.capo = capo;
    t.volume = ((15 - volume.min(15) as u32) * 127 / 15) as u8;
    t.pan = (pan.min(15) as u32 * 127 / 15) as u8;
    t
}

// ------------------------------------------------------------ TablEdit 2

/// TablEdit 2 files come in two layouts, told apart by the byte after the
/// time signature (3 in the later one, 0 in the earlier). The earlier one
/// has the tuning in its header (twelve bytes: for each string, top first,
/// its tuning and then the standard one, both an octave above how the
/// tracks write them), the string count elsewhere, and each note in four
/// bytes (place, fret and effect, duration) placed in 64ths, not 256ths;
/// a track's details follow at the end only in some files.
fn read_v2(data: &[u8]) -> Result<Song> {
    let early = data.get(205).is_some_and(|&b| b < 3);
    let mut r = R::new(data);
    // Title, author and comments, each ending at a zero, in 200 bytes.
    let info_bytes = r.take(200)?;
    let mut parts = info_bytes.split(|&c| c == 0).map(text);
    let title = parts.next().unwrap_or_default();
    let author = parts.next().unwrap_or_default();
    let comments = parts.next().unwrap_or_default();
    let measures = r.u16()? as usize;
    let num = r.u8()?;
    r.skip(1)?;
    let den = r.u8()?;
    if measures == 0 || measures > 10_000 || num == 0 || !den.is_power_of_two() || den > 64 {
        return err("not a TablEdit file");
    }
    r.skip(3)?;
    let header_tuning = r.take(12)?;
    let tempo = r.u16()?;
    let repeats = r.u8()? as usize;
    r.skip(5)?;
    let texts = r.u8()? as usize;
    r.skip(5)?;
    let percussions = r.u8()? as usize;
    let rhythms = r.u8()? as usize;
    let chords = r.u8()? as usize;
    r.skip(1)?;
    let has_notes = r.u8()? > 0;
    r.skip(1)?;
    let mut strings = r.u8()? as usize;
    let mut n_tracks = r.u8()? as usize + 1;
    r.skip(14)?;
    // In the earlier layout, whether a track's details are at the end.
    let track_at_end = strings > 0;
    if early {
        strings = data[230] as usize;
        n_tracks = 1;
    }
    if strings == 0 {
        return err("a TablEdit file with no strings");
    }

    // The notes and marks: placed by one number counting through bars of
    // the first time signature, each `strings` rows of 256ths.
    let (grid, record) = if early { (64, 4) } else { (256, 6) };
    let ts_size = grid * num as usize / den as usize;
    let mut raw = Vec::new();
    let mut ts_changes: Vec<(usize, (u8, u8))> = Vec::new();
    let (mut ts_move, mut last_bar, mut high) = (0usize, 0usize, 0usize);
    for _ in 0..r.u16()? {
        let d = r.take(record)?;
        let mut location = d[0] as usize + 256 * (high + d[1] as usize);
        if location / (ts_size * strings) < last_bar {
            high += 256;
            location = d[0] as usize + 256 * (high + d[1] as usize);
        }
        let bar = location / (ts_size * strings);
        let string = (location / ts_size) % strings;
        if bar != last_bar {
            ts_move = 0;
        }
        let pos = (location % ts_size).saturating_sub(ts_move);
        last_bar = bar;
        let kind = d[2] & 0x1f;
        let what = if early {
            // Only notes: the other marks' meanings aren't known.
            (1..=25).contains(&kind).then(|| {
                let mut note = Note::new(0, kind - 1);
                // The effect in the top bits, as far as the files show.
                match d[2] >> 5 {
                    1 | 2 => note.fx.hammer = true,
                    3 => note.fx.slide = Slide::Shift,
                    4 => note.fx.bend = Some(Bend::up(100)),
                    6 => note.fx.harmonic = Harmonic::Natural,
                    7 => note.fx.harmonic = Harmonic::Artificial,
                    _ => {}
                }
                What::Note {
                    note,
                    // The top bits mark something else (not the voice).
                    dur: d[3] & 0x0f,
                    voice: 0,
                    stroke: Stroke::None,
                    technique: Technique::None,
                    fade_in: false,
                }
            })
        } else if (1..=25).contains(&kind) {
            let mut note = Note::new(0, kind - 1);
            note.velocity = velocity(d[3] >> 5);
            // With bit 5 set, the last byte is the right-hand finger (in
            // sixes, as TablEdit 3 writes fingering: a banjo roll's thumb,
            // index and middle are 6, 12 and 18), not more effects.
            // (TuxGuitar adds it to the fret, which puts banjo tunes up
            // past the 18th fret.)
            let fingered = d[2] & 0x20 != 0;
            let last = if fingered { 0 } else { d[5] };
            let fx = Effects {
                one: d[4] & 0x0f,
                two: last & 0x0f,
                three: last >> 4,
            };
            let (technique, fade_in) = fx.apply(&mut note);
            Some(What::Note {
                note,
                dur: d[3] & 0x1f,
                voice: 0,
                stroke: Stroke::None,
                technique,
                fade_in,
            })
        } else if kind == 27 {
            ts_move = 4 * d[3] as usize;
            let den = (1u32 << (d[2] >> 5)) / 2;
            let num = (ts_size as i64 / 4 - d[3] as i64) * den as i64 / 64;
            if den > 0 && (1..=64).contains(&num) && den <= 64 {
                ts_changes.push((bar, (num as u8, den as u8)));
            }
            None
        } else if kind == 28 && d[2] & 0x20 == 0 {
            // A chord, by its number in the list below.
            Some(What::ChordNumber(d[3] as usize))
        } else if d[2] == 0xfe {
            Some(What::Tempo(u16::from_le_bytes([d[3], d[4]])))
        } else if d[2] == 0x5e {
            Some(What::Ending {
                open: d[4] & 0x40 != 0,
                close: d[4] & 0x80 != 0,
                number: d[4] & 7,
            })
        } else {
            None
        };
        if let Some(what) = what {
            raw.push((bar, pos, string, what));
        }
    }
    r.skip(repeats * 2)?;
    for _ in 0..texts {
        let n = r.u8()? as usize;
        r.skip(n + 1)?;
    }
    if percussions > 0 {
        r.skip(percussions * 108 + measures)?;
    }
    let mut chord_names = Vec::new();
    for _ in 0..chords {
        let c = r.take(32)?;
        chord_names.push(cstr(&c[14..30]));
    }
    if rhythms > 0 {
        r.skip(rhythms * 108 + measures)?;
    }
    let mut notes = String::new();
    if has_notes {
        let n = r.u16()? as usize;
        let b = r.take(n)?;
        notes = text(b.get(1..).unwrap_or_default());
    }
    let mut instruments = Vec::new();
    let mut first = 0;
    if early {
        // The track's details, if any, are the file's last 50 bytes.
        let at_end = data
            .len()
            .checked_sub(50)
            .filter(|&at| track_at_end && at >= r.p);
        let (name, tuning, program, capo) = match at_end {
            Some(at) => {
                let t = &data[at..];
                let n = strings.min(12);
                (cstr(&t[32..48]), t[20..20 + n].to_vec(), t[8], t[12])
            }
            None => {
                let tuning = (0..strings.min(6))
                    .map(|s| header_tuning[2 * s].saturating_add(12))
                    .collect();
                (String::new(), tuning, 25, 0)
            }
        };
        let name = if name.is_empty() {
            "Track 1".to_string()
        } else {
            name
        };
        let track = instrument(name, &tuning, false, program, capo, 0, 8);
        instruments.push(Instrument { track, first });
        n_tracks = 0;
    }
    for i in 0..n_tracks {
        let n = (r.u8()? as usize).min(12);
        r.skip(5)?;
        let kind = r.u8()?;
        r.skip(1)?;
        let program = r.u8()?;
        r.skip(3)?;
        let capo = r.u8()?;
        r.skip(4)?;
        let pan = r.u8()?;
        let volume = r.u8()?;
        r.skip(1)?;
        let tuning = r.take(n)?.to_vec();
        r.skip(12 - n)?;
        let mut name = cstr(r.take(16)?);
        r.skip(2)?;
        if name.is_empty() {
            name = format!("Track {}", i + 1);
        }
        let track = instrument(name, &tuning, kind == 98, program, capo, volume, pan);
        instruments.push(Instrument { track, first });
        first += n;
    }

    let mut heads = Vec::new();
    for bar in 0..measures {
        let sig = ts_changes
            .iter()
            .find(|c| c.0 == bar)
            .map_or((num, den), |c| c.1);
        heads.push(MeasureHead::new(sig));
    }
    let items = raw
        .into_iter()
        .filter_map(|(bar, pos, string, what)| {
            let what = match what {
                What::ChordNumber(i) => match chord_names.get(i) {
                    Some(n) if !n.is_empty() => What::Chord(n.clone()),
                    _ => return None,
                },
                w => w,
            };
            Some(Item {
                bar,
                at: ((pos as u64 * WHOLE as u64 + grid as u64 / 2) / grid as u64) as u32,
                string,
                what,
            })
        })
        .collect();
    Ok(Song {
        info: Info {
            title,
            artist: author,
            notice: comments,
            instructions: notes,
            ..Default::default()
        },
        tempo: if tempo > 0 { tempo as f64 } else { 120.0 },
        heads,
        instruments,
        items,
        format: "TablEdit 2",
    })
}

// ------------------------------------------------------------ TablEdit 3

fn read_v3(data: &[u8]) -> Result<Song> {
    let head = &data[..256];
    let bpm = le16(head, 6);
    let has_texts = le32(head, 84) != 0;
    let has_chords = le32(head, 88) != 0;
    let has_reading_list = le32(head, 128) != 0;
    let has_url = le32(head, 132) != 0;
    let has_copyright = le32(head, 140) != 0;
    let mut r = R::new(data);
    r.skip(256)?;

    let title = r.short_string()?;
    let author = r.short_string()?;
    let comments = r.short_string()?;
    let notes = r.short_string()?;
    if has_url {
        r.short_string()?;
    }
    let copyright = if has_copyright {
        r.short_string()?
    } else {
        String::new()
    };
    r.short_string()?; // the lyrics
    let mut texts = Vec::new();
    if has_texts {
        for _ in 0..r.u16()? {
            texts.push(r.short_string()?);
        }
    }
    let mut chord_names = Vec::new();
    if has_chords {
        let size = r.u16()? as usize;
        for _ in 0..r.u16()? {
            let c = r.take(size)?;
            // Seven strings' frets, seven unused, then the name.
            chord_names.push(c.get(14..31).map(cstr).unwrap_or_default());
        }
    }

    let size = (r.u16()? as usize).saturating_sub(4);
    let measures = r.u16()? as usize;
    r.skip(4)?;
    let mut heads = Vec::new();
    for _ in 0..measures {
        let m = r.take(size)?;
        let get = |i: usize| m.get(i).copied().unwrap_or(0);
        let (den, num) = (get(4), get(5));
        let sig = if num > 0 && den.is_power_of_two() && den <= 64 {
            (num, den)
        } else {
            (4, 4)
        };
        let mut h = MeasureHead::new(sig);
        h.minor = get(0) & 0x20 != 0;
        h.key = (get(2) as i8).clamp(-7, 7);
        heads.push(h);
    }

    let size = r.u16()? as usize;
    let mut instruments = Vec::new();
    let mut first = 0;
    for i in 0..r.u16()? {
        let t = r.take(size)?;
        let get = |i: usize| t.get(i).copied().unwrap_or(0);
        let n = (get(0) as usize).min(12);
        let program = get(8);
        let tuning: Vec<u8> = (0..n).map(|s| get(20 + s)).collect();
        let mut name = t.get(32..).map(cstr).unwrap_or_default();
        if name.is_empty() {
            name = format!("Track {}", i + 1);
        }
        let track = instrument(
            name,
            &tuning,
            program == 96,
            program,
            get(12),
            get(18),
            get(17),
        );
        instruments.push(Instrument { track, first });
        first += n;
    }
    let total_strings = first;
    if total_strings == 0 {
        return err("a TablEdit file with no strings");
    }

    // Print details: some numbers and the page footer, then two headers.
    let n = r.u8()? as usize;
    r.skip(1 + n + 256)?;
    if has_reading_list {
        let size = r.u16()? as usize;
        let count = r.u16()? as usize;
        r.skip(size * count)?;
    }

    // Then twelve bytes for each note, rest and mark, and four to end.
    let rest = &data[r.p..];
    if rest.len() < 4 || !(rest.len() - 4).is_multiple_of(12) {
        return err("the TablEdit file's notes are cut short");
    }
    let mut items = Vec::new();
    for c in rest[..rest.len() - 4].as_chunks::<12>().0 {
        let Some((bar, pos, string)) = locate(&heads, total_strings, le32(c, 0)) else {
            continue;
        };
        let b = &c[5..];
        let what = match c[4] {
            0x33 => {
                let lower = b[1] & 0x30 == 0x30;
                What::Rest {
                    dur: b[0],
                    voice: lower as usize,
                }
            }
            0x35 => match chord_names.get(le16(b, 0) as usize) {
                Some(n) if !n.is_empty() => What::Chord(n.clone()),
                _ => continue,
            },
            0x39 => match texts.get(le16(b, 0) as usize) {
                Some(t) if !t.trim().is_empty() => What::Text(t.trim().to_string()),
                _ => continue,
            },
            0x7d if b[0] != 0 => What::GraceInfo {
                base: match b[0] {
                    2 => 32,
                    1 => 32,
                    _ => 16,
                },
                fret: (b[3] & 0x7f > 0).then_some(b[3] & 0x7f),
            },
            0xb7 => What::Ending {
                open: b[1] & 0x40 != 0,
                close: b[1] & 0x80 != 0,
                number: b[1] & 7,
            },
            0xfe => What::Tempo(le16(b, 0)),
            t if (1..=0x19).contains(&(t & 0x1f)) => note_v3(t, b),
            _ => continue,
        };
        items.push(Item {
            bar,
            at: pos * (WHOLE / 64),
            string,
            what,
        });
    }

    Ok(Song {
        info: Info {
            title,
            artist: author,
            copyright,
            notice: comments,
            instructions: notes,
            ..Default::default()
        },
        tempo: if bpm > 0 { bpm as f64 } else { 120.0 },
        heads,
        instruments,
        items,
        format: "TablEdit",
    })
}

/// Which bar, position in it (64ths) and song string a TablEdit 3
/// location is: it counts through each bar's positions, eight to each of
/// the song's strings at each position.
fn locate(heads: &[MeasureHead], strings: usize, mut location: u32) -> Option<(usize, u32, usize)> {
    let per_pos = strings as u64 * 8;
    for (bar, h) in heads.iter().enumerate() {
        let end = 64 * per_pos * h.sig.0 as u64 / h.sig.1.max(1) as u64;
        if (location as u64) < end {
            let pos = (location as u64 / per_pos) as u32;
            let string = (location as usize / 8) % strings;
            return Some((bar, pos, string));
        }
        location -= end as u32;
    }
    None
}

/// A TablEdit 3 note: `t` its type byte (its fret, and whether it's a
/// grace note), `b` the seven bytes after.
fn note_v3(t: u8, b: &[u8]) -> What {
    let mut note = Note::new(0, (t & 0x1f) - 1);
    let dynamic = b[0] >> 5;
    note.velocity = velocity(dynamic);
    let fx = Effects {
        one: b[1] & 0x0f,
        two: b[3] & 0x0f,
        three: b[3] >> 4,
    };
    let (technique, fade_in) = fx.apply(&mut note);
    if t & 0x40 != 0 {
        note.fx.grace = Some(Grace {
            fret: b[2] & 0x1f,
            base: 32,
            dead: false,
            on_beat: false,
            transition: match b[2] >> 5 {
                1 => 3,
                2 => 1,
                3 => 2,
                _ => 0,
            },
        });
    }
    // Tied, or (as TablEdit has it) played ppp.
    note.tie = b[6] & 0x20 != 0 || dynamic == 7;
    let voice = ((b[1] >> 4) & 3 == 3) as usize;
    let stroke = match b[5] >> 5 {
        3 => Stroke::Up,
        4 => Stroke::Down,
        _ => Stroke::None,
    };
    What::Note {
        note,
        dur: b[0] & 0x1f,
        voice,
        stroke,
        technique,
        fade_in,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(duration(0), Duration::new(1));
        assert_eq!(duration(1), Duration::new(2).dotted(1));
        assert_eq!(duration(2), Duration::new(1).tuplet(3, 2));
        assert_eq!(duration(6), Duration::new(4));
        assert_eq!(duration(7), Duration::new(8).dotted(1));
        assert_eq!(duration(11), Duration::new(8).tuplet(3, 2));
        assert_eq!(duration(18), Duration::new(64));
        assert_eq!(duration(19), Duration::new(2).dotted(2));
        assert_eq!(duration(22), Duration::new(4).dotted(2));
        assert_eq!(duration(23), Duration::new(16));
        assert_eq!(duration(31), Duration::new(1).dotted(1));
    }

    #[test]
    fn triplets_are_moved_where_they_fall() {
        let t = Some(Duration::new(8).tuplet(3, 2));
        // Written on the 16th grid: 0, a 16th, an eighth.
        assert_eq!(place(0, t), 0);
        assert_eq!(place(PPQ / 4, t), PPQ / 3);
        assert_eq!(place(PPQ / 2, t), PPQ * 2 / 3);
        assert_eq!(place(PPQ, t), PPQ);
        assert_eq!(place(PPQ / 4, Some(Duration::new(16))), PPQ / 4);
    }

    // A TablEdit 3 file, made up: what TuxGuitar reads, laid out as it
    // reads it.
    struct V3 {
        tracks: Vec<(u8, u8, Vec<u8>, &'static str)>, // strings, program, tuning, name
        bars: Vec<(u8, u8)>,
        chords: Vec<&'static str>,
        texts: Vec<&'static str>,
        comps: Vec<(u32, [u8; 8])>,
    }

    fn short(out: &mut Vec<u8>, s: &str) {
        out.extend((s.len() as u16 + 1).to_le_bytes());
        out.extend(s.bytes());
        out.push(0);
    }

    impl V3 {
        fn strings(&self) -> u32 {
            self.tracks.iter().map(|t| t.0 as u32).sum()
        }
        /// The location of bar `bar`, position `pos` (64ths), song string
        /// `s`.
        fn loc(&self, bar: usize, pos: u32, s: u32) -> u32 {
            let per_pos = self.strings() * 8;
            let before: u32 = self.bars[..bar]
                .iter()
                .map(|&(n, d)| 64 * per_pos * n as u32 / d as u32)
                .sum();
            before + pos * per_pos + s * 8
        }
        fn bytes(&self) -> Vec<u8> {
            let mut h = vec![0u8; 256];
            h[3] = 3;
            h[6..8].copy_from_slice(&96u16.to_le_bytes());
            h[56..60].copy_from_slice(b"tbed");
            h[202..204].copy_from_slice(&4u16.to_le_bytes());
            h[204] = 4;
            h[205] = 10;
            if !self.texts.is_empty() {
                h[84] = 1;
            }
            if !self.chords.is_empty() {
                h[88] = 1;
            }
            h[140] = 1; // a copyright
            let mut out = h;
            for s in ["A Song", "Someone", "Comments", "Notes", "(c) Someone", ""] {
                short(&mut out, s);
            }
            if !self.texts.is_empty() {
                out.extend((self.texts.len() as u16).to_le_bytes());
                for t in &self.texts {
                    short(&mut out, t);
                }
            }
            if !self.chords.is_empty() {
                out.extend(36u16.to_le_bytes());
                out.extend((self.chords.len() as u16).to_le_bytes());
                for c in &self.chords {
                    let mut b = vec![0u8; 36];
                    b[7..14].fill(0xff);
                    b[14..14 + c.len()].copy_from_slice(c.as_bytes());
                    out.extend(b);
                }
            }
            out.extend((10u16 + 4).to_le_bytes());
            out.extend((self.bars.len() as u16).to_le_bytes());
            out.extend([0; 4]);
            for &(n, d) in &self.bars {
                out.extend([0, 0, 0xfe, 0x30, d, n, 0, 0, 0, 0]); // two flats
            }
            out.extend(64u16.to_le_bytes());
            out.extend((self.tracks.len() as u16).to_le_bytes());
            for (n, program, tuning, name) in &self.tracks {
                let mut b = vec![0u8; 64];
                b[0] = *n;
                b[8] = *program;
                b[12] = 2; // capo
                b[17] = 8; // pan
                b[18] = 0; // loudest
                b[20..20 + tuning.len()].copy_from_slice(tuning);
                b[32..32 + name.len()].copy_from_slice(name.as_bytes());
                out.extend(b);
            }
            out.push(4);
            out.push(1);
            out.extend([0u8; 4 + 256]);
            for (loc, c) in &self.comps {
                out.extend(loc.to_le_bytes());
                out.extend(c);
            }
            out.extend([0xff; 4]);
            out
        }
    }

    /// A note's twelve bytes after its location: `fret`, duration code,
    /// dynamic, the effect bytes.
    fn note(fret: u8, dur: u8, fx1: u8, fx23: u8, attrs: u8) -> [u8; 8] {
        [fret + 1, dur | (2 << 5), fx1, 0, fx23, 0, 0, attrs]
    }

    // Standard tuning, top string first, as TablEdit writes it.
    const GUITAR: [u8; 6] = [96 - 64, 96 - 59, 96 - 55, 96 - 50, 96 - 45, 96 - 40];

    fn song() -> V3 {
        let mut s = V3 {
            tracks: vec![
                (6, 25, GUITAR.to_vec(), "Guitar"),
                (4, 96, vec![0; 4], "Drums"),
            ],
            bars: vec![(4, 4), (3, 4)],
            chords: vec!["Am"],
            texts: vec!["Intro"],
            comps: Vec::new(),
        };
        let l = |s: &V3, bar, pos, string| s.loc(bar, pos, string);
        let mut c = vec![
            // Bar 1: a quarter on the top string at fret 3 (hammered), and
            // the low string open as a half, both on the beat.
            (l(&s, 0, 0, 0), note(3, 6, 1, 0, 0)),
            (l(&s, 0, 0, 5), note(0, 3, 0, 0, 0)),
            // A chord name and a text there too.
            (l(&s, 0, 0, 0), [0x35, 0, 0, 0, 0, 0, 0, 0]),
            (l(&s, 0, 0, 0), [0x39, 0, 0, 0, 0, 0, 0, 0]),
            // Eighth-note triplets on beat 3, on the 16th grid.
            (l(&s, 0, 32, 1), note(5, 11, 0, 0, 0)),
            (l(&s, 0, 36, 1), note(6, 11, 0, 0, 0)),
            (l(&s, 0, 40, 1), note(7, 11, 0, 0, 0)),
            // The drums: a hit on the top "string" (a crash, 49).
            (l(&s, 0, 0, 6), note(0, 6, 0, 0, 0)),
            // Bar 2: a tempo change, a bend held into a tie, an ending.
            (l(&s, 1, 0, 0), [0xfe, 140, 0, 0, 0, 0, 0, 0]),
            (l(&s, 1, 0, 2), note(7, 6, 12, 0, 0)),
            (l(&s, 1, 16, 2), note(7, 6, 0, 0, 0x20)),
            (l(&s, 1, 0, 0), [0xb7, 1, 0x80 | 2, 0, 0, 0, 0, 0]),
        ];
        // A lower-voice note in bar 2.
        let mut low = note(2, 3, 0, 0, 0);
        low[2] = 3 << 4;
        c.push((l(&s, 1, 0, 4), low));
        s.comps = c;
        s
    }

    #[test]
    fn reads_tabledit_3() {
        let data = song().bytes();
        assert!(is_v3(&data));
        let d = read(&data).unwrap();
        assert_eq!(d.format, "TablEdit");
        assert_eq!(d.info.title, "A Song");
        assert_eq!(d.info.artist, "Someone");
        assert_eq!(d.info.copyright, "(c) Someone");
        assert_eq!(d.tempo, 96.0);
        assert_eq!(d.measures.len(), 2);
        assert_eq!(d.measures[1].sig, (3, 4));
        assert_eq!(d.measures[0].key, -2);
        assert_eq!(d.measures[1].tempo, Some(140.0));
        assert_eq!(d.measures[1].repeat_close, 1);

        let g = &d.tracks[0];
        assert_eq!(g.name, "Guitar");
        assert_eq!(g.strings, vec![40, 45, 50, 55, 59, 64]);
        assert_eq!(g.capo, 2);
        assert_eq!(g.volume, 127);
        let v = &g.bars[0].voices[0];
        // The quarter and the half on beat 1 are a quarter (the shortest).
        assert_eq!(v[0].dur, Duration::new(4));
        assert_eq!(v[0].notes.len(), 2);
        let top = v[0].note_on(5).unwrap();
        assert_eq!(top.fret, 3);
        assert!(top.fx.hammer);
        assert_eq!(v[0].note_on(0).unwrap().fret, 0);
        assert_eq!(v[0].fx.chord.as_deref(), Some("Am"));
        assert_eq!(v[0].text.as_deref(), Some("Intro"));
        // A rest to beat 3, then the triplet, evenly spaced.
        assert!(v[1].is_rest());
        let trip: Vec<_> = v[2..5].iter().map(|b| (b.dur, b.notes[0].fret)).collect();
        let t8 = Duration::new(8).tuplet(3, 2);
        assert_eq!(trip, vec![(t8, 5), (t8, 6), (t8, 7)]);
        assert_eq!(g.bars[0].voice_ticks(0), PPQ * 4);

        let v = &g.bars[1].voices[0];
        assert_eq!(v[0].note_on(3).unwrap().fx.bend, Some(Bend::up(100)));
        assert!(v[1].note_on(3).unwrap().tie);
        // The lower voice is its own.
        let low = &g.bars[1].voices[1];
        assert_eq!(low[0].note_on(1).unwrap().fret, 2);
        assert_eq!(low[0].dur, Duration::new(2));

        let drums = &d.tracks[1];
        assert!(drums.drums);
        assert_eq!(drums.bars[0].voices[0][0].notes[0].fret, 49);
    }

    #[test]
    fn tabledit_3_cut_short_is_an_error() {
        let data = song().bytes();
        assert!(read(&data[..data.len() - 7]).is_err());
        assert!(read(&data[..300]).is_err());
    }

    /// A TablEdit 2 file, made up the same way.
    fn v2() -> Vec<u8> {
        let mut out = vec![0u8; 200];
        out[..b"Old Song\0Me\0Hi".len()].copy_from_slice(b"Old Song\0Me\0Hi");
        out.extend(2u16.to_le_bytes()); // bars
        out.extend([4, 0, 4]); // 4/4
        out.push(3); // the later layout
        out.extend([0; 14]);
        out.extend(100u16.to_le_bytes());
        out.push(0); // repeats
        out.extend([0; 5]);
        out.push(0); // texts
        out.extend([0; 5]);
        out.extend([0, 0, 1]); // percussions, rhythms, chords
        out.extend([0, 0, 0]);
        out.push(6); // strings
        out.push(0); // one track
        out.extend([0; 14]);
        // Components: location = pos + 256ths of a bar per string.
        let loc = |bar: usize, pos: usize, s: usize| (bar * 6 + s) * 256 + pos;
        let comps: Vec<(usize, [u8; 4])> = vec![
            (loc(0, 0, 0), [5 + 1, 6 | (2 << 5), 10, 0]), // a quarter, vibrato
            (loc(0, 64, 5), [1, 9 | (2 << 5), 0, 0]),     // an eighth, beat 2
            (loc(0, 0, 0), [28, 0, 0, 0]),                // chord 0
            (loc(1, 0, 3), [3, 2 << 5, 0, 0]),            // a whole
        ];
        out.extend((comps.len() as u16).to_le_bytes());
        for (l, d) in comps {
            out.extend([(l & 0xff) as u8, (l >> 8) as u8]);
            out.extend(d);
        }
        let mut chord = [0u8; 32];
        chord[14..16].copy_from_slice(b"G7");
        out.extend(chord);
        // The track.
        out.push(6);
        out.extend([0; 5]);
        out.push(0); // not drums
        out.push(0);
        out.push(27); // a clean electric
        out.extend([0; 3]);
        out.push(0); // capo
        out.extend([0; 4]);
        out.push(8); // pan
        out.push(3); // volume
        out.push(0);
        out.extend(GUITAR);
        out.extend([0; 6]);
        let mut name = [0u8; 16];
        name[..4].copy_from_slice(b"Lead");
        out.extend(name);
        out.extend([0, 0]);
        out
    }

    #[test]
    fn reads_tabledit_2() {
        let data = v2();
        assert!(!is_v3(&data));
        let d = read(&data).unwrap();
        assert_eq!(d.format, "TablEdit 2");
        assert_eq!(d.info.title, "Old Song");
        assert_eq!(d.info.artist, "Me");
        assert_eq!(d.tempo, 100.0);
        assert_eq!(d.measures.len(), 2);
        let t = &d.tracks[0];
        assert_eq!(t.name, "Lead");
        assert_eq!(t.program, 27);
        assert_eq!(t.strings, vec![40, 45, 50, 55, 59, 64]);
        let v = &t.bars[0].voices[0];
        assert_eq!(v[0].dur, Duration::new(4));
        let n = v[0].note_on(5).unwrap();
        assert_eq!(n.fret, 5);
        assert!(n.fx.vibrato);
        assert_eq!(v[0].fx.chord.as_deref(), Some("G7"));
        assert_eq!(v[1].dur, Duration::new(8));
        assert_eq!(v[1].note_on(0).unwrap().fret, 0);
        assert_eq!(t.bars[0].voice_ticks(0), PPQ * 4);
        let w = &t.bars[1].voices[0][0];
        assert_eq!((w.dur, w.note_on(2).unwrap().fret), (Duration::new(1), 2));
    }

    /// A file in TablEdit 2's earlier layout: tuned to drop D in the
    /// header, with the track's details at the end if `track` is set.
    fn early_v2(track: bool) -> Vec<u8> {
        let mut out = vec![0u8; 200];
        out[..b"Older\0Me".len()].copy_from_slice(b"Older\0Me");
        out.extend(2u16.to_le_bytes()); // bars
        out.extend([4, 0, 4]); // 4/4
        out.extend([0, 0, 0]); // the earlier layout
                               // Each string's tuning, then the standard one, top first.
        out.extend([20, 20, 25, 25, 29, 29, 34, 34, 39, 39, 46, 44]);
        out.extend(90u16.to_le_bytes());
        out.push(1); // repeats
        out.extend([0; 5]);
        out.push(0); // texts
        out.extend([0, 6, 0, 0, 0]); // six strings
        out.extend([0; 6]);
        out.push(if track { 6 } else { 0 });
        out.extend([0; 15]);
        // Notes: location = pos + 64ths of a bar per string.
        let loc = |bar: usize, pos: usize, s: usize| (bar * 6 + s) * 64 + pos;
        let notes: Vec<(usize, [u8; 2])> = vec![
            (loc(0, 0, 0), [(3 + 1) | (1 << 5), 6]), // a quarter, hammered
            (loc(0, 16, 5), [1, 0x79]),              // an eighth, beat 2
            (loc(1, 0, 2), [2 + 1, 0]),              // a whole
        ];
        out.extend((notes.len() as u16).to_le_bytes());
        for (l, d) in notes {
            out.extend([(l & 0xff) as u8, (l >> 8) as u8]);
            out.extend(d);
        }
        out.extend([1, 2]); // the repeat
        if track {
            let mut t = [0u8; 50];
            t[0] = 6;
            t[8] = 24; // a nylon guitar
            t[20..26].copy_from_slice(&GUITAR);
            t[32..36].copy_from_slice(b"Lead");
            out.extend(t);
        }
        out
    }

    #[test]
    fn reads_tabledit_2s_earlier_layout() {
        let d = read(&early_v2(false)).unwrap();
        assert_eq!(d.format, "TablEdit 2");
        assert_eq!(d.info.title, "Older");
        assert_eq!(d.tempo, 90.0);
        assert_eq!(d.measures.len(), 2);
        let t = &d.tracks[0];
        assert_eq!(t.name, "Track 1");
        assert_eq!(t.strings, vec![38, 45, 50, 55, 59, 64]);
        let v = &t.bars[0].voices[0];
        assert_eq!(v[0].dur, Duration::new(4));
        let n = v[0].note_on(5).unwrap();
        assert_eq!(n.fret, 3);
        assert!(n.fx.hammer);
        assert_eq!(v[1].dur, Duration::new(8));
        assert_eq!(v[1].note_on(0).unwrap().fret, 0);
        assert_eq!(t.bars[0].voice_ticks(0), PPQ * 4);
        let w = &t.bars[1].voices[0][0];
        assert_eq!((w.dur, w.note_on(3).unwrap().fret), (Duration::new(1), 2));

        // With the track's details at the end, they are its own.
        let d = read(&early_v2(true)).unwrap();
        let t = &d.tracks[0];
        assert_eq!(t.name, "Lead");
        assert_eq!(t.program, 24);
        assert_eq!(t.strings, vec![40, 45, 50, 55, 59, 64]);
        assert_eq!(t.bars[0].voices[0][0].note_on(5).unwrap().fret, 3);
    }

    #[test]
    fn reads_tabledit_3_06() {
        // From version 3.06, the mark is written "debt".
        let mut data = song().bytes();
        data[56..60].copy_from_slice(b"debt");
        assert!(is_v3(&data));
        assert_eq!(read(&data).unwrap().info.title, "A Song");
    }

    #[test]
    fn text_is_utf8_or_latin1() {
        assert_eq!(text("Visée".as_bytes()), "Visée");
        assert_eq!(text(b"Vis\xe9e"), "Visée");
    }
}
