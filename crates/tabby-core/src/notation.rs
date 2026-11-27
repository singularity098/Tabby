//! Standard notation above (or instead of) the tab: each row's bars on a
//! five-line staff, from the document's own beats, so every note value,
//! dot, tuplet, rest and tie is exact. Guitars and basses are written an
//! octave above how they sound (guitar on the treble clef, bass on the
//! bass clef), with the bar's key signature; a drum track on a percussion
//! staff. Everything is drawn as lines, curves and dots ([`crate::paint`]),
//! so it needs no music font and prints the same.

use tablature::doc::{Duration, PPQ};
pub use tablature::staff::Clef;

use crate::paint::{Dot, Label, Layer, Seg, TextKind};

/// What a row's notation is drawn with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ink {
    pub segs: Vec<Seg>,
    pub dots: Vec<Dot>,
    pub labels: Vec<Label>,
}

/// A staff in a row: its top line, the space between lines, its clef.
#[derive(Clone, Copy, Debug)]
pub struct Staff {
    pub top: f32,
    pub sp: f32,
    pub clef: Clef,
    /// Semitones it is written above how it sounds.
    pub octave: i32,
    pub drums: bool,
}

impl Staff {
    pub fn for_track(t: &tablature::doc::Track, top: f32, sp: f32) -> Staff {
        let (clef, octave) = if t.drums {
            (Clef::Treble, 0)
        } else {
            Clef::for_strings(&t.strings)
        };
        Staff {
            top,
            sp,
            clef,
            octave,
            drums: t.drums,
        }
    }

    /// Where position `pos` is: 0 the bottom line, 8 the top line.
    pub fn y(&self, pos: i32) -> f32 {
        self.top + (8 - pos) as f32 * self.sp / 2.0
    }

    pub fn bottom(&self) -> f32 {
        self.top + 4.0 * self.sp
    }

    fn rx(&self) -> f32 {
        self.sp * 0.62
    }

    fn clef_bottom(&self) -> i32 {
        match self.clef {
            Clef::Treble => 5 * 7 + 2,
            Clef::Bass => 3 * 7 + 4,
        }
    }

    /// A sounding key's place on the staff, its letter's alteration, and
    /// whether it is drawn as a cross (drums' cymbals, dead notes).
    fn place(&self, key: u8, ksig: i8) -> (i32, i32, i8) {
        if self.drums {
            let (pos, _) = drum_place(key);
            return (pos, 0, 0);
        }
        let k = (key as i32 + self.octave).clamp(0, 127);
        let (letter, alter) = spell((k % 12) as u8, ksig);
        let step = (k / 12) * 7 + letter;
        (step - self.clef_bottom(), step, alter)
    }

    /// The highest and lowest positions a track's notes are written at.
    pub fn range(&self, t: &tablature::doc::Track) -> (i32, i32) {
        let (mut lo, mut hi) = (0, 8);
        for bar in &t.bars {
            for v in &bar.voices {
                for b in v {
                    for n in &b.notes {
                        let (p, _, _) = self.place(t.key_of(n), 0);
                        lo = lo.min(p);
                        hi = hi.max(p);
                    }
                }
            }
        }
        (lo, hi)
    }
}

/// A drum's place on the percussion staff, and whether its head is a cross.
fn drum_place(key: u8) -> (i32, bool) {
    match key {
        35 | 36 => (1, false),
        37..=40 => (5, false),
        41 | 43 => (3, false),
        45 | 47 => (6, false),
        48 | 50 => (7, false),
        42 | 46 => (9, true),
        44 => (-1, true),
        49 | 52 | 55 | 57 => (10, true),
        51 | 53 | 59 => (8, true),
        _ => (5, false),
    }
}

/// A pitch class's letter (0 C … 6 B) and sharp (1) or flat (-1): with
/// sharps in a sharp key, flats in a flat key, and as guitarists read it
/// (F#, C#, but Bb, Eb, Ab) in C.
fn spell(pc: u8, ksig: i8) -> (i32, i8) {
    const GUITAR: [(i32, i8); 12] = [
        (0, 0),
        (0, 1),
        (1, 0),
        (2, -1),
        (2, 0),
        (3, 0),
        (3, 1),
        (4, 0),
        (5, -1),
        (5, 0),
        (6, -1),
        (6, 0),
    ];
    const SHARP: [(i32, i8); 12] = [
        (0, 0),
        (0, 1),
        (1, 0),
        (1, 1),
        (2, 0),
        (3, 0),
        (3, 1),
        (4, 0),
        (4, 1),
        (5, 0),
        (5, 1),
        (6, 0),
    ];
    const FLAT: [(i32, i8); 12] = [
        (0, 0),
        (1, -1),
        (1, 0),
        (2, -1),
        (2, 0),
        (3, 0),
        (4, -1),
        (4, 0),
        (5, -1),
        (5, 0),
        (6, -1),
        (6, 0),
    ];
    let t = match ksig {
        k if k > 0 => &SHARP,
        k if k < 0 => &FLAT,
        _ => &GUITAR,
    };
    t[pc as usize % 12]
}

/// Sharps go on F C G D A E B, flats on B E A D G C F.
const SHARP_ORDER: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];
const FLAT_ORDER: [i32; 7] = [6, 2, 5, 1, 4, 0, 3];

/// How the key signature alters a letter.
fn key_alter(letter: i32, ksig: i8) -> i8 {
    let n = ksig.unsigned_abs().min(7) as usize;
    if ksig > 0 && SHARP_ORDER[..n].contains(&letter) {
        1
    } else if ksig < 0 && FLAT_ORDER[..n].contains(&letter) {
        -1
    } else {
        0
    }
}

/// How wide a key signature of `ksig` is drawn.
pub fn key_width(ksig: i8, sp: f32) -> f32 {
    ksig.unsigned_abs().min(7) as f32 * sp * 0.95
}

/// How wide the clef is drawn at the start of a row.
pub fn clef_width(sp: f32) -> f32 {
    sp * 3.4
}

fn seg(layer: Layer, x0: f32, y0: f32, x1: f32, y1: f32) -> Seg {
    Seg {
        layer,
        x0,
        y0,
        x1,
        y1,
        curve: None,
        curve2: None,
    }
}

fn quad(x0: f32, y0: f32, cx: f32, cy: f32, x1: f32, y1: f32) -> Seg {
    Seg {
        layer: Layer::Ink,
        x0,
        y0,
        x1,
        y1,
        curve: Some((cx, cy)),
        curve2: None,
    }
}

/// SVG path data (absolute M, L and C only), placed by `f`.
fn path(ink: &mut Ink, d: &str, layer: Layer, f: impl Fn(f32, f32) -> (f32, f32)) {
    let mut nums = Vec::new();
    let mut cmd = ' ';
    let mut at = (0.0, 0.0);
    let flush = |cmd: char, nums: &mut Vec<f32>, at: &mut (f32, f32), ink: &mut Ink| {
        match cmd {
            'M' if nums.len() >= 2 => *at = (nums[0], nums[1]),
            'L' if nums.len() >= 2 => {
                let (a, b) = (f(at.0, at.1), f(nums[0], nums[1]));
                ink.segs.push(seg(layer, a.0, a.1, b.0, b.1));
                *at = (nums[0], nums[1]);
            }
            'C' if nums.len() >= 6 => {
                let a = f(at.0, at.1);
                let c1 = f(nums[0], nums[1]);
                let c2 = f(nums[2], nums[3]);
                let b = f(nums[4], nums[5]);
                ink.segs.push(Seg {
                    layer,
                    x0: a.0,
                    y0: a.1,
                    x1: b.0,
                    y1: b.1,
                    curve: Some(c1),
                    curve2: Some(c2),
                });
                *at = (nums[4], nums[5]);
            }
            _ => {}
        }
        nums.clear();
    };
    for tok in d.split_whitespace() {
        if let Ok(v) = tok.parse::<f32>() {
            nums.push(v);
            let need = if cmd == 'C' { 6 } else { 2 };
            if nums.len() == need {
                flush(cmd, &mut nums, &mut at, ink);
                // Repeated coordinates continue as lines after an M.
                if cmd == 'M' {
                    cmd = 'L';
                }
            }
        } else {
            cmd = tok.chars().next().unwrap_or(' ');
        }
    }
}

const TREBLE: &str = "M 12.6 15.9 C 11.1 15.9 10.6 14.1 12 13.5 C 14 12.7 15.6 14.6 14.9 16.4 C 14.1 18.4 10.6 18.6 9.3 16.6 C 7.9 14.4 9.4 11.8 11.4 10.2 C 13.6 8.4 15 6.4 14.6 4.2 C 14.3 2.6 12.6 2.4 12 4.2 C 11.4 6 11.6 8 12.2 12 L 13.6 20.4 C 13.9 22.4 11.6 22.8 10.8 21.6";
const BASS: &str = "M 7.6 9.4 C 7.4 7 9.4 5.8 11.4 5.8 C 14.4 5.8 15.9 7.8 15.5 10.8 C 15.1 13.9 12.4 16.9 7.6 18.9";

fn dot(x: f32, y: f32, r: f32) -> Dot {
    Dot::circle(x, y, r)
}

/// The staff's five lines from `x0` to `x1`.
pub fn lines(ink: &mut Ink, st: &Staff, x0: f32, x1: f32) {
    for k in 0..5 {
        let y = st.top + k as f32 * st.sp;
        ink.segs.push(seg(Layer::Staff, x0, y, x1, y));
    }
}

/// The clef at `x`.
pub fn clef(ink: &mut Ink, st: &Staff, x: f32) {
    let sp = st.sp;
    if st.drums {
        for dx in [0.9, 1.6] {
            ink.segs
                .push(seg(Layer::Beam, x + dx * sp, st.y(6), x + dx * sp, st.y(2)));
        }
        return;
    }
    match st.clef {
        Clef::Treble => {
            let k = sp * 7.0 / 20.0;
            let g = st.y(2);
            let f = |ix: f32, iy: f32| (x + (ix - 7.5) * k, g + (iy - 15.4) * k);
            path(ink, TREBLE, Layer::Clef, f);
            let (dx, dy) = f(10.9, 21.3);
            ink.dots.push(dot(dx, dy, k * 1.1));
        }
        Clef::Bass => {
            let k = sp / 3.0;
            let fy = st.y(6);
            let f = |ix: f32, iy: f32| (x + (ix - 6.5) * k, fy + (iy - 9.0) * k);
            path(ink, BASS, Layer::Clef, f);
            let (dx, dy) = f(8.4, 9.3);
            ink.dots.push(dot(dx, dy, k * 1.35));
            for iy in [7.5, 10.5] {
                let (dx, dy) = f(18.0, iy);
                ink.dots.push(dot(dx, dy, k * 0.9));
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Acc {
    Sharp,
    Flat,
    Natural,
}

/// An accidental whose right edge is at `x`, centred on `y`.
fn accidental(ink: &mut Ink, sp: f32, a: Acc, x: f32, y: f32) {
    match a {
        Acc::Sharp => {
            let (l, r) = (x - 0.62 * sp, x - 0.24 * sp);
            ink.segs
                .push(seg(Layer::Ink, l, y - 1.15 * sp, l, y + 1.3 * sp));
            ink.segs
                .push(seg(Layer::Ink, r, y - 1.3 * sp, r, y + 1.15 * sp));
            for dy in [-0.38, 0.42] {
                ink.segs.push(seg(
                    Layer::Accent,
                    x - 0.9 * sp,
                    y + dy * sp + 0.14 * sp,
                    x + 0.02 * sp,
                    y + dy * sp - 0.14 * sp,
                ));
            }
        }
        Acc::Flat => {
            let l = x - 0.75 * sp;
            ink.segs
                .push(seg(Layer::Ink, l, y - 2.0 * sp, l, y + 0.55 * sp));
            ink.segs.push(Seg {
                layer: Layer::Ink,
                x0: l,
                y0: y - 0.15 * sp,
                x1: l,
                y1: y + 0.55 * sp,
                curve: Some((x + 0.25 * sp, y - 0.75 * sp)),
                curve2: Some((x - 0.1 * sp, y + 0.25 * sp)),
            });
        }
        Acc::Natural => {
            let (l, r) = (x - 0.7 * sp, x - 0.15 * sp);
            ink.segs
                .push(seg(Layer::Ink, l, y - 1.35 * sp, l, y + 0.55 * sp));
            ink.segs
                .push(seg(Layer::Ink, r, y - 0.55 * sp, r, y + 1.35 * sp));
            for dy in [-0.32, 0.38] {
                ink.segs.push(seg(
                    Layer::Accent,
                    l,
                    y + dy * sp + 0.12 * sp,
                    r,
                    y + dy * sp - 0.12 * sp,
                ));
            }
        }
    }
}

/// The key signature from `x`; returns where it ends.
pub fn key_signature(ink: &mut Ink, st: &Staff, ksig: i8, x: f32) -> f32 {
    if st.drums || ksig == 0 {
        return x;
    }
    let shift = if st.clef == Clef::Bass { -2 } else { 0 };
    let (order, acc): (&[i32], Acc) = if ksig > 0 {
        (&[8, 5, 9, 6, 3, 7, 4], Acc::Sharp)
    } else {
        (&[4, 7, 3, 6, 2, 5, 1], Acc::Flat)
    };
    let mut x = x;
    for &pos in order.iter().take(ksig.unsigned_abs().min(7) as usize) {
        x += st.sp * 0.95;
        accidental(ink, st.sp, acc, x, st.y(pos + shift));
    }
    x
}

/// A time signature centred on `x`.
pub fn time_signature(ink: &mut Ink, st: &Staff, sig: (u8, u8), x: f32) {
    for (n, pos) in [(sig.0, 6), (sig.1, 2)] {
        ink.labels.push(Label {
            kind: TextKind::StaffSig,
            x,
            y: st.y(pos),
            text: n.to_string(),
            until: 0.0,
        });
    }
}

/// A beat of one voice, as the notation needs it.
#[derive(Clone, Debug)]
pub struct NBeat {
    /// The middle of its fret numbers in the tab.
    pub x: f32,
    pub voice: usize,
    /// From the start of the bar.
    pub tick: u32,
    pub dur: Duration,
    /// Sounding key, tied, dead.
    pub notes: Vec<(u8, bool, bool)>,
    /// "3" over a tuplet's first beat.
    pub tuplet: String,
}

struct Head {
    pos: i32,
    acc: Option<Acc>,
    tie: bool,
    cross: bool,
    side: i8,
}

struct Chord {
    x: f32,
    voice: usize,
    tick: u32,
    dur: Duration,
    heads: Vec<Head>,
    up: bool,
    flags: u8,
    tip: f32,
    tuplet: String,
}

/// A bar's beats on the staff. `ties` carries each voice's last heads
/// (position and x) over to the next bar, for ties.
pub fn bar(
    ink: &mut Ink,
    st: &Staff,
    ksig: i8,
    sig: (u8, u8),
    beats: &[NBeat],
    ties: &mut [Vec<(i32, f32)>; 2],
) {
    let sp = st.sp;
    let rx = st.rx();
    let mut order: Vec<&NBeat> = beats.iter().collect();
    order.sort_by_key(|b| (b.tick, b.voice));
    let two = beats.iter().any(|b| b.voice > 0 && !b.notes.is_empty());
    // Accidentals in force in this bar, by step.
    let mut altered: Vec<(i32, i8)> = Vec::new();
    let mut chords: Vec<Chord> = Vec::new();
    for b in order {
        if b.notes.is_empty() {
            if b.voice == 0 || two {
                rest(ink, st, b, two);
            }
            continue;
        }
        let mut heads: Vec<Head> = Vec::new();
        let mut placed: Vec<(i32, i32, i8, bool, bool)> = b
            .notes
            .iter()
            .map(|&(key, tie, dead)| {
                let (pos, step, alter) = st.place(key, ksig);
                let cross = dead || (st.drums && drum_place(key).1);
                (pos, step, alter, tie, cross)
            })
            .collect();
        placed.sort_by_key(|p| p.0);
        placed.dedup_by_key(|p| p.0);
        for (pos, step, alter, tie, cross) in placed {
            let acc = if st.drums {
                None
            } else {
                let letter = step.rem_euclid(7);
                let before = altered
                    .iter()
                    .find(|a| a.0 == step)
                    .map_or(key_alter(letter, ksig), |a| a.1);
                if alter == before || tie {
                    None
                } else {
                    Some(match alter {
                        1 => Acc::Sharp,
                        -1 => Acc::Flat,
                        _ => Acc::Natural,
                    })
                }
            };
            match altered.iter_mut().find(|a| a.0 == step) {
                Some(a) => a.1 = alter,
                None => altered.push((step, alter)),
            }
            heads.push(Head {
                pos,
                acc,
                tie,
                cross,
                side: 0,
            });
        }
        let (lo, hi) = (heads[0].pos, heads[heads.len() - 1].pos);
        let up = if two { b.voice == 0 } else { lo + hi < 8 };
        let flags = match b.dur.base {
            8 => 1,
            16 => 2,
            32 => 3,
            64 => 4,
            _ => 0,
        };
        chords.push(Chord {
            x: b.x,
            voice: b.voice,
            tick: b.tick,
            dur: b.dur,
            heads,
            up,
            flags,
            tip: 0.0,
            tuplet: b.tuplet.clone(),
        });
    }

    // Beams: runs of a voice's eighths and shorter within a beat.
    let beat_len = if tablature::meter::compound(sig) {
        PPQ * 3 / 2
    } else {
        PPQ * 4 / sig.1.max(1) as u32
    };
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for v in 0..2 {
        let idx: Vec<usize> = (0..chords.len())
            .filter(|&i| chords[i].voice == v)
            .collect();
        let mut cur: Vec<usize> = Vec::new();
        for &i in &idx {
            let c = &chords[i];
            let joins = c.flags > 0
                && cur.last().is_some_and(|&p| {
                    let pc = &chords[p];
                    pc.tick + pc.dur.ticks() == c.tick && pc.tick / beat_len == c.tick / beat_len
                });
            if !joins && !cur.is_empty() {
                groups.push(std::mem::take(&mut cur));
            }
            if c.flags > 0 {
                cur.push(i);
            }
        }
        if !cur.is_empty() {
            groups.push(cur);
        }
    }
    let mut beamed = vec![false; chords.len()];
    for g in groups.iter().filter(|g| g.len() > 1) {
        if !two {
            let sum: i32 = g
                .iter()
                .map(|&i| chords[i].heads[0].pos + chords[i].heads.last().unwrap().pos)
                .sum();
            let up = sum < 8 * g.len() as i32;
            for &i in g {
                chords[i].up = up;
            }
        }
        for &i in g {
            beamed[i] = true;
        }
    }

    // Stems' ends: an octave from the furthest head, at least to the
    // middle line.
    for c in chords.iter_mut() {
        let lo = c.heads[0].pos;
        let hi = c.heads.last().unwrap().pos;
        c.tip = if c.up {
            (st.y(hi) - 3.4 * sp).min(st.y(4))
        } else {
            (st.y(lo) + 3.4 * sp).max(st.y(4))
        };
        if c.flags > 1 {
            let more = (c.flags - 1) as f32 * 0.6 * sp;
            c.tip += if c.up { -more } else { more };
        }
        // Seconds: every other head of a run one apart to the side.
        if c.up {
            for k in 1..c.heads.len() {
                if c.heads[k].pos - c.heads[k - 1].pos == 1 && c.heads[k - 1].side == 0 {
                    c.heads[k].side = 1;
                }
            }
        } else {
            for k in (0..c.heads.len().saturating_sub(1)).rev() {
                if c.heads[k + 1].pos - c.heads[k].pos == 1 && c.heads[k + 1].side == 0 {
                    c.heads[k].side = -1;
                }
            }
        }
    }
    for g in groups.iter().filter(|g| g.len() > 1) {
        let up = chords[g[0]].up;
        let tip =
            g.iter()
                .map(|&i| chords[i].tip)
                .fold(if up { f32::MAX } else { f32::MIN }, |a, t| {
                    if up {
                        a.min(t)
                    } else {
                        a.max(t)
                    }
                });
        for &i in g {
            chords[i].tip = tip;
        }
    }

    let stem_x = |c: &Chord| if c.up { c.x + rx - 0.6 } else { c.x - rx + 0.6 };
    for (ci, c) in chords.iter().enumerate() {
        let lo = c.heads[0].pos;
        let hi = c.heads.last().unwrap().pos;
        // Ledger lines.
        let ledger = |p: i32| {
            seg(
                Layer::Ink,
                c.x - rx * 1.75,
                st.y(p),
                c.x + rx * 1.75,
                st.y(p),
            )
        };
        let mut p = -2;
        while p >= lo {
            ink.segs.push(ledger(p));
            p -= 2;
        }
        let mut p = 10;
        while p <= hi {
            ink.segs.push(ledger(p));
            p += 2;
        }
        // Heads, accidentals, dots.
        let hollow = c.dur.base <= 2;
        let mut acc_col = 0;
        let mut last_acc: Option<i32> = None;
        for h in c.heads.iter().rev() {
            let hx = c.x + h.side as f32 * (2.0 * rx - 1.2);
            let y = st.y(h.pos);
            if h.cross {
                for (dx, dy) in [(-1.0, -1.0), (-1.0, 1.0)] {
                    ink.segs.push(seg(
                        Layer::Ink,
                        hx + dx * rx * 0.8,
                        y + dy * sp * 0.42,
                        hx - dx * rx * 0.8,
                        y - dy * sp * 0.42,
                    ));
                }
            } else {
                ink.dots.push(Dot {
                    x: hx,
                    y,
                    r: rx,
                    ry: sp * 0.43,
                    hollow,
                });
            }
            if let Some(a) = h.acc {
                // Accidentals close together step to the left.
                if last_acc.is_some_and(|p| p - h.pos < 6) {
                    acc_col += 1;
                } else {
                    acc_col = 0;
                }
                last_acc = Some(h.pos);
                let left = c.heads.iter().any(|h| h.side < 0);
                let ax = c.x - rx * if left { 3.0 } else { 1.0 } - 0.25 * sp - acc_col as f32 * sp;
                accidental(ink, sp, a, ax, y);
            }
            for d in 0..c.dur.dots {
                let dy = if h.pos % 2 == 0 { -sp / 2.0 } else { 0.0 };
                let right = c.heads.iter().any(|h| h.side > 0);
                ink.dots.push(dot(
                    c.x + rx * if right { 3.0 } else { 1.0 } + 0.5 * sp + d as f32 * 0.5 * sp,
                    y + dy,
                    0.17 * sp,
                ));
            }
        }
        // The stem, and flags where it isn't beamed.
        if c.dur.base >= 2 {
            let sx = stem_x(c);
            let from = if c.up { st.y(lo) } else { st.y(hi) };
            ink.segs.push(seg(Layer::Ink, sx, from, sx, c.tip));
            if !beamed[ci] {
                for k in 0..c.flags {
                    let d = if c.up { 1.0 } else { -1.0 };
                    let y0 = c.tip + d * k as f32 * 0.75 * sp;
                    ink.segs.push(Seg {
                        layer: Layer::Ink,
                        x0: sx,
                        y0,
                        x1: sx + 0.85 * sp,
                        y1: y0 + d * 2.6 * sp,
                        curve: Some((sx + 0.1 * sp, y0 + d * 1.0 * sp)),
                        curve2: Some((sx + 1.25 * sp, y0 + d * 1.3 * sp)),
                    });
                    ink.segs.push(seg(
                        Layer::Ink,
                        sx,
                        y0 + d * 0.2 * sp,
                        sx + 0.3 * sp,
                        y0 + d * 0.6 * sp,
                    ));
                }
            }
        }
        // Ties from the same place in the voice before.
        let prev = &ties[c.voice.min(1)];
        for h in c.heads.iter().filter(|h| h.tie) {
            let from = prev.iter().find(|p| p.0 == h.pos).map(|p| p.1);
            let x0 = from.map_or(c.x - 3.0 * sp, |x| x + rx + 1.0);
            let x1 = c.x - rx - 1.0;
            let d = if c.up { 1.0 } else { -1.0 };
            let y = st.y(h.pos) + d * 0.7 * sp;
            ink.segs
                .push(quad(x0, y, (x0 + x1) / 2.0, y + d * 0.9 * sp, x1, y));
        }
        // A tuplet's number over its first beat.
        if !c.tuplet.is_empty() {
            let y = if c.up {
                c.tip - 1.4 * sp
            } else {
                c.tip + 0.6 * sp
            };
            ink.labels.push(Label {
                kind: TextKind::Tuplet,
                x: stem_x(c) - 3.0,
                y,
                text: c.tuplet.clone(),
                until: 0.0,
            });
        }
    }
    // Beams.
    for g in groups.iter().filter(|g| g.len() > 1) {
        let up = chords[g[0]].up;
        let d = if up { 1.0 } else { -1.0 };
        let tip = chords[g[0]].tip;
        let max_flags = g.iter().map(|&i| chords[i].flags).max().unwrap_or(1);
        for k in 0..max_flags {
            let y = tip + d * k as f32 * 0.75 * sp;
            let mut j = 0;
            while j < g.len() {
                if chords[g[j]].flags <= k {
                    j += 1;
                    continue;
                }
                let start = j;
                while j + 1 < g.len() && chords[g[j + 1]].flags > k {
                    j += 1;
                }
                let (a, b) = (&chords[g[start]], &chords[g[j]]);
                let (x0, x1) = if start == j {
                    // A stub towards its neighbour.
                    let sx = stem_x(a);
                    if start + 1 < g.len() {
                        (sx, sx + sp)
                    } else {
                        (sx - sp, sx)
                    }
                } else {
                    (stem_x(a), stem_x(b))
                };
                ink.segs.push(seg(Layer::Beam, x0, y, x1, y));
                j += 1;
            }
        }
    }
    // What each voice ends on, for ties into the next bar.
    for (v, last) in ties.iter_mut().enumerate() {
        if let Some(c) = chords.iter().rev().find(|c| c.voice == v) {
            *last = c.heads.iter().map(|h| (h.pos, c.x)).collect();
        } else if beats.iter().any(|b| b.voice == v) {
            last.clear();
        }
    }
}

/// A rest at the beat.
fn rest(ink: &mut Ink, st: &Staff, b: &NBeat, two: bool) {
    let sp = st.sp;
    let x = b.x;
    // A second voice's rests sit lower, the first's higher.
    let shift = if !two {
        0
    } else if b.voice == 0 {
        2
    } else {
        -4
    };
    let y = |p: i32| st.y(p + shift);
    match b.dur.base {
        1 => ink.segs.push(seg(
            Layer::Beam,
            x - 0.55 * sp,
            y(6) + 0.22 * sp,
            x + 0.55 * sp,
            y(6) + 0.22 * sp,
        )),
        2 => ink.segs.push(seg(
            Layer::Beam,
            x - 0.55 * sp,
            y(4) - 0.22 * sp,
            x + 0.55 * sp,
            y(4) - 0.22 * sp,
        )),
        4 => {
            let pts = [
                (-0.25, -1.5),
                (0.35, -0.75),
                (-0.25, 0.0),
                (0.35, 0.75),
                (-0.15, 0.6),
                (0.2, 1.4),
            ];
            let c = y(4);
            for w in pts.windows(2) {
                let (a, b2) = (w[0], w[1]);
                let layer = if a.0 < 0.0 && b2.0 > 0.0 && a.1 > -1.0 && a.1 < 0.5 {
                    Layer::Accent
                } else {
                    Layer::Ink
                };
                ink.segs.push(seg(
                    layer,
                    x + a.0 * sp,
                    c + a.1 * sp,
                    x + b2.0 * sp,
                    c + b2.1 * sp,
                ));
            }
        }
        base => {
            let n = match base {
                8 => 1,
                16 => 2,
                32 => 3,
                _ => 4,
            };
            let top = y(6) + 0.3 * sp;
            let step = 0.9 * sp;
            let sx = x + 0.45 * sp;
            ink.segs.push(seg(
                Layer::Ink,
                sx,
                top,
                sx - 0.35 * sp * n as f32,
                top + (n as f32 + 0.9) * step,
            ));
            for k in 0..n {
                let yy = top + k as f32 * step;
                let ex = sx - 0.35 * sp * k as f32;
                ink.dots.push(dot(ex - 0.8 * sp, yy + 0.1 * sp, 0.24 * sp));
                ink.segs.push(quad(
                    ex - 0.8 * sp,
                    yy + 0.3 * sp,
                    ex - 0.35 * sp,
                    yy + 0.55 * sp,
                    ex,
                    yy,
                ));
            }
        }
    }
    for d in 0..b.dur.dots {
        ink.dots
            .push(dot(x + 1.1 * sp + d as f32 * 0.5 * sp, y(5), 0.17 * sp));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spells_in_the_key() {
        assert_eq!(spell(1, 2), (0, 1)); // C# in D
        assert_eq!(spell(1, -3), (1, -1)); // Db in Eb
        assert_eq!(spell(3, 0), (2, -1)); // Eb in C
        assert_eq!(key_alter(3, 1), 1); // F# in G
        assert_eq!(key_alter(6, -1), -1); // Bb in F
        assert_eq!(key_alter(0, 1), 0);
    }

    #[test]
    fn places_guitar_notes() {
        let t = tablature::doc::Track::guitar("g");
        let st = Staff::for_track(&t, 0.0, 8.0);
        // Middle C on a guitar is written on the third space (C5).
        assert_eq!(st.place(60, 0).0, 5);
        // Low E: three ledger lines below.
        assert_eq!(st.place(40, 0).0, -7);
    }

    #[test]
    fn draws_a_bar() {
        let t = tablature::doc::Track::guitar("g");
        let st = Staff::for_track(&t, 20.0, 8.0);
        let mut ink = Ink::default();
        let beats: Vec<NBeat> = (0..4)
            .map(|i| NBeat {
                x: 30.0 + i as f32 * 20.0,
                voice: 0,
                tick: i * PPQ / 2,
                dur: Duration::new(8),
                notes: vec![(61 + i as u8, false, false)],
                tuplet: String::new(),
            })
            .collect();
        let mut ties = [Vec::new(), Vec::new()];
        bar(&mut ink, &st, 0, (4, 4), &beats, &mut ties);
        assert_eq!(
            ink.dots.iter().filter(|d| d.ry > 0.0 && d.r > 2.0).count(),
            4
        );
        // Two beamed pairs.
        assert_eq!(
            ink.segs.iter().filter(|s| s.layer == Layer::Beam).count(),
            2
        );
        // C#, then D, D#, E: sharps on C# and D#.
        assert_eq!(ties[0].len(), 1);
    }
}
