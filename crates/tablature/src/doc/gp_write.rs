//! A [`Document`] written as a Guitar Pro 5 file (`.gp5`, version 5.10),
//! effects and all: bends, slides, hammer-ons, harmonics, grace notes,
//! trills, tremolo picking, palm muting, let ring, accents, ghost and dead
//! notes, strums, the whammy bar, repeats, alternate endings, markers,
//! keys, tempo changes and swing. Guitar Pro 5 to 8, TuxGuitar, MuseScore
//! and Songsterr open them.
//!
//! What the format hasn't got is written as near as it goes: a double-dotted
//! note as a dotted one tied to the rest of its length, and of more than
//! seven strings the highest seven, the others' notes moved to those that
//! reach them.

use super::{
    Beat, Bend, Document, Duration, Harmonic, MeasureHead, Note, NoteFx, Slide, Stroke, Technique,
    Track, DYNAMICS,
};
use std::borrow::Cow;

use crate::meter::compound;

#[derive(Default)]
struct Out(Vec<u8>);

impl Out {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn i8(&mut self, v: i8) {
        self.0.push(v as u8);
    }
    fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn zeros(&mut self, n: usize) {
        self.0.resize(self.0.len() + n, 0);
    }
    fn encode(s: &str) -> Vec<u8> {
        s.chars()
            .map(|c| super::to_1252(c).unwrap_or(b'?'))
            .collect()
    }
    fn byte_string(&mut self, s: &str, size: usize) {
        let mut b = Self::encode(s);
        b.truncate(size);
        self.u8(b.len() as u8);
        let n = b.len();
        self.0.extend(b);
        self.zeros(size - n);
    }
    fn int_byte_string(&mut self, s: &str) {
        let mut b = Self::encode(s);
        b.truncate(255);
        self.i32(b.len() as i32 + 1);
        self.u8(b.len() as u8);
        self.0.extend(b);
    }
    fn int_string(&mut self, s: &str) {
        let b = Self::encode(s);
        self.i32(b.len() as i32);
        self.0.extend(b);
    }
}

/// MIDI channels (0..64) for each track, and an effects channel: the
/// drums on the drum channels (one on each port: a channel's volume and
/// pan are all a track has), the rest skipping them.
fn channels(doc: &Document) -> Vec<(u8, u8)> {
    let free: Vec<u8> = (0..64u8).filter(|c| c % 16 != 9).collect();
    let (mut k, mut kits) = (0usize, 0u8);
    doc.tracks
        .iter()
        .map(|t| {
            if t.drums {
                let c = 9 + 16 * (kits % 4);
                kits = kits.wrapping_add(1);
                (c, c)
            } else {
                let c = (free[k % free.len()], free[(k + 1) % free.len()]);
                k += 2;
                c
            }
        })
        .collect()
}

/// A level (0..127) as Guitar Pro stores it (0..16, eighths of it), to the
/// nearest: what the reader made of a file goes back as it was.
fn level(v: u8) -> i8 {
    ((v as i32 + 4) / 8).clamp(0, 16) as i8
}

fn beams(sig: (u8, u8)) -> [u8; 4] {
    if compound(sig) {
        let groups = sig.0 as usize / 3;
        let mut b = [0u8; 4];
        for g in b.iter_mut().take(groups.min(4)) {
            *g = 3;
        }
        b
    } else {
        [2, 2, 2, 2]
    }
}

/// The document as a Guitar Pro 5 file.
pub fn write(doc: &Document) -> Vec<u8> {
    let mut o = Out::default();
    o.byte_string("FICHIER GUITAR PRO v5.10", 30);
    let i = &doc.info;
    for s in [
        &i.title,
        &i.subtitle,
        &i.artist,
        &i.album,
        &i.words,
        &i.music,
        &i.copyright,
        &i.tab_by,
        &i.instructions,
    ] {
        o.int_byte_string(s);
    }
    let notice: Vec<&str> = if i.notice.is_empty() {
        Vec::new()
    } else {
        i.notice.lines().collect()
    };
    o.i32(notice.len() as i32);
    for l in notice {
        o.int_byte_string(l);
    }
    // No lyrics.
    o.i32(0);
    for _ in 0..5 {
        o.i32(1);
        o.int_string("");
    }
    o.i32(100);
    o.i32(0);
    o.zeros(11);
    for v in [210, 297, 10, 10, 15, 10, 100] {
        o.i32(v);
    }
    o.u8(0xFF);
    o.u8(0x01);
    for s in [
        "%title%",
        "%subtitle%",
        "%artist%",
        "%album%",
        "Words by %words%",
        "Music by %music%",
        "Words & Music by %WORDSMUSIC%",
        "Copyright %copyright%",
        "All Rights Reserved - International Copyright Secured",
        "Page %N%/%P%",
    ] {
        o.int_byte_string(s);
    }
    let tempo = |bpm: f64| bpm.round().clamp(1.0, 999.0) as i32;
    let first_tempo = tempo(
        doc.measures
            .first()
            .and_then(|m| m.tempo)
            .unwrap_or(doc.tempo),
    );
    o.int_byte_string("Moderate");
    o.i32(first_tempo);
    o.u8(0);
    o.i8(doc.measures.first().map_or(0, |m| m.key));
    o.i32(0);
    let chans = channels(doc);
    for c in 0..64u8 {
        let track = chans
            .iter()
            .position(|&(a, b)| a == c || b == c)
            .map(|t| &doc.tracks[t]);
        match track {
            Some(t) if !t.drums => o.i32(t.program as i32),
            _ if c % 16 == 9 => o.i32(0),
            _ => o.i32(25),
        }
        o.i8(track.map_or(13, |t| level(t.volume)));
        o.i8(track.map_or(8, |t| level(t.pan)));
        o.zeros(4);
        o.zeros(2);
    }
    for _ in 0..19 {
        o.i16(-1);
    }
    o.i32(0);
    o.i32(doc.measures.len() as i32);
    o.i32(doc.tracks.len() as i32);

    let mut prev: Option<&MeasureHead> = None;
    for h in &doc.measures {
        let mut flags = 0u8;
        match prev {
            None => flags |= 0x01 | 0x02 | 0x40,
            Some(p) => {
                o.zeros(1);
                if p.sig.0 != h.sig.0 {
                    flags |= 0x01;
                }
                if p.sig.1 != h.sig.1 {
                    flags |= 0x02;
                }
                if p.key != h.key || p.minor != h.minor {
                    flags |= 0x40;
                }
            }
        }
        if h.repeat_open {
            flags |= 0x04;
        }
        if h.repeat_close > 0 {
            flags |= 0x08;
        }
        if h.endings != 0 {
            flags |= 0x10;
        }
        if h.marker.is_some() {
            flags |= 0x20;
        }
        o.u8(flags);
        if flags & 0x01 != 0 {
            o.i8(h.sig.0 as i8);
        }
        if flags & 0x02 != 0 {
            o.i8(h.sig.1 as i8);
        }
        if flags & 0x08 != 0 {
            o.i8(h.repeat_close.min(126) as i8 + 1);
        }
        if let Some(m) = &h.marker {
            o.int_byte_string(m);
            for c in [255, 0, 0, 0] {
                o.u8(c);
            }
        }
        if flags & 0x40 != 0 {
            o.i8(h.key);
            o.i8(h.minor as i8);
        }
        if flags & 0x03 != 0 {
            for b in beams(h.sig) {
                o.u8(b);
            }
        }
        if flags & 0x10 != 0 {
            o.u8(h.endings.min(255) as u8);
        } else {
            o.zeros(1);
        }
        o.u8(if h.swing { 1 } else { 0 });
        prev = Some(h);
    }

    for (i, (t, &(ch, fx))) in doc.tracks.iter().zip(&chans).enumerate() {
        if i == 0 {
            o.zeros(1);
        }
        let mut flags = 0x08u8;
        if t.drums {
            flags |= 0x01;
        }
        if t.solo {
            flags |= 0x10;
        }
        if t.mute {
            flags |= 0x20;
        }
        o.u8(flags);
        o.byte_string(&t.name, 40);
        o.i32(t.strings.len().min(7) as i32);
        for k in 0..7 {
            let s = t
                .strings
                .len()
                .checked_sub(k + 1)
                .and_then(|s| t.strings.get(s));
            o.i32(s.map_or(0, |&k| k as i32));
        }
        o.i32(ch as i32 / 16 + 1);
        o.i32(ch as i32 % 16 + 1);
        o.i32(fx as i32 % 16 + 1);
        o.i32(t.frets.max(12) as i32);
        o.i32(t.capo as i32);
        for c in [t.color.0, t.color.1, t.color.2, 0] {
            o.u8(c);
        }
        o.i16(0x43);
        o.u8(0);
        o.u8(0);
        o.u8(0);
        let low = t.strings.iter().copied().min().unwrap_or(40);
        let clef = if !t.drums && low < 35 { 12 } else { 0 };
        o.i32(clef);
        o.i32(clef);
        o.i32(100);
        o.zeros(12);
        for _ in 0..4 {
            o.i32(-1);
        }
        o.zeros(4);
        o.int_byte_string("");
        o.int_byte_string("");
    }
    o.zeros(1);

    let mut shown = first_tempo;
    let tempos: Vec<Option<i32>> = doc
        .measures
        .iter()
        .enumerate()
        .map(|(k, h)| {
            let t = tempo(h.tempo.unwrap_or(shown as f64));
            if k > 0 && t != shown {
                shown = t;
                Some(t)
            } else {
                shown = t;
                None
            }
        })
        .collect();
    for (bi, change) in tempos.iter().enumerate() {
        for (ti, t) in doc.tracks.iter().enumerate() {
            let bar = t.bars.get(bi);
            for v in 0..2 {
                let beats = bar.map(|b| b.voice(v)).unwrap_or(&[]);
                let change = if ti == 0 && v == 0 { *change } else { None };
                if beats.is_empty() {
                    if v == 0 {
                        // A bar with nothing in it at all: one rest a bar long.
                        o.i32(1);
                        o.u8(0x40);
                        o.u8(2);
                        o.i8(-2);
                        o.u8(0);
                        o.i16(0);
                    } else {
                        o.i32(1);
                        o.u8(0x40);
                        o.u8(0);
                        o.i8(0);
                        o.u8(0);
                        o.i16(0);
                    }
                } else {
                    let beats = written(beats, t);
                    o.i32(beats.len() as i32);
                    for (k, b) in beats.iter().enumerate() {
                        let n_strings = t.strings.len().min(STRINGS) as u8;
                        write_beat(&mut o, b, n_strings, if k == 0 { change } else { None });
                    }
                }
            }
            o.u8(0);
        }
    }
    o.0
}

/// The most strings a track has in the file.
const STRINGS: usize = 7;

/// A voice's beats as the file can hold them (see the top).
fn written<'a>(beats: &'a [Beat], t: &Track) -> Cow<'a, [Beat]> {
    let over = t.strings.len().saturating_sub(STRINGS);
    if over == 0 && beats.iter().all(|b| b.dur.dots < 2) {
        return Cow::Borrowed(beats);
    }
    let mut out = Vec::with_capacity(beats.len() + 4);
    for b in beats {
        let mut b = b.clone();
        if over > 0 {
            to_top_strings(&mut b, t, over);
        }
        // Its second dot is worth a note of a quarter of its value.
        if b.dur.dots < 2 || b.dur.base > 16 {
            out.push(b);
            continue;
        }
        let mut rest = Beat::rest(Duration {
            base: b.dur.base * 4,
            dots: 0,
            ..b.dur
        });
        b.dur.dots = 1;
        for n in b.notes.iter_mut().filter(|n| !n.fx.dead) {
            let mut held = Note {
                tie: true,
                fx: NoteFx {
                    let_ring: n.fx.let_ring,
                    palm_mute: n.fx.palm_mute,
                    vibrato: n.fx.vibrato,
                    ..Default::default()
                },
                ..n.clone()
            };
            // What leads to the next note does so from the end of it.
            held.fx.hammer = std::mem::take(&mut n.fx.hammer);
            if !matches!(n.fx.slide, Slide::InBelow | Slide::InAbove) {
                held.fx.slide = std::mem::take(&mut n.fx.slide);
            }
            rest.notes.push(held);
        }
        out.push(b);
        out.push(rest);
    }
    Cow::Owned(out)
}

/// A beat's notes on the track's highest seven strings (counted from the
/// lowest of those): notes on the `over` strings below them go to the
/// lowest free one that reaches them, or are left out.
fn to_top_strings(b: &mut Beat, t: &Track, over: usize) {
    let (low, mut notes): (Vec<Note>, Vec<Note>) = std::mem::take(&mut b.notes)
        .into_iter()
        .partition(|n| (n.string as usize) < over);
    for mut n in low {
        let key = t.strings[n.string as usize] as i32 + n.fret as i32;
        let to = (over..t.strings.len()).find_map(|s| {
            let fret = key - t.strings[s] as i32;
            let free = !notes.iter().any(|x| x.string as usize == s);
            (free && (0..=t.frets as i32).contains(&fret)).then_some((s as u8, fret as u8))
        });
        if let Some((s, f)) = to {
            n.string = s;
            n.set_fret(f);
            notes.push(n);
        }
    }
    for n in &mut notes {
        n.string -= over as u8;
    }
    notes.sort_by_key(|n| n.string);
    b.notes = notes;
}

fn has_beat_fx(b: &Beat) -> bool {
    b.fx.fade_in
        || b.fx.technique != Technique::None
        || b.fx.tremolo_bar.is_some()
        || b.fx.stroke != Stroke::None
        || b.fx.pick != 0
}

fn write_bend(o: &mut Out, b: &Bend) {
    o.i8(1);
    o.i32(b.peak() as i32);
    o.i32(b.points.len() as i32);
    for &(pos, value) in &b.points {
        o.i32(pos as i32);
        o.i32(value as i32);
        o.u8(0);
    }
}

fn write_beat(o: &mut Out, b: &Beat, strings: u8, tempo: Option<i32>) {
    let d = b.dur;
    let rest = b.notes.is_empty();
    let mut flags = 0u8;
    if d.dots > 0 {
        flags |= 0x01;
    }
    if b.text.is_some() {
        flags |= 0x04;
    }
    if has_beat_fx(b) {
        flags |= 0x08;
    }
    if tempo.is_some() {
        flags |= 0x10;
    }
    if d.is_tuplet() {
        flags |= 0x20;
    }
    if rest {
        flags |= 0x40;
    }
    o.u8(flags);
    if rest {
        o.u8(2);
    }
    o.i8(d.base.max(1).trailing_zeros() as i8 - 2);
    if d.is_tuplet() {
        o.i32(d.tuplet.0 as i32);
    }
    if let Some(t) = &b.text {
        o.int_byte_string(t);
    }
    if flags & 0x08 != 0 {
        let mut f1 = 0u8;
        let mut f2 = 0u8;
        if b.fx.fade_in {
            f1 |= 0x10;
        }
        if b.fx.technique != Technique::None {
            f1 |= 0x20;
        }
        if b.fx.stroke != Stroke::None {
            f1 |= 0x40;
        }
        if b.fx.pick != 0 {
            f2 |= 0x02;
        }
        if b.fx.tremolo_bar.is_some() {
            f2 |= 0x04;
        }
        o.u8(f1);
        o.u8(f2);
        if f1 & 0x20 != 0 {
            o.i8(match b.fx.technique {
                Technique::Tap => 1,
                Technique::Slap => 2,
                Technique::Pop => 3,
                Technique::None => 0,
            });
        }
        if let Some(t) = &b.fx.tremolo_bar {
            write_bend(o, t);
        }
        if f1 & 0x40 != 0 {
            match b.fx.stroke {
                Stroke::Down => {
                    o.i8(3);
                    o.i8(0);
                }
                _ => {
                    o.i8(0);
                    o.i8(3);
                }
            }
        }
        if f2 & 0x02 != 0 {
            o.i8(if b.fx.pick == 2 { 1 } else { 2 });
        }
    }
    if let Some(t) = tempo {
        o.i8(-1);
        for _ in 0..4 {
            o.i32(-1);
        }
        for _ in 0..6 {
            o.i8(-1);
        }
        o.int_byte_string("");
        o.i32(t);
        o.i8(0);
        o.u8(0);
        o.u8(0);
        o.i8(-1);
        o.int_byte_string("");
        o.int_byte_string("");
    }
    let mut notes: Vec<(u8, &Note)> = b
        .notes
        .iter()
        .filter(|n| n.string < strings)
        .map(|n| (strings - n.string, n))
        .collect();
    notes.sort_by_key(|n| n.0);
    notes.dedup_by_key(|n| n.0);
    let mut bits = 0u8;
    for (s, _) in &notes {
        bits |= 1 << (7 - s);
    }
    o.u8(bits);
    for (_, n) in notes {
        write_note(o, n);
    }
    o.i16(0);
}

fn has_note_fx(n: &Note) -> bool {
    let f = &n.fx;
    f.bend.is_some()
        || f.hammer
        || f.let_ring
        || f.grace.is_some()
        || f.staccato
        || f.palm_mute
        || f.tremolo.is_some()
        || f.slide != Slide::None
        || f.harmonic != Harmonic::None
        || f.trill.is_some()
        || f.vibrato
}

fn write_note(o: &mut Out, n: &Note) {
    let f = &n.fx;
    let mut flags = 0x20u8;
    if f.heavy_accent {
        flags |= 0x02;
    }
    if f.ghost {
        flags |= 0x04;
    }
    if has_note_fx(n) {
        flags |= 0x08;
    }
    let dynamic = DYNAMICS
        .iter()
        .position(|d| d.1 == super::dynamic_vel(n.velocity))
        .unwrap_or(5) as i8
        + 1;
    if dynamic != 6 {
        flags |= 0x10;
    }
    if f.accent {
        flags |= 0x40;
    }
    if f.left_finger > 0 || f.right_finger > 0 {
        flags |= 0x80;
    }
    o.u8(flags);
    o.u8(if n.tie {
        2
    } else if f.dead {
        3
    } else {
        1
    });
    if flags & 0x10 != 0 {
        o.i8(dynamic);
    }
    o.i8(n.fret.min(99) as i8);
    if flags & 0x80 != 0 {
        o.i8(f.left_finger as i8 - 1);
        o.i8(f.right_finger as i8 - 1);
    }
    o.u8(0);
    if flags & 0x08 == 0 {
        return;
    }
    let mut f1 = 0u8;
    let mut f2 = 0u8;
    if f.bend.is_some() {
        f1 |= 0x01;
    }
    if f.hammer {
        f1 |= 0x02;
    }
    if f.let_ring {
        f1 |= 0x08;
    }
    if f.grace.is_some() {
        f1 |= 0x10;
    }
    if f.staccato {
        f2 |= 0x01;
    }
    if f.palm_mute {
        f2 |= 0x02;
    }
    if f.tremolo.is_some() {
        f2 |= 0x04;
    }
    if f.slide != Slide::None {
        f2 |= 0x08;
    }
    if f.harmonic != Harmonic::None {
        f2 |= 0x10;
    }
    if f.trill.is_some() {
        f2 |= 0x20;
    }
    if f.vibrato {
        f2 |= 0x40;
    }
    o.u8(f1);
    o.u8(f2);
    if let Some(b) = &f.bend {
        write_bend(o, b);
    }
    if let Some(g) = &f.grace {
        o.i8(g.fret.min(99) as i8);
        o.u8(6);
        o.i8(g.transition as i8);
        o.u8(match g.base {
            64 => 1,
            32 => 2,
            _ => 3,
        });
        o.u8(g.dead as u8 | (g.on_beat as u8) << 1);
    }
    if let Some(t) = f.tremolo {
        o.u8(match t {
            8 => 1,
            32 => 3,
            _ => 2,
        });
    }
    if f.slide != Slide::None {
        o.u8(match f.slide {
            Slide::Shift => 0x01,
            Slide::Legato => 0x02,
            Slide::OutDown => 0x04,
            Slide::OutUp => 0x08,
            Slide::InBelow => 0x10,
            Slide::InAbove => 0x20,
            Slide::None => 0,
        });
    }
    match f.harmonic {
        Harmonic::None => {}
        Harmonic::Natural => o.u8(1),
        Harmonic::Artificial => {
            o.u8(2);
            o.u8(0);
            o.u8(0);
            o.u8(0);
        }
        Harmonic::Tapped => {
            o.u8(3);
            o.u8(n.fret.saturating_add(12));
        }
        Harmonic::Pinch => o.u8(4),
        Harmonic::Semi => o.u8(5),
    }
    if let Some((fret, period)) = f.trill {
        o.i8(fret.min(99) as i8);
        o.i8(match period {
            16 => 1,
            64 => 3,
            _ => 2,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn round_trips_effects() {
        let mut d = Document::new();
        d.info.title = "Round trip".into();
        d.tempo = 96.0;
        d.measures[1].tempo = Some(140.0);
        d.measures[2].repeat_open = true;
        d.measures[3].repeat_close = 2;
        d.measures[3].endings = 0b01;
        d.measures[4].marker = Some("Chorus".into());
        d.measures[5].sig = (6, 8);
        d.measures[0].key = 2;
        d.tracks[0].capo = 3;
        d.add_track(Track::bass("Bass"));
        d.add_track(Track::drums("Drums"));
        let mut a = Note::new(5, 5);
        a.fx.hammer = true;
        a.fx.palm_mute = true;
        a.fx.accent = true;
        let mut b = Note::new(5, 7);
        b.fx.bend = Some(Bend::up(100));
        b.fx.vibrato = true;
        b.velocity = 63;
        let mut c = Note::new(4, 12);
        c.fx.harmonic = Harmonic::Natural;
        c.fx.slide = Slide::Legato;
        c.fx.grace = Some(Grace {
            fret: 10,
            base: 32,
            dead: false,
            on_beat: false,
            transition: 1,
        });
        let mut e = Note::new(3, 9);
        e.fx.trill = Some((11, 32));
        e.fx.dead = true;
        e.fx.ghost = true;
        let mut tied = Note::new(4, 12);
        tied.tie = true;
        d.tracks[0].bars[0].voices[0] = vec![
            Beat {
                dur: Duration::new(8),
                notes: vec![a],
                ..Default::default()
            },
            Beat {
                dur: Duration::new(8),
                notes: vec![b],
                text: Some("Bend!".into()),
                ..Default::default()
            },
            Beat {
                dur: Duration::new(8).tuplet(3, 2),
                notes: vec![c],
                ..Default::default()
            },
            Beat {
                dur: Duration::new(8).tuplet(3, 2),
                notes: vec![tied],
                ..Default::default()
            },
            Beat {
                dur: Duration::new(8).tuplet(3, 2),
                notes: vec![e],
                fx: BeatFx {
                    stroke: Stroke::Down,
                    tremolo_bar: Some(Bend::release(-100)),
                    ..Default::default()
                },
                ..Default::default()
            },
            Beat::rest(Duration::new(4).dotted(1)),
            Beat {
                dur: Duration::new(8),
                notes: vec![Note::new(0, 0), Note::new(1, 2), Note::new(2, 2)],
                ..Default::default()
            },
        ];
        d.tracks[2].bars[0].voices[0] = vec![Beat {
            dur: Duration::new(1),
            notes: vec![Note::new(0, 36)],
            ..Default::default()
        }];
        d.normalize();
        let bytes = write(&d, "x.gp5").unwrap();
        let back = read("x.gp5", &bytes).unwrap();
        assert_eq!(back.info.title, "Round trip");
        assert_eq!(back.tempo, 96.0);
        assert_eq!(back.measures, d.measures);
        assert_eq!(back.tracks.len(), 3);
        assert_eq!(back.tracks[0].capo, 3);
        assert!(back.tracks[2].drums);
        assert_eq!(back.tracks[1].strings, BASS.to_vec());
        assert_eq!(back.tracks[0].bars[0], d.tracks[0].bars[0]);
        assert_eq!(back.tracks[2].bars[0], d.tracks[2].bars[0]);
    }

    fn beat(dur: Duration, notes: Vec<Note>) -> Beat {
        Beat {
            dur,
            notes,
            ..Default::default()
        }
    }

    fn round_trip(d: &Document) -> Document {
        let mut back = read("x.gp5", &write(d, "x.gp5").unwrap()).unwrap();
        back.normalize();
        back
    }

    /// The file has no double dots: the bar keeps its length all the same.
    #[test]
    fn double_dots_keep_their_length() {
        let mut d = Document::new();
        let mut a = Note::new(2, 5);
        a.fx.hammer = true;
        a.fx.accent = true;
        d.tracks[0].bars[0].voices[0] = vec![
            beat(Duration::new(4).dotted(2), vec![a]),
            beat(Duration::new(16), vec![Note::new(2, 7)]),
            beat(Duration::new(2), vec![Note::new(3, 5)]),
        ];
        d.normalize();
        let v = &round_trip(&d).tracks[0].bars[0].voices[0];
        let durs: Vec<Duration> = v.iter().map(|b| b.dur).collect();
        assert_eq!(
            durs,
            vec![
                Duration::new(4).dotted(1),
                Duration::new(16),
                Duration::new(16),
                Duration::new(2)
            ]
        );
        assert!(v[0].notes[0].fx.accent && !v[0].notes[0].fx.hammer);
        assert!(v[1].notes[0].tie && v[1].notes[0].fx.hammer);
        assert_eq!((v[1].notes[0].string, v[1].notes[0].fret), (2, 5));
        assert_eq!((v[2].notes[0].fret, v[2].notes[0].tie), (7, false));
    }

    /// An eight-string guitar: the file holds seven, and each note still
    /// sounds as it did.
    #[test]
    fn more_than_seven_strings() {
        let mut d = Document::new();
        let t = &mut d.tracks[0];
        t.strings = vec![30, 35, 40, 45, 50, 55, 59, 64];
        t.bars[0].voices[0] = vec![
            beat(Duration::new(4), vec![Note::new(7, 3), Note::new(1, 2)]),
            beat(Duration::new(4), vec![Note::new(0, 7)]),
            beat(Duration::new(2), vec![Note::new(0, 1)]),
        ];
        d.normalize();
        let back = round_trip(&d);
        let t = &back.tracks[0];
        assert_eq!(t.strings, d.tracks[0].strings[1..]);
        let keys = |t: &Track| -> Vec<Vec<u8>> {
            t.bars[0].voices[0]
                .iter()
                .map(|b| b.notes.iter().map(|n| t.key_of(n)).collect())
                .collect()
        };
        assert_eq!(keys(t)[..2], keys(&d.tracks[0])[..2]);
        // Below them all: there is nowhere for it.
        assert!(keys(t)[2].is_empty());
    }

    #[test]
    fn curly_quotes_and_tied_frets() {
        let mut d = Document::new();
        d.info.title = "Don\u{2019}t \u{2013} \u{e9}".into();
        let mut tied = Note::new(2, 0);
        tied.tie = true;
        d.tracks[0].bars[0].voices[0] = vec![
            beat(Duration::new(2), vec![Note::new(2, 5)]),
            beat(Duration::new(2), vec![tied]),
        ];
        let back = round_trip(&d);
        assert_eq!(back.info.title, d.info.title);
        // A tied note is at the fret of the one it holds.
        assert_eq!(back.tracks[0].bars[0].voices[0][1].notes[0].fret, 5);
    }

    #[test]
    fn each_drum_kit_keeps_its_mix() {
        let mut d = Document::new();
        for (volume, pan) in [(104, 32), (40, 96)] {
            let mut t = Track::drums("Drums");
            t.bars = vec![Bar::default(); d.measures.len()];
            (t.volume, t.pan) = (volume, pan);
            d.tracks.push(t);
        }
        d.normalize();
        let back = crate::doc::gp_read::read(&super::write(&d)).unwrap();
        for (t, was) in back.tracks.iter().zip(&d.tracks).skip(1) {
            assert_eq!((t.drums, t.volume, t.pan), (true, was.volume, was.pan));
        }
    }
}
