//! Tab as written, to edit: the bars of a song, and for each track the
//! beats of each bar (a note value each) with the notes struck on them, on
//! their strings and frets, with their effects (bends, slides, hammer-ons,
//! palm muting, harmonics...).
//!
//! This is what a tab editor works on, and what Guitar Pro and MusicXML
//! files are read into ([`read`]) and written from ([`write`]). Playing it
//! ([`perform`]) gives timed MIDI events, and [`Document::to_song`] gives
//! the notes in milliseconds the rest of this crate works with.

mod ascii;
mod convert;
pub(crate) mod gp_read;
mod gp_write;
pub(crate) mod gpif_read;
mod gpx;
mod gtp;
mod midi;
pub(crate) mod musicxml;
pub mod perform;
mod ptb;
mod tef;

pub use ascii::write as write_ascii;
pub use convert::from_parts;
pub use midi::write as write_midi;
pub use perform::{perform, Performance};

use crate::song::{err, Result};

/// Ticks to a quarter note: whole notes down to 64ths, dotted or in
/// tuplets of 3, 5, 6 and 7, all come to whole ticks.
pub const PPQ: u32 = 3360;

/// A note value: its base (1 whole, 2 half, 4 quarter ... 64), dots, and
/// tuplet (`n` in the time of `m`; 1:1 for none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Duration {
    pub base: u8,
    pub dots: u8,
    pub tuplet: (u8, u8),
}

impl Default for Duration {
    fn default() -> Self {
        Duration::new(4)
    }
}

/// The note values there are, longest first.
pub const BASES: [u8; 7] = [1, 2, 4, 8, 16, 32, 64];

impl Duration {
    pub fn new(base: u8) -> Duration {
        Duration {
            base,
            dots: 0,
            tuplet: (1, 1),
        }
    }

    pub fn dotted(mut self, dots: u8) -> Duration {
        self.dots = dots;
        self
    }

    pub fn tuplet(mut self, n: u8, m: u8) -> Duration {
        self.tuplet = (n.max(1), m.max(1));
        self
    }

    /// The `m` a tuplet of `n` normally goes in the time of: 3 in 2, 5 in
    /// 4, 6 in 4, 7 in 4, 9 in 8...
    pub fn tuplet_of(n: u8) -> (u8, u8) {
        if n < 2 {
            return (1, 1);
        }
        let mut m = 1u8;
        while m * 2 < n {
            m *= 2;
        }
        (n, m)
    }

    pub fn is_tuplet(&self) -> bool {
        self.tuplet.0 != self.tuplet.1
    }

    /// Its length in ticks ([`PPQ`] to a quarter).
    pub fn ticks(&self) -> u32 {
        let base = PPQ as u64 * 4 / self.base.max(1) as u64;
        let mut t = base;
        let mut add = base;
        for _ in 0..self.dots.min(3) {
            add /= 2;
            t += add;
        }
        let (n, m) = self.tuplet;
        (t * m.max(1) as u64 / n.max(1) as u64) as u32
    }

    pub fn quarters(&self) -> f64 {
        self.ticks() as f64 / PPQ as f64
    }

    /// One step shorter (an eighth from a quarter), if there is one.
    pub fn shorter(mut self) -> Duration {
        if self.base < 64 {
            self.base *= 2;
        }
        self
    }

    pub fn longer(mut self) -> Duration {
        if self.base > 1 {
            self.base /= 2;
        }
        self
    }

    /// The plain or dotted values (no tuplets) that make up `ticks`,
    /// longest first: how a gap is filled with rests.
    pub fn fill(mut ticks: u32) -> Vec<Duration> {
        let mut out = Vec::new();
        while ticks > 0 {
            let fit = BASES
                .iter()
                .flat_map(|&b| [Duration::new(b).dotted(1), Duration::new(b)])
                .find(|d| d.ticks() <= ticks);
            match fit {
                Some(d) => {
                    out.push(d);
                    ticks -= d.ticks();
                }
                None => break,
            }
        }
        out
    }

    /// The value closest to `ticks` long: a plain, dotted or triplet one.
    pub fn nearest(ticks: u32) -> Duration {
        let mut best = Duration::new(4);
        let mut err = u32::MAX;
        for &b in &BASES {
            for d in [
                Duration::new(b),
                Duration::new(b).dotted(1),
                Duration::new(b).tuplet(3, 2),
            ] {
                let e = d.ticks().abs_diff(ticks);
                if e < err {
                    err = e;
                    best = d;
                }
            }
        }
        best
    }

    /// Its name: "Quarter", "Dotted eighth", "Triplet 16th"...
    pub fn name(&self) -> String {
        let base = match self.base {
            1 => "whole",
            2 => "half",
            4 => "quarter",
            8 => "eighth",
            16 => "16th",
            32 => "32nd",
            _ => "64th",
        };
        let mut s = String::new();
        match self.dots {
            0 => {}
            1 => s.push_str("dotted "),
            _ => s.push_str("double-dotted "),
        }
        if self.is_tuplet() {
            if self.tuplet == (3, 2) {
                s.push_str("triplet ");
            } else {
                s.push_str(&format!("{}:{} ", self.tuplet.0, self.tuplet.1));
            }
        }
        s.push_str(base);
        let mut c = s.chars();
        match c.next() {
            Some(f) => f.to_uppercase().chain(c).collect(),
            None => s,
        }
    }
}

/// How a note slides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Slide {
    #[default]
    None,
    /// To the next note, striking it again.
    Shift,
    /// To the next note without striking it.
    Legato,
    /// Into the note from below.
    InBelow,
    /// Into the note from above.
    InAbove,
    /// Out of the note, downwards.
    OutDown,
    /// Out of the note, upwards.
    OutUp,
}

/// A harmonic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Harmonic {
    #[default]
    None,
    Natural,
    Artificial,
    Tapped,
    Pinch,
    Semi,
}

/// A bend: points across the note, each (position 0..=60 across its
/// length, value in hundredths of a tone: 100 a whole step).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Bend {
    pub points: Vec<(u8, i16)>,
}

impl Bend {
    /// A plain bend up by `value` (hundredths of a tone) and held.
    pub fn up(value: i16) -> Bend {
        Bend {
            points: vec![(0, 0), (15, value), (60, value)],
        }
    }

    /// Up and back down again.
    pub fn up_release(value: i16) -> Bend {
        Bend {
            points: vec![(0, 0), (15, value), (30, value), (45, 0), (60, 0)],
        }
    }

    /// Pre-bent and released.
    pub fn release(value: i16) -> Bend {
        Bend {
            points: vec![(0, value), (20, value), (40, 0), (60, 0)],
        }
    }

    /// Its value (semitones) at `pos` (0..=1 across the note).
    pub fn semitones_at(&self, pos: f64) -> f64 {
        let x = pos.clamp(0.0, 1.0) * 60.0;
        let pts = &self.points;
        if pts.is_empty() {
            return 0.0;
        }
        let mut prev = pts[0];
        if x <= prev.0 as f64 {
            return prev.1 as f64 / 50.0;
        }
        for &p in &pts[1..] {
            if x <= p.0 as f64 {
                let span = (p.0 as f64 - prev.0 as f64).max(1e-9);
                let t = (x - prev.0 as f64) / span;
                return (prev.1 as f64 + (p.1 - prev.1) as f64 * t) / 50.0;
            }
            prev = p;
        }
        prev.1 as f64 / 50.0
    }

    /// The highest it goes, in hundredths of a tone.
    pub fn peak(&self) -> i16 {
        self.points.iter().map(|p| p.1).max().unwrap_or(0)
    }
}

/// A grace note before a note: struck on its fret just before (or on)
/// the beat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Grace {
    pub fret: u8,
    /// 16, 32 or 64: how long it lasts.
    pub base: u8,
    pub dead: bool,
    /// On the beat (taking time from the note) rather than before it.
    pub on_beat: bool,
    /// 0 none, 1 slide, 2 bend, 3 hammer.
    pub transition: u8,
}

/// What is done to a note.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct NoteFx {
    /// Dead (muted): a percussive click, no pitch.
    pub dead: bool,
    /// A ghost note: played quietly (shown in brackets).
    pub ghost: bool,
    pub accent: bool,
    pub heavy_accent: bool,
    /// Hammered on or pulled off to the next note on its string.
    pub hammer: bool,
    pub let_ring: bool,
    pub palm_mute: bool,
    pub staccato: bool,
    pub vibrato: bool,
    pub slide: Slide,
    pub bend: Option<Bend>,
    pub harmonic: Harmonic,
    pub grace: Option<Grace>,
    /// Trilled with this fret, in notes of this base (16, 32, 64).
    pub trill: Option<(u8, u8)>,
    /// Tremolo picked in notes of this base (8, 16, 32).
    pub tremolo: Option<u8>,
    /// Fingering: left hand (1-4, 5 the thumb; 0 none), right hand (p i m a c).
    pub left_finger: u8,
    pub right_finger: u8,
}

/// A note: struck on a string at a fret.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Note {
    /// 0 is the lowest string.
    pub string: u8,
    /// The fret (for drums, the General MIDI drum).
    pub fret: u8,
    pub velocity: u8,
    /// Holds on the note before it on this string rather than striking.
    pub tie: bool,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "plain"))]
    pub fx: NoteFx,
}

/// Forte, the loudness notes are given unless something says otherwise.
pub const FORTE: u8 = 95;

/// The dynamic marks, softest first, with the velocity of each.
pub const DYNAMICS: [(&str, u8); 8] = [
    ("ppp", 15),
    ("pp", 31),
    ("p", 47),
    ("mp", 63),
    ("mf", 79),
    ("f", 95),
    ("ff", 111),
    ("fff", 127),
];

/// The dynamic mark nearest a velocity.
pub fn dynamic_name(velocity: u8) -> &'static str {
    DYNAMICS
        .iter()
        .min_by_key(|d| d.1.abs_diff(velocity))
        .map(|d| d.0)
        .unwrap_or("f")
}

/// The velocity of the dynamic mark nearest `velocity`.
pub fn dynamic_vel(velocity: u8) -> u8 {
    DYNAMICS
        .iter()
        .min_by_key(|d| d.1.abs_diff(velocity))
        .map(|d| d.1)
        .unwrap_or(FORTE)
}

impl Note {
    pub fn new(string: u8, fret: u8) -> Note {
        Note {
            string,
            fret,
            velocity: FORTE,
            tie: false,
            fx: NoteFx::default(),
        }
    }

    /// Puts it at another fret, with what goes with it (a grace note, a
    /// trill) as far away as it was.
    pub fn set_fret(&mut self, fret: u8) {
        let by = fret as i32 - self.fret as i32;
        let moved = |f: u8| (f as i32 + by).clamp(0, 127) as u8;
        self.fret = fret;
        if let Some(g) = &mut self.fx.grace {
            g.fret = moved(g.fret);
        }
        if let Some(t) = &mut self.fx.trill {
            t.0 = moved(t.0);
        }
    }
}

/// A strum across a chord.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Stroke {
    #[default]
    None,
    /// From the lowest string up.
    Down,
    Up,
}

/// Slapped, popped or tapped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Technique {
    #[default]
    None,
    Tap,
    Slap,
    Pop,
}

/// What is done to a whole beat.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct BeatFx {
    pub stroke: Stroke,
    /// Picked down (1) or up (2).
    pub pick: u8,
    pub technique: Technique,
    pub fade_in: bool,
    /// Whammy bar: the same points as a bend (hundredths of a tone, may
    /// go below 0).
    pub tremolo_bar: Option<Bend>,
    pub chord: Option<String>,
}

/// A chord, a note or a rest (no notes) in one voice of a bar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Beat {
    pub dur: Duration,
    pub notes: Vec<Note>,
    /// Text written above it.
    pub text: Option<String>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "plain"))]
    pub fx: BeatFx,
}

impl Beat {
    pub fn rest(dur: Duration) -> Beat {
        Beat {
            dur,
            ..Default::default()
        }
    }

    pub fn is_rest(&self) -> bool {
        self.notes.is_empty()
    }

    pub fn note_on(&self, string: u8) -> Option<&Note> {
        self.notes.iter().find(|n| n.string == string)
    }

    pub fn note_on_mut(&mut self, string: u8) -> Option<&mut Note> {
        self.notes.iter_mut().find(|n| n.string == string)
    }
}

/// One track's bar: a voice or two of beats.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Bar {
    pub voices: Vec<Vec<Beat>>,
}

impl Default for Bar {
    fn default() -> Self {
        Bar {
            voices: vec![Vec::new()],
        }
    }
}

impl Bar {
    /// A bar of one rest `ticks` long (or the rests that fill it).
    pub fn rests(ticks: u32) -> Bar {
        Bar {
            voices: vec![Duration::fill(ticks).into_iter().map(Beat::rest).collect()],
        }
    }

    pub fn voice(&self, v: usize) -> &[Beat] {
        self.voices.get(v).map_or(&[], |b| b.as_slice())
    }

    /// The ticks a voice's beats add up to.
    pub fn voice_ticks(&self, v: usize) -> u32 {
        self.voice(v).iter().map(|b| b.dur.ticks()).sum()
    }

    /// Whether nothing is played in it.
    pub fn is_empty(&self) -> bool {
        self.voices.iter().flatten().all(Beat::is_rest)
    }
}

/// A bar's heading, the same in every track.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MeasureHead {
    pub sig: (u8, u8),
    /// The tempo changes to this at the bar's start (quarter notes a minute).
    pub tempo: Option<f64>,
    pub repeat_open: bool,
    /// A repeat ends here, going back this many times (0: none).
    pub repeat_close: u8,
    /// Alternate ending: the passes through the repeat it is played on, as
    /// bits (1 the first pass); 0 on every pass.
    pub endings: u32,
    /// A rehearsal mark ("Verse", "Chorus").
    pub marker: Option<String>,
    /// The key: sharps (positive) or flats (negative), and minor.
    pub key: i8,
    pub minor: bool,
    /// Eighths swung (played as triplets).
    pub swing: bool,
}

impl MeasureHead {
    pub fn new(sig: (u8, u8)) -> MeasureHead {
        MeasureHead {
            sig,
            tempo: None,
            repeat_open: false,
            repeat_close: 0,
            endings: 0,
            marker: None,
            key: 0,
            minor: false,
            swing: false,
        }
    }

    /// Its length in ticks.
    pub fn ticks(&self) -> u32 {
        self.sig.0.max(1) as u32 * PPQ * 4 / self.sig.1.max(1) as u32
    }

    pub fn quarters(&self) -> f64 {
        self.ticks() as f64 / PPQ as f64
    }
}

/// An instrument's part, all through the song.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Track {
    pub name: String,
    /// General MIDI program.
    pub program: u8,
    pub drums: bool,
    /// Open strings, lowest first, as MIDI keys (without the capo).
    pub strings: Vec<u8>,
    pub capo: u8,
    /// Frets on the neck.
    pub frets: u8,
    /// MIDI volume and pan (64 the middle).
    pub volume: u8,
    pub pan: u8,
    pub color: (u8, u8, u8),
    pub mute: bool,
    pub solo: bool,
    /// One for each of the song's bars.
    pub bars: Vec<Bar>,
}

/// Standard tuning, lowest first: E A D G B E.
pub const STANDARD: [u8; 6] = [40, 45, 50, 55, 59, 64];
/// A bass: E A D G.
pub const BASS: [u8; 4] = [28, 33, 38, 43];
/// What a drum track is given as strings (Guitar Pro gives them six).
pub const DRUM_STRINGS: [u8; 6] = [0, 0, 0, 0, 0, 0];

impl Track {
    pub fn guitar(name: impl Into<String>) -> Track {
        Track {
            name: name.into(),
            program: 25,
            drums: false,
            strings: STANDARD.to_vec(),
            capo: 0,
            frets: 24,
            volume: 100,
            pan: 64,
            color: (255, 0, 0),
            mute: false,
            solo: false,
            bars: Vec::new(),
        }
    }

    pub fn bass(name: impl Into<String>) -> Track {
        Track {
            program: 33,
            strings: BASS.to_vec(),
            ..Track::guitar(name)
        }
    }

    pub fn drums(name: impl Into<String>) -> Track {
        Track {
            program: 0,
            drums: true,
            strings: DRUM_STRINGS.to_vec(),
            ..Track::guitar(name)
        }
    }

    /// The key a note sounds (with the capo).
    pub fn key_of(&self, n: &Note) -> u8 {
        if self.drums {
            return n.fret;
        }
        let open = self.strings.get(n.string as usize).copied().unwrap_or(40);
        (open as u32 + self.capo as u32 + n.fret as u32).min(127) as u8
    }

    /// Its tuning written out, lowest first: "E A D G B E".
    pub fn tuning_name(&self) -> String {
        const NAMES: [&str; 12] = [
            "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
        ];
        self.strings
            .iter()
            .map(|&k| NAMES[k as usize % 12])
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// What a song is called, who wrote it, and the like.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Info {
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub album: String,
    pub words: String,
    pub music: String,
    pub copyright: String,
    pub tab_by: String,
    pub instructions: String,
    pub notice: String,
}

/// A song written as tab.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Document {
    pub info: Info,
    /// Quarter notes a minute at the start.
    pub tempo: f64,
    pub measures: Vec<MeasureHead>,
    pub tracks: Vec<Track>,
    /// The format it was read from ("Guitar Pro 5", "MusicXML"...).
    pub format: String,
}

/// Nothing but what it is without being set: left out when written.
#[cfg(feature = "serde")]
fn plain<T: Default + PartialEq>(t: &T) -> bool {
    *t == T::default()
}

/// The file formats [`read`] reads (by extension).
pub const READS: &[&str] = &[
    "gp3", "gp4", "gp5", "gpx", "gp", "musicxml", "mxl", "xml", "ptb", "gtp", "tef",
];
/// The file formats [`write`] writes (by extension).
pub const WRITES: &[&str] = &["gp5", "musicxml", "mxl", "mid", "txt"];

/// Reads the tab file called `name`: as what its contents say it is (see
/// [`sniff`]), or else as its extension says.
pub fn read(name: &str, data: &[u8]) -> Result<Document> {
    let ext = sniff(data)
        .map(str::to_string)
        .unwrap_or_else(|| extension(name));
    let mut doc = match ext.as_str() {
        "gp3" | "gp4" | "gp5" => gp_read::read(data)?,
        "gpx" => gpif_read::read_gpif(&gpx::score(data)?, "Guitar Pro 6")?,
        "gp" => gpif_read::read_gp(data)?,
        "musicxml" | "xml" => musicxml::read(data)?,
        "mxl" => musicxml::read_mxl(data)?,
        "ptb" => ptb::read(data)?,
        "tef" => tef::read(data)?,
        // Guitar Pro 1 and 2, or a later Guitar Pro file named the old way.
        "gtp" if gtp::version(data).is_some() => gtp::read(data)?,
        "gtp" => gp_read::read(data)?,
        _ => return err(format!("can't read .{ext} files as tab")),
    };
    doc.normalize();
    Ok(doc)
}

/// The format a tab file's contents say it is, as the extension it should
/// have ("gtp", "gp5", "ptb"...), or None if they don't say. Files are
/// often passed around misnamed (a Guitar Pro 1 file called `.gp3`), so
/// this, not the name, decides how a file is read.
pub fn sniff(data: &[u8]) -> Option<&'static str> {
    if gtp::version(data).is_some() {
        return Some("gtp");
    }
    if let Some(&n) = data.first() {
        if let Some(head) = data.get(1..1 + (n as usize).min(30)) {
            if let Ok((major, _)) = gp_read::version(&String::from_utf8_lossy(head)) {
                return Some(match major {
                    3 => "gp3",
                    4 => "gp4",
                    _ => "gp5",
                });
            }
        }
    }
    if tef::is_v3(data) {
        return Some("tef");
    }
    match data.get(..4)? {
        b"BCFZ" | b"BCFS" => return Some("gpx"),
        b"ptab" => return Some("ptb"),
        b"PK\x03\x04" => {
            let zip = zip::ZipArchive::new(std::io::Cursor::new(data)).ok()?;
            let has = |n: &str| zip.file_names().any(|f| f == n);
            if has("Content/score.gpif") {
                return Some("gp");
            }
            let xml = zip
                .file_names()
                .any(|f| f.ends_with(".musicxml") || f.ends_with(".xml"));
            return (has("META-INF/container.xml") || xml).then_some("mxl");
        }
        _ => {}
    }
    // MusicXML: text, a score near the start (after the XML declaration,
    // the doctype and perhaps comments).
    let head = String::from_utf8_lossy(&data[..data.len().min(4096)]);
    let text = head.trim_start_matches('\u{feff}').trim_start();
    (text.starts_with('<')
        && (head.contains("<score-partwise") || head.contains("<score-timewise")))
    .then_some("musicxml")
}

/// The extension `name` should have instead of its own, if its contents
/// (`data`) say it's another format (see [`sniff`]).
pub fn misnamed(name: &str, data: &[u8]) -> Option<&'static str> {
    let real = sniff(data)?;
    let ext = extension(name);
    let fine = ext == real || (real == "musicxml" && ext == "xml");
    (!fine).then_some(real)
}

/// What a tab format is called, by its extension.
pub fn format_name(ext: &str) -> &'static str {
    match ext {
        "gtp" => "Guitar Pro 1 or 2",
        "gp3" => "Guitar Pro 3",
        "gp4" => "Guitar Pro 4",
        "gp5" => "Guitar Pro 5",
        "gpx" => "Guitar Pro 6",
        "gp" => "Guitar Pro 7 or 8",
        "ptb" => "Power Tab",
        "tef" => "TablEdit",
        "musicxml" | "xml" => "MusicXML",
        "mxl" => "compressed MusicXML",
        _ => "tab",
    }
}

/// Writes the document in the format its file name's extension says.
pub fn write(doc: &Document, name: &str) -> Result<Vec<u8>> {
    let ext = extension(name);
    Ok(match ext.as_str() {
        "gp5" => gp_write::write(doc),
        "musicxml" | "xml" => musicxml::write(doc).into_bytes(),
        "mxl" => musicxml::write_mxl(doc)?,
        "mid" | "midi" => midi::write(doc),
        "txt" => ascii::write(doc, None, 100).into_bytes(),
        _ => return err(format!("can't write .{ext} files")),
    })
}

/// A file name's extension, lowercase.
pub fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Windows-1252's characters 128 to 159 (curly quotes, dashes, the euro):
/// the rest of it is Latin-1.
const CP1252: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{8D}', '\u{017D}', '\u{8F}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{9D}', '\u{017E}', '\u{0178}',
];

/// A character of the 8-bit text these programs write (Windows-1252).
pub(crate) fn from_1252(b: u8) -> char {
    match b {
        128..=159 => CP1252[b as usize - 128],
        b => b as char,
    }
}

/// A character in Windows-1252, if it has it.
pub(crate) fn to_1252(c: char) -> Option<u8> {
    if let Some(i) = CP1252.iter().position(|&x| x == c) {
        return Some(128 + i as u8);
    }
    u8::try_from(c as u32).ok()
}

/// Puts tempo changes on bars, each (its bar, how far into it from 0 to 1,
/// beats a minute), in order: a bar has one tempo, from its start, so a
/// change in its second half waits for the next. Of several, the last
/// stands: the bars after are played at it.
pub(crate) fn place_tempos(measures: &mut [MeasureHead], changes: &[(usize, f64, f64)]) {
    for &(bar, at, bpm) in changes {
        let bar = bar + (at >= 0.5) as usize;
        if let Some(m) = measures.get_mut(bar).filter(|_| bpm > 0.0) {
            m.tempo = Some(bpm);
        }
    }
}

impl Default for Document {
    fn default() -> Self {
        Document::new()
    }
}

impl Document {
    /// A new song: a guitar in standard tuning, and some empty bars of 4/4.
    pub fn new() -> Document {
        let mut doc = Document {
            info: Info {
                title: "Untitled".into(),
                ..Default::default()
            },
            tempo: 120.0,
            measures: Vec::new(),
            tracks: vec![Track::guitar("Guitar")],
            format: String::new(),
        };
        for _ in 0..8 {
            doc.push_measure();
        }
        doc
    }

    /// Adds a bar at the end, like the last (rests in every track).
    pub fn push_measure(&mut self) {
        let i = self.measures.len();
        self.insert_measure(i);
    }

    /// Adds a bar before bar `i` with the time signature of the bar
    /// before it, rests in every track.
    pub fn insert_measure(&mut self, i: usize) {
        let i = i.min(self.measures.len());
        let sig = if i > 0 {
            self.measures[i - 1].sig
        } else {
            self.measures.first().map_or((4, 4), |m| m.sig)
        };
        let mut head = MeasureHead::new(sig);
        // (Before the first bar: like the first.)
        if let Some(prev) = self.measures.get(i.saturating_sub(1)) {
            head.key = prev.key;
            head.minor = prev.minor;
            head.swing = prev.swing;
        }
        let ticks = head.ticks();
        self.measures.insert(i, head);
        for t in &mut self.tracks {
            t.bars.insert(i.min(t.bars.len()), Bar::rests(ticks));
        }
    }

    /// Takes bar `i` out of every track. A tempo change there passes to the
    /// bar after it, so the bars left keep their tempo.
    pub fn remove_measure(&mut self, i: usize) {
        if i >= self.measures.len() {
            return;
        }
        let gone = self.measures.remove(i);
        if let (Some(t), Some(next)) = (gone.tempo, self.measures.get_mut(i)) {
            next.tempo.get_or_insert(t);
        }
        self.tempo_first();
        for t in &mut self.tracks {
            if i < t.bars.len() {
                t.bars.remove(i);
            }
        }
    }

    /// Adds a track, its bars all rests.
    pub fn add_track(&mut self, mut track: Track) -> usize {
        track.bars = self
            .measures
            .iter()
            .map(|m| Bar::rests(m.ticks()))
            .collect();
        self.tracks.push(track);
        self.tracks.len() - 1
    }

    /// The song's tempo is its first bar's: a change there is the tempo.
    fn tempo_first(&mut self) {
        if let Some(t) = self.measures.first_mut().and_then(|m| m.tempo.take()) {
            self.tempo = t;
        }
    }

    /// The tempo at the start of bar `i`.
    pub fn tempo_at(&self, i: usize) -> f64 {
        self.measures[..=i.min(self.measures.len().saturating_sub(1))]
            .iter()
            .rev()
            .find_map(|m| m.tempo)
            .unwrap_or(self.tempo)
    }

    /// Puts things right after reading or editing: every track has a bar
    /// for each of the song's, every bar a first voice, every voice of a
    /// bar that is short of the time signature is filled out with rests
    /// (empty voices beyond the first are left empty), and loses rests at
    /// its end past the time signature (a whole rest standing for an empty
    /// bar of 3/4, say); notes on strings the track has, at most one note
    /// to a string, in string order; a tempo on the first bar is the song's.
    pub fn normalize(&mut self) {
        if self.measures.is_empty() {
            self.measures.push(MeasureHead::new((4, 4)));
        }
        if self.tracks.is_empty() {
            self.tracks.push(Track::guitar("Guitar"));
        }
        self.tempo_first();
        if !(1.0..=1000.0).contains(&self.tempo) {
            self.tempo = 120.0;
        }
        let heads = self.measures.clone();
        for t in &mut self.tracks {
            if t.strings.is_empty() {
                t.strings = if t.drums {
                    DRUM_STRINGS.to_vec()
                } else {
                    STANDARD.to_vec()
                };
            }
            if t.frets == 0 {
                t.frets = 24;
            }
            let n_strings = t.strings.len() as u8;
            t.bars.truncate(heads.len());
            while t.bars.len() < heads.len() {
                t.bars.push(Bar::default());
            }
            for (bar, head) in t.bars.iter_mut().zip(&heads) {
                if bar.voices.is_empty() {
                    bar.voices.push(Vec::new());
                }
                for (v, voice) in bar.voices.iter_mut().enumerate() {
                    for b in voice.iter_mut() {
                        b.notes.retain(|n| n.string < n_strings);
                        b.notes.sort_by_key(|n| n.string);
                        b.notes.dedup_by_key(|n| n.string);
                    }
                    let some = !voice.is_empty();
                    let mut have: u32 = voice.iter().map(|b| b.dur.ticks()).sum();
                    while have > head.ticks() && voice.last().is_some_and(Beat::is_rest) {
                        have -= voice.pop().map_or(0, |b| b.dur.ticks());
                    }
                    if (v == 0 || some) && have < head.ticks() {
                        voice.extend(
                            Duration::fill(head.ticks() - have)
                                .into_iter()
                                .map(Beat::rest),
                        );
                    }
                }
                while bar.voices.len() > 1
                    && bar
                        .voices
                        .last()
                        .is_some_and(|v| v.iter().all(Beat::is_rest))
                {
                    bar.voices.pop();
                }
            }
        }
    }

    /// Bars in the order they are played, repeats taken as often as they
    /// ask, alternate endings in their places.
    pub fn play_order(&self) -> Vec<usize> {
        let ms: Vec<crate::song::Measure> = self
            .measures
            .iter()
            .map(|m| crate::song::Measure {
                sig: m.sig,
                repeat_open: m.repeat_open,
                repeat_close: m.repeat_close as u32,
                endings: m.endings,
            })
            .collect();
        crate::song::play_order(&ms)
    }

    /// The song as notes in milliseconds, each track a part on its
    /// strings, with the bars as played: what the rest of this crate (and
    /// a player) works with.
    pub fn to_song(&self) -> crate::Song {
        perform::to_song(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Guitar Pro header: its length, then the text in 30 bytes.
    fn gp_head(s: &str) -> Vec<u8> {
        let mut v = vec![s.len() as u8];
        v.extend(s.bytes());
        v.resize(31, 0);
        v
    }

    #[test]
    fn sniffs_formats_from_contents() {
        assert_eq!(sniff(&gp_head("FICHIER GUITARE PRO v1.04")), Some("gtp"));
        assert_eq!(sniff(&gp_head("FICHIER GUITAR PRO v2.21")), Some("gtp"));
        assert_eq!(sniff(&gp_head("FICHIER GUITAR PRO v3.00")), Some("gp3"));
        assert_eq!(sniff(&gp_head("FICHIER GUITAR PRO L4.06")), Some("gp4"));
        assert_eq!(sniff(&gp_head("FICHIER GUITAR PRO v5.00")), Some("gp5"));
        assert_eq!(sniff(b"BCFZ...."), Some("gpx"));
        assert_eq!(sniff(b"ptab\x04\x00"), Some("ptb"));
        let xml = "\u{feff}<?xml version=\"1.0\"?>\n<!DOCTYPE score-partwise>\n<score-partwise>";
        assert_eq!(sniff(xml.as_bytes()), Some("musicxml"));
        assert_eq!(sniff(b"<html></html>"), None);
        assert_eq!(sniff(b""), None);
        assert_eq!(sniff(b"hello"), None);
        // Zips: told apart by what's in them.
        let mxl = musicxml::write_mxl(&Document::new()).unwrap();
        assert_eq!(sniff(&mxl), Some("mxl"));
    }

    #[test]
    fn misnamed_files_are_noticed() {
        let gtp = gp_head("FICHIER GUITARE PRO v1.04");
        assert_eq!(misnamed("Song.gp3", &gtp), Some("gtp"));
        assert_eq!(misnamed("Song.GTP", &gtp), None);
        let gp5 = gp_write::write(&Document::new());
        assert_eq!(misnamed("Song.gp3", &gp5), Some("gp5"));
        assert_eq!(misnamed("Song.gp5", &gp5), None);
        let xml = musicxml::write(&Document::new());
        assert_eq!(misnamed("Song.xml", xml.as_bytes()), None);
        assert_eq!(misnamed("Song.musicxml", xml.as_bytes()), None);
        assert_eq!(misnamed("Song.mxl", xml.as_bytes()), Some("musicxml"));
        // Contents that say nothing: the name stands.
        assert_eq!(misnamed("Song.gp3", b"junk"), None);
    }

    #[test]
    fn misnamed_files_are_read_as_what_they_are() {
        let gp5 = gp_write::write(&Document::new());
        assert_eq!(read("Song.gp3", &gp5).unwrap().format, "Guitar Pro 5");
        let xml = musicxml::write(&Document::new());
        assert_eq!(read("Song.gp5", xml.as_bytes()).unwrap().format, "MusicXML");
    }

    #[test]
    fn durations() {
        assert_eq!(Duration::new(4).ticks(), PPQ);
        assert_eq!(Duration::new(8).dotted(1).ticks(), PPQ * 3 / 4);
        assert_eq!(Duration::new(8).tuplet(3, 2).ticks(), PPQ / 3);
        assert_eq!(Duration::new(16).tuplet(5, 4).ticks(), PPQ / 5);
        assert_eq!(Duration::new(16).tuplet(7, 4).ticks(), PPQ / 7);
        assert_eq!(Duration::new(64).ticks() * 16, PPQ);
        assert_eq!(Duration::tuplet_of(3), (3, 2));
        assert_eq!(Duration::tuplet_of(6), (6, 4));
        assert_eq!(Duration::fill(PPQ * 3), vec![Duration::new(2).dotted(1)]);
        assert_eq!(Duration::nearest(PPQ / 3), Duration::new(8).tuplet(3, 2));
        assert_eq!(Duration::new(8).dotted(1).name(), "Dotted eighth");
    }

    #[test]
    fn new_document_is_whole_rests() {
        let d = Document::new();
        assert_eq!(d.measures.len(), 8);
        assert_eq!(d.tracks[0].bars.len(), 8);
        assert_eq!(
            d.tracks[0].bars[0].voices[0],
            vec![Beat::rest(Duration::new(1))]
        );
    }

    #[test]
    fn normalize_fills_bars() {
        let mut d = Document::new();
        d.tracks[0].bars[0].voices[0] = vec![Beat {
            dur: Duration::new(4),
            notes: vec![Note::new(9, 3), Note::new(0, 3), Note::new(0, 5)],
            ..Default::default()
        }];
        d.normalize();
        let v = &d.tracks[0].bars[0].voices[0];
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].notes.len(), 1);
        assert_eq!(v[1].dur, Duration::new(2).dotted(1));
    }

    #[test]
    fn bends() {
        let b = Bend::up(100);
        assert_eq!(b.semitones_at(0.0), 0.0);
        assert_eq!(b.semitones_at(1.0), 2.0);
        assert!((b.semitones_at(0.125) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn normalize_takes_off_rests_past_the_bar() {
        // A whole rest standing for an empty bar of 3/4; a full bar with a
        // rest after it. What is played stays, however long.
        let mut d = Document::new();
        d.measures[0].sig = (3, 4);
        d.measures[1].tempo = Some(90.0);
        d.measures[0].tempo = Some(80.0);
        let half = |notes: Vec<Note>| Beat {
            dur: Duration::new(2),
            notes,
            ..Default::default()
        };
        let n = || vec![Note::new(0, 3)];
        d.tracks[0].bars[0].voices[0] = vec![Beat::rest(Duration::new(1))];
        d.tracks[0].bars[1].voices[0] = vec![half(n()), half(n()), half(vec![])];
        d.tracks[0].bars[2].voices[0] = vec![half(n()), half(n()), half(n())];
        d.normalize();
        let b = &d.tracks[0].bars;
        assert_eq!(b[0].voices[0], vec![Beat::rest(Duration::new(2).dotted(1))]);
        assert_eq!(b[1].voices[0].len(), 2);
        assert_eq!(b[2].voices[0].len(), 3);
        // The first bar's tempo is the song's.
        assert_eq!((d.tempo, d.measures[0].tempo), (80.0, None));
    }

    #[test]
    fn bars_added_and_taken_out_keep_key_and_tempo() {
        let mut d = Document::new();
        d.measures[0].key = 2;
        d.measures[0].minor = true;
        d.insert_measure(0);
        assert_eq!((d.measures[0].key, d.measures[0].minor), (2, true));
        d.measures[2].tempo = Some(90.0);
        d.measures[5].tempo = Some(70.0);
        d.remove_measure(2);
        assert_eq!((d.tempo_at(1), d.tempo_at(2)), (120.0, 90.0));
        assert_eq!(d.measures[4].tempo, Some(70.0));
        d.remove_measure(0);
        d.remove_measure(0);
        assert_eq!((d.tempo, d.measures[0].tempo), (90.0, None));
    }

    #[test]
    fn tempo_changes_go_to_the_nearest_bar() {
        let mut d = Document::new();
        place_tempos(
            &mut d.measures,
            &[
                (0, 0.75, 60.0),
                (2, 0.0, 100.0),
                (2, 0.25, 90.0),
                (7, 0.9, 50.0),
            ],
        );
        let t: Vec<Option<f64>> = d.measures.iter().map(|m| m.tempo).collect();
        assert_eq!(t[..3], [None, Some(60.0), Some(90.0)]);
        assert_eq!(t[3..], [None; 5]);
    }

    #[test]
    fn windows_text() {
        assert_eq!(from_1252(0x92), '\u{2019}');
        for b in 0..=255u8 {
            assert_eq!(to_1252(from_1252(b)), Some(b));
        }
        assert_eq!(to_1252('\u{4E00}'), None);
    }
}
