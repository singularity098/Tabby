//! Editing a [`Document`]: a cursor on a beat and string of a track, a
//! selection of bars, undo and redo, and every change the editor makes
//! (notes, note values, effects, bars, tracks) as a method that keeps the
//! document whole.
//!
//! Typing works as in Guitar Pro: the cursor sits on a string of a beat;
//! digits put a note there (two typed quickly make a two-digit fret);
//! moving right past the end of a bar that isn't full adds a beat of the
//! current note value, and past the last bar adds a bar.

use std::time::{Duration as StdDuration, Instant};

use tablature::doc::{
    Bar, Beat, Bend, Document, Duration, Grace, Harmonic, MeasureHead, Note, Slide, Stroke,
    Technique, Track,
};

/// Where the cursor is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub track: usize,
    pub measure: usize,
    pub voice: usize,
    pub beat: usize,
    /// 0 is the lowest string.
    pub string: u8,
}

/// The most undo steps kept.
const UNDO: usize = 200;

/// How soon a second digit makes a two-digit fret.
const SECOND_DIGIT: StdDuration = StdDuration::from_millis(900);

/// Bars copied, with the track they came from.
#[derive(Clone, Debug)]
pub struct Clip {
    pub bars: Vec<Bar>,
    pub heads: Vec<MeasureHead>,
}

#[derive(Clone, Debug)]
struct Snapshot {
    doc: Document,
    cursor: Cursor,
}

/// What the editor is working on.
pub struct Editor {
    pub doc: Document,
    pub cursor: Cursor,
    /// Bars selected (first, last), in the cursor's track.
    pub selection: Option<(usize, usize)>,
    /// Changed since it was last saved.
    pub dirty: bool,
    /// The value new beats are given.
    pub duration: Duration,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The digit typed last, where and when (for two-digit frets).
    last_digit: Option<(Cursor, u8, Instant)>,
    pub clip: Option<Clip>,
    /// Bumped on every change, so views know to lay out again.
    pub generation: u64,
    /// Notes picked out (Ctrl+click, a box dragged round them), in the
    /// cursor's track: deleting, transposing, moving to other strings and
    /// effects act on all of them.
    pub picked: Vec<NoteRef>,
}

/// A note of the cursor's track: its bar, voice, beat and string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NoteRef {
    pub measure: usize,
    pub voice: usize,
    pub beat: usize,
    pub string: u8,
}

impl Default for Editor {
    fn default() -> Self {
        Editor::new(Document::new())
    }
}

impl Editor {
    pub fn new(mut doc: Document) -> Editor {
        doc.normalize();
        Editor {
            doc,
            cursor: Cursor::default(),
            selection: None,
            dirty: false,
            duration: Duration::new(4),
            undo: Vec::new(),
            redo: Vec::new(),
            last_digit: None,
            clip: None,
            generation: 1,
            picked: Vec::new(),
        }
    }

    /// Replaces the document (a file opened): no undo past it.
    pub fn load(&mut self, doc: Document) {
        *self = Editor {
            clip: self.clip.take(),
            generation: self.generation + 1,
            ..Editor::new(doc)
        };
    }

    // ------------------------------------------------------------ undo

    /// Keeps the document as it is, to come back to with undo.
    fn checkpoint(&mut self) {
        self.undo.push(Snapshot {
            doc: self.doc.clone(),
            cursor: self.cursor,
        });
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.generation += 1;
        self.clamp();
    }

    /// Makes a change, with an undo step for it.
    pub fn edit(&mut self, f: impl FnOnce(&mut Editor)) {
        self.checkpoint();
        f(self);
        self.changed();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.redo.push(Snapshot {
                doc: std::mem::replace(&mut self.doc, s.doc),
                cursor: self.cursor,
            });
            self.cursor = s.cursor;
            self.last_digit = None;
            self.changed();
        }
    }

    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(Snapshot {
                doc: std::mem::replace(&mut self.doc, s.doc),
                cursor: self.cursor,
            });
            self.cursor = s.cursor;
            self.last_digit = None;
            self.changed();
        }
    }

    // ---------------------------------------------------------- where

    pub fn track(&self) -> &Track {
        &self.doc.tracks[self.cursor.track]
    }

    pub fn voice(&self) -> &[Beat] {
        self.track().bars[self.cursor.measure].voice(self.cursor.voice)
    }

    fn voice_mut(&mut self) -> &mut Vec<Beat> {
        let c = self.cursor;
        let bar = &mut self.doc.tracks[c.track].bars[c.measure];
        while bar.voices.len() <= c.voice {
            bar.voices.push(Vec::new());
        }
        &mut bar.voices[c.voice]
    }

    /// The beat under the cursor, if the voice has one there.
    pub fn beat(&self) -> Option<&Beat> {
        self.voice().get(self.cursor.beat)
    }

    /// The beat under the cursor, made if need be (a rest of the current
    /// value at the end of the voice).
    fn beat_mut(&mut self) -> &mut Beat {
        let d = self.duration;
        let i = self.cursor.beat;
        let v = self.voice_mut();
        while v.len() <= i {
            v.push(Beat::rest(d));
        }
        &mut v[i]
    }

    /// The note under the cursor.
    pub fn note(&self) -> Option<&Note> {
        self.beat()?.note_on(self.cursor.string)
    }

    fn note_mut(&mut self) -> Option<&mut Note> {
        let s = self.cursor.string;
        let c = self.cursor;
        self.doc.tracks[c.track].bars[c.measure]
            .voices
            .get_mut(c.voice)?
            .get_mut(c.beat)?
            .note_on_mut(s)
    }

    /// Keeps the cursor on something that exists.
    pub fn clamp(&mut self) {
        let c = &mut self.cursor;
        c.track = c.track.min(self.doc.tracks.len().saturating_sub(1));
        c.measure = c.measure.min(self.doc.measures.len().saturating_sub(1));
        c.voice = c.voice.min(1);
        let t = &self.doc.tracks[c.track];
        c.string = c.string.min(t.strings.len().saturating_sub(1) as u8);
        let n = t.bars[c.measure].voice(c.voice).len();
        c.beat = c.beat.min(n);
        if let Some((a, b)) = self.selection {
            let last = self.doc.measures.len() - 1;
            self.selection = Some((a.min(last), b.min(last)));
        }
    }

    // --------------------------------------------------------- moving

    /// Moves to the next beat; past the end of a bar that isn't full, adds
    /// a beat of the current value; past the last bar, adds a bar.
    pub fn right(&mut self) {
        self.last_digit = None;
        let n = self.voice().len();
        let c = self.cursor;
        if c.beat + 1 < n {
            self.cursor.beat += 1;
            return;
        }
        let bar = &self.track().bars[c.measure];
        let full = bar.voice_ticks(c.voice) >= self.doc.measures[c.measure].ticks();
        if !full && c.beat < n {
            let d = self.duration;
            self.edit(|e| {
                e.voice_mut().push(Beat::rest(d));
                e.cursor.beat += 1;
            });
            return;
        }
        if c.measure + 1 >= self.doc.measures.len() {
            self.edit(|e| e.doc.push_measure());
        }
        self.cursor.measure += 1;
        self.cursor.beat = 0;
    }

    pub fn left(&mut self) {
        self.last_digit = None;
        if self.cursor.beat > 0 {
            self.cursor.beat -= 1;
        } else if self.cursor.measure > 0 {
            self.cursor.measure -= 1;
            self.cursor.beat = self.voice().len().saturating_sub(1);
        }
    }

    /// A string up (towards the highest).
    pub fn up(&mut self) {
        self.last_digit = None;
        let n = self.track().strings.len() as u8;
        if self.cursor.string + 1 < n {
            self.cursor.string += 1;
        }
    }

    pub fn down(&mut self) {
        self.last_digit = None;
        self.cursor.string = self.cursor.string.saturating_sub(1);
    }

    pub fn next_bar(&mut self) {
        self.last_digit = None;
        if self.cursor.measure + 1 < self.doc.measures.len() {
            self.cursor.measure += 1;
            self.cursor.beat = 0;
        }
    }

    pub fn prev_bar(&mut self) {
        self.last_digit = None;
        if self.cursor.beat > 0 {
            self.cursor.beat = 0;
        } else if self.cursor.measure > 0 {
            self.cursor.measure -= 1;
            self.cursor.beat = 0;
        }
    }

    pub fn home(&mut self) {
        self.cursor.measure = 0;
        self.cursor.beat = 0;
    }

    pub fn end(&mut self) {
        self.cursor.measure = self.doc.measures.len() - 1;
        self.cursor.beat = self.voice().len().saturating_sub(1);
    }

    /// Puts the cursor on a beat and string (a click).
    pub fn go(&mut self, measure: usize, voice: usize, beat: usize, string: u8) {
        self.last_digit = None;
        self.cursor.measure = measure;
        self.cursor.voice = voice;
        self.cursor.beat = beat;
        self.cursor.string = string;
        self.clamp();
    }

    pub fn set_track(&mut self, t: usize) {
        self.last_digit = None;
        if t != self.cursor.track {
            self.picked.clear();
        }
        self.cursor.track = t;
        self.selection = None;
        self.clamp();
    }

    pub fn set_voice(&mut self, v: usize) {
        self.cursor.voice = v.min(1);
        self.cursor.beat = 0;
        self.clamp();
    }

    /// Selects bars from the anchor (the cursor's bar, or the selection's
    /// first) to `measure`.
    pub fn select_to(&mut self, measure: usize) {
        let anchor = self.selection.map_or(self.cursor.measure, |s| s.0);
        let m = measure.min(self.doc.measures.len() - 1);
        self.selection = Some((anchor, m));
    }

    /// The selected bars in order, or the cursor's.
    pub fn selected(&self) -> (usize, usize) {
        match self.selection {
            Some((a, b)) => (a.min(b), a.max(b)),
            None => (self.cursor.measure, self.cursor.measure),
        }
    }

    // ---------------------------------------------------------- notes

    /// A digit typed: a fret on the cursor's string (a second digit soon
    /// after the first makes a two-digit fret).
    pub fn digit(&mut self, d: u8) {
        let now = Instant::now();
        let frets = self.track().frets.max(12);
        let drums = self.track().drums;
        let mut fret = d;
        if let Some((at, first, when)) = self.last_digit {
            let combined = first as u32 * 10 + d as u32;
            let limit = if drums { 127 } else { frets as u32 };
            if at == self.cursor && now.duration_since(when) < SECOND_DIGIT && combined <= limit {
                fret = combined as u8;
                // The first digit's note is replaced, not a new step.
                self.set_fret_quiet(fret);
                self.last_digit = Some((self.cursor, fret, now));
                return;
            }
        }
        self.set_fret(fret);
        self.last_digit = Some((self.cursor, fret, now));
    }

    /// Puts a note at `fret` on the cursor's string (replacing what is
    /// there; a rest becomes a note).
    pub fn set_fret(&mut self, fret: u8) {
        self.edit(|e| e.put(fret));
    }

    /// The same, folded into the last undo step (a second digit).
    fn set_fret_quiet(&mut self, fret: u8) {
        self.put(fret);
        self.changed();
    }

    fn put(&mut self, fret: u8) {
        let s = self.cursor.string;
        let d = self.duration;
        // A note typed on a rest takes the chosen note value (an empty bar
        // becomes a quarter and rests, not a whole note).
        if self.beat().is_some_and(|b| b.is_rest() && b.dur != d) {
            self.beat_mut().dur = d;
            self.fit();
        }
        let b = self.beat_mut();
        match b.note_on_mut(s) {
            Some(n) => {
                n.fret = fret;
                n.tie = false;
                n.fx.dead = false;
            }
            None => {
                b.notes.push(Note::new(s, fret));
                b.notes.sort_by_key(|n| n.string);
            }
        }
    }

    /// Takes the note off the cursor's string (the beat becomes a rest
    /// when it has no notes left).
    pub fn delete_note(&mut self) {
        if self.note().is_none() {
            return;
        }
        let s = self.cursor.string;
        self.edit(|e| e.beat_mut().notes.retain(|n| n.string != s));
    }

    /// Takes the beat out of its bar (the bar is filled out again with
    /// rests at the end).
    pub fn delete_beat(&mut self) {
        let (a, b) = self.selected();
        if self.selection.is_some() && a != b {
            self.clear_bars();
            return;
        }
        if self.beat().is_none() {
            return;
        }
        self.edit(|e| {
            let i = e.cursor.beat;
            e.voice_mut().remove(i);
            e.fit();
        });
    }

    /// Adds a rest of the current value before the cursor's beat.
    pub fn insert_beat(&mut self) {
        let d = self.duration;
        self.edit(|e| {
            let i = e.cursor.beat.min(e.voice().len());
            e.voice_mut().insert(i, Beat::rest(d));
            e.fit();
        });
    }

    /// Makes the cursor's beat a rest.
    pub fn make_rest(&mut self) {
        if self.beat().is_none_or(|b| b.is_rest()) {
            return;
        }
        self.edit(|e| e.beat_mut().notes.clear());
    }

    /// Fills the bar out with rests if it is short, and takes trailing
    /// rests off if it is too long.
    fn fit(&mut self) {
        let c = self.cursor;
        let len = self.doc.measures[c.measure].ticks();
        let v = self.voice_mut();
        let mut have: u32 = v.iter().map(|b| b.dur.ticks()).sum();
        while have > len && v.last().is_some_and(|b| b.is_rest()) && v.len() > c.beat + 1 {
            have -= v.pop().unwrap().dur.ticks();
        }
        if have < len {
            v.extend(Duration::fill(len - have).into_iter().map(Beat::rest));
        }
    }

    // ----------------------------------------------------- note values

    /// Gives the cursor's beat (and new beats) a note value.
    pub fn set_duration(&mut self, base: u8) {
        self.duration.base = base;
        self.apply_duration();
    }

    pub fn shorter(&mut self) {
        self.duration = self.beat().map_or(self.duration, |b| b.dur).shorter();
        self.apply_duration();
    }

    pub fn longer(&mut self) {
        self.duration = self.beat().map_or(self.duration, |b| b.dur).longer();
        self.apply_duration();
    }

    pub fn toggle_dot(&mut self) {
        let cur = self.beat().map_or(self.duration, |b| b.dur);
        self.duration = cur.dotted(if cur.dots == 0 { 1 } else { 0 });
        self.apply_duration();
    }

    pub fn toggle_double_dot(&mut self) {
        let cur = self.beat().map_or(self.duration, |b| b.dur);
        self.duration = cur.dotted(if cur.dots == 2 { 0 } else { 2 });
        self.apply_duration();
    }

    /// Makes the beat one of a tuplet of `n` (1: none).
    pub fn set_tuplet(&mut self, n: u8) {
        let cur = self.beat().map_or(self.duration, |b| b.dur);
        let (a, b) = Duration::tuplet_of(n);
        self.duration = cur.tuplet(a, b);
        self.apply_duration();
    }

    fn apply_duration(&mut self) {
        let d = self.duration;
        if self.beat().is_some_and(|b| b.dur == d) || self.beat().is_none() {
            return;
        }
        self.edit(|e| {
            e.beat_mut().dur = d;
            e.fit();
        });
    }

    /// Whether the cursor's bar holds more than its time signature (shown
    /// as a warning).
    pub fn bar_overfull(&self, track: usize, measure: usize) -> bool {
        let bar = &self.doc.tracks[track].bars[measure];
        let len = self.doc.measures[measure].ticks();
        (0..bar.voices.len()).any(|v| bar.voice_ticks(v) > len)
    }

    // -------------------------------------------------------- effects

    /// Changes the note under the cursor (if there is one), or every note
    /// picked out, with undo.
    pub fn with_note(&mut self, f: impl Fn(&mut Note)) {
        let picks = self.picks();
        if !picks.is_empty() {
            let t = self.cursor.track;
            self.edit(|e| {
                for r in &picks {
                    if let Some(n) = e.note_at_mut(t, r) {
                        f(n);
                    }
                }
            });
            return;
        }
        if self.note().is_none() {
            return;
        }
        self.edit(|e| {
            if let Some(n) = e.note_mut() {
                f(n);
            }
        });
    }

    // ---------------------------------------------------- picked notes

    fn note_at(&self, r: &NoteRef) -> Option<&Note> {
        self.track()
            .bars
            .get(r.measure)?
            .voices
            .get(r.voice)?
            .get(r.beat)?
            .note_on(r.string)
    }

    fn note_at_mut(&mut self, track: usize, r: &NoteRef) -> Option<&mut Note> {
        self.doc.tracks[track]
            .bars
            .get_mut(r.measure)?
            .voices
            .get_mut(r.voice)?
            .get_mut(r.beat)?
            .note_on_mut(r.string)
    }

    /// The notes picked out that are still there.
    pub fn picks(&self) -> Vec<NoteRef> {
        self.picked
            .iter()
            .copied()
            .filter(|r| self.note_at(r).is_some())
            .collect()
    }

    /// The note under the cursor, as a reference.
    pub fn cursor_note(&self) -> Option<NoteRef> {
        let c = self.cursor;
        self.note().map(|_| NoteRef {
            measure: c.measure,
            voice: c.voice,
            beat: c.beat,
            string: c.string,
        })
    }

    /// Adds a note to the notes picked out, or takes it out (the cursor's
    /// note joins them when picking starts).
    pub fn toggle_pick(&mut self, r: NoteRef) {
        if self.note_at(&r).is_none() {
            return;
        }
        self.picked = self.picks();
        if self.picked.is_empty() {
            if let Some(c) = self.cursor_note().filter(|c| *c != r) {
                self.picked.push(c);
            }
        }
        match self.picked.iter().position(|p| *p == r) {
            Some(i) => {
                self.picked.remove(i);
            }
            None => self.picked.push(r),
        }
        self.picked.sort();
    }

    /// Picks these notes out (added to those picked, or instead of them).
    pub fn pick(&mut self, notes: Vec<NoteRef>, add: bool) {
        if !add {
            self.picked.clear();
        }
        for r in notes {
            if self.note_at(&r).is_some() && !self.picked.contains(&r) {
                self.picked.push(r);
            }
        }
        self.picked.sort();
    }

    /// Takes the notes picked out off (their beats become rests when
    /// they have no notes left); false when none are.
    pub fn delete_picked(&mut self) -> bool {
        let picks = self.picks();
        if picks.is_empty() {
            return false;
        }
        let t = self.cursor.track;
        self.edit(|e| {
            for r in &picks {
                if let Some(b) = e.doc.tracks[t].bars[r.measure]
                    .voices
                    .get_mut(r.voice)
                    .and_then(|v| v.get_mut(r.beat))
                {
                    b.notes.retain(|n| n.string != r.string);
                }
            }
        });
        self.picked.clear();
        true
    }

    /// Changes every note of the cursor's beat.
    pub fn with_beat(&mut self, f: impl FnOnce(&mut Beat)) {
        if self.beat().is_none() {
            return;
        }
        self.edit(|e| f(e.beat_mut()));
    }

    pub fn toggle(&mut self, fx: Effect) {
        match fx {
            Effect::Tie => self.with_note(|n| n.tie = !n.tie),
            Effect::Hammer => self.with_note(|n| n.fx.hammer = !n.fx.hammer),
            Effect::Slide => self.with_note(|n| {
                n.fx.slide = if n.fx.slide == Slide::Legato {
                    Slide::None
                } else {
                    Slide::Legato
                }
            }),
            Effect::ShiftSlide => self.with_note(|n| {
                n.fx.slide = if n.fx.slide == Slide::Shift {
                    Slide::None
                } else {
                    Slide::Shift
                }
            }),
            Effect::SlideInBelow => self.with_note(|n| {
                n.fx.slide = if n.fx.slide == Slide::InBelow {
                    Slide::None
                } else {
                    Slide::InBelow
                }
            }),
            Effect::SlideInAbove => self.with_note(|n| {
                n.fx.slide = if n.fx.slide == Slide::InAbove {
                    Slide::None
                } else {
                    Slide::InAbove
                }
            }),
            Effect::SlideOutDown => self.with_note(|n| {
                n.fx.slide = if n.fx.slide == Slide::OutDown {
                    Slide::None
                } else {
                    Slide::OutDown
                }
            }),
            Effect::SlideOutUp => self.with_note(|n| {
                n.fx.slide = if n.fx.slide == Slide::OutUp {
                    Slide::None
                } else {
                    Slide::OutUp
                }
            }),
            Effect::Bend => self.with_note(|n| n.fx.bend = toggle_bend(&n.fx.bend, Bend::up(100))),
            Effect::BendHalf => {
                self.with_note(|n| n.fx.bend = toggle_bend(&n.fx.bend, Bend::up(50)))
            }
            Effect::BendRelease => {
                self.with_note(|n| n.fx.bend = toggle_bend(&n.fx.bend, Bend::up_release(100)))
            }
            Effect::PreBend => {
                self.with_note(|n| n.fx.bend = toggle_bend(&n.fx.bend, Bend::release(100)))
            }
            Effect::Vibrato => self.with_note(|n| n.fx.vibrato = !n.fx.vibrato),
            Effect::PalmMute => {
                self.with_beat_notes(|n, on| n.fx.palm_mute = on, |n| n.fx.palm_mute)
            }
            Effect::LetRing => self.with_beat_notes(|n, on| n.fx.let_ring = on, |n| n.fx.let_ring),
            Effect::Dead => self.with_note(|n| n.fx.dead = !n.fx.dead),
            Effect::Ghost => self.with_note(|n| n.fx.ghost = !n.fx.ghost),
            Effect::Accent => self.with_note(|n| n.fx.accent = !n.fx.accent),
            Effect::HeavyAccent => self.with_note(|n| n.fx.heavy_accent = !n.fx.heavy_accent),
            Effect::Staccato => self.with_note(|n| n.fx.staccato = !n.fx.staccato),
            Effect::Harmonic => self.with_note(|n| {
                n.fx.harmonic = if n.fx.harmonic == Harmonic::Natural {
                    Harmonic::None
                } else {
                    Harmonic::Natural
                }
            }),
            Effect::ArtificialHarmonic => self.with_note(|n| {
                n.fx.harmonic = if n.fx.harmonic == Harmonic::Artificial {
                    Harmonic::None
                } else {
                    Harmonic::Artificial
                }
            }),
            Effect::PinchHarmonic => self.with_note(|n| {
                n.fx.harmonic = if n.fx.harmonic == Harmonic::Pinch {
                    Harmonic::None
                } else {
                    Harmonic::Pinch
                }
            }),
            Effect::TappedHarmonic => self.with_note(|n| {
                n.fx.harmonic = if n.fx.harmonic == Harmonic::Tapped {
                    Harmonic::None
                } else {
                    Harmonic::Tapped
                }
            }),
            Effect::Tremolo => self.with_note(|n| {
                n.fx.tremolo = if n.fx.tremolo.is_some() {
                    None
                } else {
                    Some(16)
                }
            }),
            Effect::Trill => self.with_note(|n| {
                n.fx.trill = if n.fx.trill.is_some() {
                    None
                } else {
                    Some((n.fret.saturating_add(2), 16))
                }
            }),
            Effect::Grace => self.with_note(|n| {
                n.fx.grace = if n.fx.grace.is_some() {
                    None
                } else {
                    Some(Grace {
                        fret: n.fret.saturating_sub(2),
                        base: 32,
                        dead: false,
                        on_beat: false,
                        transition: 3,
                    })
                }
            }),
            Effect::StrokeDown => self.with_beat(|b| {
                b.fx.stroke = if b.fx.stroke == Stroke::Down {
                    Stroke::None
                } else {
                    Stroke::Down
                }
            }),
            Effect::StrokeUp => self.with_beat(|b| {
                b.fx.stroke = if b.fx.stroke == Stroke::Up {
                    Stroke::None
                } else {
                    Stroke::Up
                }
            }),
            Effect::PickDown => self.with_beat(|b| b.fx.pick = if b.fx.pick == 1 { 0 } else { 1 }),
            Effect::PickUp => self.with_beat(|b| b.fx.pick = if b.fx.pick == 2 { 0 } else { 2 }),
            Effect::Tap => self.with_beat(|b| {
                b.fx.technique = if b.fx.technique == Technique::Tap {
                    Technique::None
                } else {
                    Technique::Tap
                }
            }),
            Effect::Slap => self.with_beat(|b| {
                b.fx.technique = if b.fx.technique == Technique::Slap {
                    Technique::None
                } else {
                    Technique::Slap
                }
            }),
            Effect::Pop => self.with_beat(|b| {
                b.fx.technique = if b.fx.technique == Technique::Pop {
                    Technique::None
                } else {
                    Technique::Pop
                }
            }),
            Effect::FadeIn => self.with_beat(|b| b.fx.fade_in = !b.fx.fade_in),
            Effect::Dip => self.with_beat(|b| {
                b.fx.tremolo_bar = if b.fx.tremolo_bar.is_some() {
                    None
                } else {
                    Some(Bend {
                        points: vec![(0, 0), (30, -100), (60, 0)],
                    })
                }
            }),
        }
    }

    /// Whether an effect is on for the cursor's note (or beat).
    pub fn is_on(&self, fx: Effect) -> bool {
        let n = self.note();
        let b = self.beat();
        let nf = |f: fn(&Note) -> bool| n.is_some_and(f);
        match fx {
            Effect::Tie => nf(|n| n.tie),
            Effect::Hammer => nf(|n| n.fx.hammer),
            Effect::Slide => nf(|n| n.fx.slide == Slide::Legato),
            Effect::ShiftSlide => nf(|n| n.fx.slide == Slide::Shift),
            Effect::SlideInBelow => nf(|n| n.fx.slide == Slide::InBelow),
            Effect::SlideInAbove => nf(|n| n.fx.slide == Slide::InAbove),
            Effect::SlideOutDown => nf(|n| n.fx.slide == Slide::OutDown),
            Effect::SlideOutUp => nf(|n| n.fx.slide == Slide::OutUp),
            Effect::Bend => nf(|n| n.fx.bend.as_ref() == Some(&Bend::up(100))),
            Effect::BendHalf => nf(|n| n.fx.bend.as_ref() == Some(&Bend::up(50))),
            Effect::BendRelease => nf(|n| n.fx.bend.as_ref() == Some(&Bend::up_release(100))),
            Effect::PreBend => nf(|n| n.fx.bend.as_ref() == Some(&Bend::release(100))),
            Effect::Vibrato => nf(|n| n.fx.vibrato),
            Effect::PalmMute => nf(|n| n.fx.palm_mute),
            Effect::LetRing => nf(|n| n.fx.let_ring),
            Effect::Dead => nf(|n| n.fx.dead),
            Effect::Ghost => nf(|n| n.fx.ghost),
            Effect::Accent => nf(|n| n.fx.accent),
            Effect::HeavyAccent => nf(|n| n.fx.heavy_accent),
            Effect::Staccato => nf(|n| n.fx.staccato),
            Effect::Harmonic => nf(|n| n.fx.harmonic == Harmonic::Natural),
            Effect::ArtificialHarmonic => nf(|n| n.fx.harmonic == Harmonic::Artificial),
            Effect::PinchHarmonic => nf(|n| n.fx.harmonic == Harmonic::Pinch),
            Effect::TappedHarmonic => nf(|n| n.fx.harmonic == Harmonic::Tapped),
            Effect::Tremolo => nf(|n| n.fx.tremolo.is_some()),
            Effect::Trill => nf(|n| n.fx.trill.is_some()),
            Effect::Grace => nf(|n| n.fx.grace.is_some()),
            Effect::StrokeDown => b.is_some_and(|b| b.fx.stroke == Stroke::Down),
            Effect::StrokeUp => b.is_some_and(|b| b.fx.stroke == Stroke::Up),
            Effect::PickDown => b.is_some_and(|b| b.fx.pick == 1),
            Effect::PickUp => b.is_some_and(|b| b.fx.pick == 2),
            Effect::Tap => b.is_some_and(|b| b.fx.technique == Technique::Tap),
            Effect::Slap => b.is_some_and(|b| b.fx.technique == Technique::Slap),
            Effect::Pop => b.is_some_and(|b| b.fx.technique == Technique::Pop),
            Effect::FadeIn => b.is_some_and(|b| b.fx.fade_in),
            Effect::Dip => b.is_some_and(|b| b.fx.tremolo_bar.is_some()),
        }
    }

    /// Palm muting and let ring go on (or off) for the whole beat.
    fn with_beat_notes(&mut self, set: fn(&mut Note, bool), get: fn(&Note) -> bool) {
        let Some(b) = self.beat() else { return };
        if b.notes.is_empty() {
            return;
        }
        let on = !self.note().map_or_else(|| b.notes.iter().all(get), get);
        self.edit(|e| {
            for n in &mut e.beat_mut().notes {
                set(n, on);
            }
        });
    }

    /// Sets the loudness of the cursor's beat's notes.
    pub fn set_velocity(&mut self, v: u8) {
        self.with_beat(|b| {
            for n in &mut b.notes {
                n.velocity = v;
            }
        });
    }

    /// Text above the beat (empty: none).
    pub fn set_text(&mut self, text: &str) {
        let t = text.trim().to_string();
        self.with_beat(|b| b.text = (!t.is_empty()).then_some(t));
    }

    /// Moves the note under the cursor a string up or down, keeping its
    /// pitch (if the other string reaches it).
    pub fn move_string(&mut self, up: bool) {
        if !self.picks().is_empty() {
            self.move_picked_strings(up);
            return;
        }
        let Some(n) = self.note().cloned() else {
            return;
        };
        let t = self.track();
        if t.drums {
            return;
        }
        let key = t.key_of(&n) as i32;
        let to = if up {
            n.string as i32 + 1
        } else {
            n.string as i32 - 1
        };
        if to < 0 || to >= t.strings.len() as i32 {
            return;
        }
        if self.beat().is_some_and(|b| b.note_on(to as u8).is_some()) {
            return;
        }
        let fret = key - t.strings[to as usize] as i32 - t.capo as i32;
        if !(0..=t.frets as i32).contains(&fret) {
            return;
        }
        self.edit(|e| {
            let s = e.cursor.string;
            let b = e.beat_mut();
            if let Some(n) = b.note_on_mut(s) {
                n.string = to as u8;
                n.fret = fret as u8;
            }
            b.notes.sort_by_key(|n| n.string);
            e.cursor.string = to as u8;
        });
    }

    /// Moves every note picked out a string up or down at its pitch,
    /// those that can go (the string there is free and reaches it).
    fn move_picked_strings(&mut self, up: bool) {
        let t = self.track().clone();
        if t.drums {
            return;
        }
        let mut picks = self.picks();
        // The ones furthest along first, so they make room for the rest.
        picks.sort_by_key(|r| r.string);
        if up {
            picks.reverse();
        }
        let ti = self.cursor.track;
        let mut moved = picks.clone();
        self.edit(|e| {
            for (k, r) in picks.iter().enumerate() {
                let to = r.string as i32 + if up { 1 } else { -1 };
                if to < 0 || to >= t.strings.len() as i32 {
                    continue;
                }
                let Some(b) = e.doc.tracks[ti].bars[r.measure]
                    .voices
                    .get_mut(r.voice)
                    .and_then(|v| v.get_mut(r.beat))
                else {
                    continue;
                };
                if b.note_on(to as u8).is_some() {
                    continue;
                }
                let Some(n) = b.note_on_mut(r.string) else {
                    continue;
                };
                let key = t.key_of(n) as i32;
                let fret = key - t.strings[to as usize] as i32 - t.capo as i32;
                if !(0..=t.frets as i32).contains(&fret) {
                    continue;
                }
                n.string = to as u8;
                n.fret = fret as u8;
                b.notes.sort_by_key(|n| n.string);
                moved[k].string = to as u8;
                if e.cursor.measure == r.measure
                    && e.cursor.voice == r.voice
                    && e.cursor.beat == r.beat
                    && e.cursor.string == r.string
                {
                    e.cursor.string = to as u8;
                }
            }
        });
        moved.sort();
        self.picked = moved;
    }

    /// Raises or lowers the notes picked out, the selected bars, or the
    /// cursor's note by `semitones`, keeping each note on its string
    /// where it can.
    pub fn transpose(&mut self, semitones: i32) {
        if self.track().drums {
            return;
        }
        let picks = self.picks();
        if !picks.is_empty() {
            let frets = self.track().frets as i32;
            let t = self.cursor.track;
            self.edit(|e| {
                for r in &picks {
                    if let Some(n) = e.note_at_mut(t, r) {
                        n.fret = (n.fret as i32 + semitones).clamp(0, frets) as u8;
                    }
                }
            });
            return;
        }
        let (a, b) = self.selected();
        let whole = self.selection.is_some();
        self.edit(|e| {
            let t = e.cursor.track;
            let track = &mut e.doc.tracks[t];
            let frets = track.frets as i32;
            let shift = |n: &mut Note| {
                let f = n.fret as i32 + semitones;
                n.fret = f.clamp(0, frets) as u8;
            };
            if whole {
                for bar in &mut track.bars[a..=b] {
                    for n in bar
                        .voices
                        .iter_mut()
                        .flatten()
                        .flat_map(|b| b.notes.iter_mut())
                    {
                        shift(n);
                    }
                }
            } else if let Some(n) = e.note_mut() {
                shift(n);
            }
        });
    }

    // ----------------------------------------------------------- bars

    pub fn insert_bar(&mut self) {
        self.edit(|e| e.doc.insert_measure(e.cursor.measure));
    }

    pub fn append_bar(&mut self) {
        self.edit(|e| {
            let m = e.cursor.measure + 1;
            e.doc.insert_measure(m);
            e.cursor.measure = m;
            e.cursor.beat = 0;
        });
    }

    /// Takes the selected bars (or the cursor's) out of the song.
    pub fn delete_bars(&mut self) {
        let (a, b) = self.selected();
        if b - a + 1 >= self.doc.measures.len() {
            // The last bar can't go: empty it instead.
            self.clear_bars();
            return;
        }
        self.edit(|e| {
            for m in (a..=b).rev() {
                e.doc.remove_measure(m);
            }
            e.selection = None;
            e.cursor.measure = a.min(e.doc.measures.len() - 1);
            e.cursor.beat = 0;
        });
    }

    /// Empties the selected bars of the cursor's track.
    pub fn clear_bars(&mut self) {
        let (a, b) = self.selected();
        self.edit(|e| {
            let t = e.cursor.track;
            for m in a..=b {
                let ticks = e.doc.measures[m].ticks();
                e.doc.tracks[t].bars[m] = Bar::rests(ticks);
            }
            e.cursor.beat = 0;
        });
    }

    /// Copies the selected bars of the cursor's track.
    pub fn copy(&mut self) {
        let (a, b) = self.selected();
        self.clip = Some(Clip {
            bars: self.track().bars[a..=b].to_vec(),
            heads: self.doc.measures[a..=b].to_vec(),
        });
    }

    pub fn cut(&mut self) {
        self.copy();
        self.clear_bars();
    }

    /// Pastes copied bars over the bars from the cursor's on (adding bars
    /// at the end as needed).
    pub fn paste(&mut self) {
        let Some(clip) = self.clip.clone() else {
            return;
        };
        self.edit(|e| {
            let start = e.cursor.measure;
            let t = e.cursor.track;
            for (k, bar) in clip.bars.iter().enumerate() {
                let m = start + k;
                if m >= e.doc.measures.len() {
                    e.doc.push_measure();
                    e.doc.measures[m].sig = clip.heads[k].sig;
                }
                let n_strings = e.doc.tracks[t].strings.len() as u8;
                let mut bar = bar.clone();
                for b in bar.voices.iter_mut().flatten() {
                    b.notes.retain(|n| n.string < n_strings);
                }
                e.doc.tracks[t].bars[m] = bar;
            }
            e.selection = Some((start, start + clip.bars.len() - 1));
        });
    }

    /// Changes the selected bars' (or the cursor's bar's) heading.
    pub fn with_measures(&mut self, f: impl Fn(&mut MeasureHead)) {
        let (a, b) = self.selected();
        self.edit(|e| {
            for m in &mut e.doc.measures[a..=b] {
                f(m);
            }
            e.doc.normalize();
        });
    }

    /// The time signature from the cursor's bar on (to the next change).
    pub fn set_signature(&mut self, sig: (u8, u8)) {
        let (a, b) = self.selected();
        self.edit(|e| {
            let old = e.doc.measures[a].sig;
            let end = if e.selection.is_some() {
                b + 1
            } else {
                // Up to the next bar that changes it.
                (a + 1..e.doc.measures.len())
                    .find(|&m| e.doc.measures[m].sig != old)
                    .unwrap_or(e.doc.measures.len())
            };
            for m in &mut e.doc.measures[a..end] {
                m.sig = sig;
            }
            // Bars too long now lose trailing rests; the rest is shown as
            // overfull.
            let len = tablature::doc::MeasureHead::new(sig).ticks();
            for t in &mut e.doc.tracks {
                for bar in &mut t.bars[a..end] {
                    for v in &mut bar.voices {
                        let mut have: u32 = v.iter().map(|b| b.dur.ticks()).sum();
                        while have > len && v.last().is_some_and(|b| b.is_rest()) {
                            have -= v.pop().unwrap().dur.ticks();
                        }
                    }
                }
            }
            e.doc.normalize();
        });
    }

    /// A tempo change at the cursor's bar (None: none there).
    pub fn set_tempo(&mut self, bpm: Option<f64>) {
        let m = self.cursor.measure;
        self.edit(|e| {
            if m == 0 {
                if let Some(b) = bpm {
                    e.doc.tempo = b.clamp(10.0, 400.0);
                }
                e.doc.measures[0].tempo = None;
            } else {
                e.doc.measures[m].tempo = bpm.map(|b| b.clamp(10.0, 400.0));
            }
        });
    }

    pub fn toggle_repeat_open(&mut self) {
        let a = self.repeat_range().map_or(self.selected().0, |r| r.0);
        let on = !self.doc.measures[a].repeat_open;
        self.edit(|e| e.doc.measures[a].repeat_open = on);
    }

    /// A repeat closing at the selection's last bar, played `times` in all
    /// (0 or 1: no repeat).
    pub fn set_repeat_close(&mut self, times: u8) {
        let b = self.selected().1;
        self.edit(|e| e.doc.measures[b].repeat_close = times.saturating_sub(1));
    }

    /// The bars a repeat goes round: those selected, else the bars of the
    /// notes picked out (repeats are whole bars), else none (the cursor's
    /// bar alone, where a repeat's start and end are set one at a time).
    pub fn repeat_range(&self) -> Option<(usize, usize)> {
        if let Some((a, b)) = self.selection {
            return Some((a.min(b), a.max(b)));
        }
        let picks = self.picks();
        if !picks.is_empty() {
            let a = picks.iter().map(|p| p.measure).min()?;
            let b = picks.iter().map(|p| p.measure).max()?;
            return Some((a, b));
        }
        None
    }

    /// A repeat round the selected bars (or those of the notes picked
    /// out), played `times` in all: it starts at the first and ends at
    /// the last, any repeat marks between them taken off so they make one
    /// repeat (0 or 1 takes the repeat off them). With nothing selected,
    /// the end of a repeat at the cursor's bar, as
    /// [`Editor::set_repeat_close`].
    pub fn set_repeat(&mut self, times: u8) {
        let Some((a, b)) = self.repeat_range() else {
            self.set_repeat_close(times);
            return;
        };
        let on = times > 1;
        self.edit(|e| {
            for (m, head) in e.doc.measures.iter_mut().enumerate().take(b + 1).skip(a) {
                head.repeat_open = on && m == a;
                head.repeat_close = if on && m == b { times - 1 } else { 0 };
            }
        });
    }

    /// Toggles alternate ending `n` (1-based) on the selected bars.
    pub fn toggle_ending(&mut self, n: u8) {
        let bit = 1u32 << (n.clamp(1, 32) - 1);
        let on = self.doc.measures[self.selected().0].endings & bit == 0;
        self.with_measures(move |m| {
            if on {
                m.endings |= bit
            } else {
                m.endings &= !bit
            }
        });
    }

    pub fn set_marker(&mut self, text: &str) {
        let t = text.trim().to_string();
        let a = self.selected().0;
        self.edit(|e| e.doc.measures[a].marker = (!t.is_empty()).then_some(t));
    }

    pub fn set_key(&mut self, key: i8, minor: bool) {
        let a = self.selected().0;
        self.edit(|e| {
            let old = (e.doc.measures[a].key, e.doc.measures[a].minor);
            for m in a..e.doc.measures.len() {
                if m > a && (e.doc.measures[m].key, e.doc.measures[m].minor) != old {
                    break;
                }
                e.doc.measures[m].key = key.clamp(-7, 7);
                e.doc.measures[m].minor = minor;
            }
        });
    }

    pub fn toggle_swing(&mut self) {
        let on = !self.doc.measures[self.selected().0].swing;
        self.with_measures(move |m| m.swing = on);
    }

    // --------------------------------------------------------- tracks

    pub fn add_track(&mut self, track: Track) {
        self.edit(|e| {
            let i = e.doc.add_track(track);
            e.cursor.track = i;
            e.cursor.beat = 0;
            e.selection = None;
        });
    }

    pub fn remove_track(&mut self, i: usize) {
        if self.doc.tracks.len() <= 1 {
            return;
        }
        self.edit(|e| {
            e.doc.tracks.remove(i);
            if e.cursor.track >= i && e.cursor.track > 0 {
                e.cursor.track -= 1;
            }
        });
    }

    /// The cursor's track merged with track `other` (see
    /// [`crate::merge`]): the merged track takes the cursor's track's
    /// place and `other` goes, in one step to undo. The error says why it
    /// couldn't be.
    pub fn merge_with(&mut self, other: usize) -> Result<(), String> {
        let me = self.cursor.track;
        if !crate::merge::can_merge(&self.doc, me, other) {
            return Err(if other == me || other >= self.doc.tracks.len() {
                "Choose another track to merge with".into()
            } else {
                "Drums merge only with drums".into()
            });
        }
        let merged = crate::merge::merged_track(&self.doc, &[me, other]).map_err(|e| {
            let s = e.to_string();
            let mut c = s.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or(s)
        })?;
        self.edit(|e| {
            e.doc.tracks[me] = merged;
            e.doc.tracks.remove(other);
            e.cursor.track = if other < me { me - 1 } else { me };
            e.cursor.beat = 0;
            e.selection = None;
            e.picked.clear();
        });
        Ok(())
    }

    /// The tracks the cursor's can be merged with: (index, name).
    pub fn merge_choices(&self) -> Vec<(usize, String)> {
        let me = self.cursor.track;
        (0..self.doc.tracks.len())
            .filter(|&i| crate::merge::can_merge(&self.doc, me, i))
            .map(|i| (i, self.doc.tracks[i].name.clone()))
            .collect()
    }

    pub fn move_track(&mut self, i: usize, up: bool) {
        let j = if up { i.checked_sub(1) } else { Some(i + 1) };
        let Some(j) = j.filter(|&j| j < self.doc.tracks.len()) else {
            return;
        };
        self.edit(|e| {
            e.doc.tracks.swap(i, j);
            if e.cursor.track == i {
                e.cursor.track = j;
            } else if e.cursor.track == j {
                e.cursor.track = i;
            }
        });
    }

    /// Changes track `i` (its name, instrument, capo...).
    pub fn with_track(&mut self, i: usize, f: impl FnOnce(&mut Track)) {
        self.edit(|e| f(&mut e.doc.tracks[i]));
    }

    /// Mute and solo don't change the song for undo's sake, nor make it
    /// worth asking to save: they're listening, not editing (a song
    /// saved for other reasons keeps them).
    pub fn toggle_mute(&mut self, i: usize) {
        if let Some(t) = self.doc.tracks.get_mut(i) {
            t.mute = !t.mute;
            self.generation += 1;
        }
    }

    pub fn toggle_solo(&mut self, i: usize) {
        if let Some(t) = self.doc.tracks.get_mut(i) {
            t.solo = !t.solo;
            self.generation += 1;
        }
    }

    /// Retunes track `i`: notes keep their strings and frets (so they
    /// sound in the new tuning), or with `keep_pitch`, are moved to keep
    /// sounding as before where the neck allows.
    pub fn set_tuning(&mut self, i: usize, strings: Vec<u8>, keep_pitch: bool) {
        if strings.is_empty() {
            return;
        }
        self.edit(|e| {
            let t = &mut e.doc.tracks[i];
            let old = t.strings.clone();
            let n = strings.len() as u8;
            if keep_pitch && !t.drums {
                let frets = t.frets as i32;
                for b in t
                    .bars
                    .iter_mut()
                    .flat_map(|b| b.voices.iter_mut().flatten())
                {
                    let keys: Vec<(u8, i32, Note)> = b
                        .notes
                        .iter()
                        .map(|nt| {
                            let open = old.get(nt.string as usize).copied().unwrap_or(40) as i32;
                            (nt.string, open + nt.fret as i32, nt.clone())
                        })
                        .collect();
                    b.notes.clear();
                    let keys_only: Vec<u8> = keys.iter().map(|k| k.1.clamp(0, 127) as u8).collect();
                    let places = place_keys(&keys_only, &strings, frets);
                    for ((_, _, mut nt), p) in keys.into_iter().zip(places) {
                        if let Some((s, f)) = p {
                            nt.string = s;
                            nt.fret = f;
                            b.notes.push(nt);
                        }
                    }
                    b.notes.sort_by_key(|n| n.string);
                }
            } else {
                for b in t
                    .bars
                    .iter_mut()
                    .flat_map(|b| b.voices.iter_mut().flatten())
                {
                    b.notes.retain(|nt| nt.string < n);
                }
            }
            t.strings = strings;
        });
    }
}

impl Editor {
    /// Adds a string above the highest (`high`) or below the lowest, a
    /// fourth away; notes keep their strings.
    pub fn add_string(&mut self, high: bool) {
        let i = self.cursor.track;
        if self.doc.tracks[i].drums || self.doc.tracks[i].strings.len() >= 10 {
            return;
        }
        let old = self.doc.tracks[i].strings.clone();
        self.edit(|e| {
            let t = &mut e.doc.tracks[i];
            if high {
                t.strings.push(old.last().map_or(64, |&k| (k + 5).min(100)));
            } else {
                t.strings
                    .insert(0, old.first().map_or(35, |&k| k.saturating_sub(5).max(10)));
                for b in t
                    .bars
                    .iter_mut()
                    .flat_map(|b| b.voices.iter_mut().flatten())
                {
                    for n in &mut b.notes {
                        n.string += 1;
                    }
                }
                e.cursor.string += 1;
            }
        });
    }

    /// Takes off the highest string (`high`) or the lowest, and its notes.
    pub fn remove_string(&mut self, high: bool) {
        let i = self.cursor.track;
        if self.doc.tracks[i].drums || self.doc.tracks[i].strings.len() <= 1 {
            return;
        }
        self.edit(|e| {
            let t = &mut e.doc.tracks[i];
            if high {
                t.strings.pop();
                let n = t.strings.len() as u8;
                for b in t
                    .bars
                    .iter_mut()
                    .flat_map(|b| b.voices.iter_mut().flatten())
                {
                    b.notes.retain(|x| x.string < n);
                }
            } else {
                t.strings.remove(0);
                for b in t
                    .bars
                    .iter_mut()
                    .flat_map(|b| b.voices.iter_mut().flatten())
                {
                    b.notes.retain(|x| x.string > 0);
                    for x in &mut b.notes {
                        x.string -= 1;
                    }
                }
                e.cursor.string = e.cursor.string.saturating_sub(1);
            }
        });
    }

    /// Tunes string `s` of the cursor's track `semitones` up or down (its
    /// notes keep their frets).
    pub fn tune_string(&mut self, s: usize, semitones: i32) {
        let i = self.cursor.track;
        let mut strings = self.doc.tracks[i].strings.clone();
        if let Some(k) = strings.get_mut(s) {
            *k = (*k as i32 + semitones).clamp(10, 100) as u8;
            self.set_tuning(i, strings, false);
        }
    }

    /// Sets a field of the song's details (no undo step).
    pub fn set_info(&mut self, field: &str, value: &str) {
        let i = &mut self.doc.info;
        let slot = match field {
            "title" => &mut i.title,
            "subtitle" => &mut i.subtitle,
            "artist" => &mut i.artist,
            "album" => &mut i.album,
            "music" => &mut i.music,
            "words" => &mut i.words,
            "tab-by" => &mut i.tab_by,
            "copyright" => &mut i.copyright,
            _ => return,
        };
        if slot != value {
            *slot = value.to_string();
            self.dirty = true;
            self.generation += 1;
        }
    }
}

/// Keys of a chord placed on strings: each on its own string, as low on
/// the neck as it goes.
fn place_keys(keys: &[u8], strings: &[u8], frets: i32) -> Vec<Option<(u8, u8)>> {
    let mut order: Vec<usize> = (0..keys.len()).collect();
    order.sort_by_key(|&i| keys[i]);
    let mut used = vec![false; strings.len()];
    let mut out = vec![None; keys.len()];
    for i in order {
        let k = keys[i] as i32;
        let best = (0..strings.len())
            .filter(|&s| !used[s])
            .filter_map(|s| {
                let f = k - strings[s] as i32;
                (0..=frets).contains(&f).then_some((s, f))
            })
            .min_by_key(|&(s, f)| (f, std::cmp::Reverse(s)));
        if let Some((s, f)) = best {
            used[s] = true;
            out[i] = Some((s as u8, f as u8));
        }
    }
    out
}

fn toggle_bend(cur: &Option<Bend>, b: Bend) -> Option<Bend> {
    if cur.as_ref() == Some(&b) {
        None
    } else {
        Some(b)
    }
}

/// The effects the editor toggles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    Tie,
    Hammer,
    Slide,
    ShiftSlide,
    SlideInBelow,
    SlideInAbove,
    SlideOutDown,
    SlideOutUp,
    Bend,
    BendHalf,
    BendRelease,
    PreBend,
    Vibrato,
    PalmMute,
    LetRing,
    Dead,
    Ghost,
    Accent,
    HeavyAccent,
    Staccato,
    Harmonic,
    ArtificialHarmonic,
    PinchHarmonic,
    TappedHarmonic,
    Tremolo,
    Trill,
    Grace,
    StrokeDown,
    StrokeUp,
    PickDown,
    PickUp,
    Tap,
    Slap,
    Pop,
    FadeIn,
    Dip,
}

impl Effect {
    pub const ALL: [Effect; 36] = [
        Effect::Tie,
        Effect::Hammer,
        Effect::Slide,
        Effect::ShiftSlide,
        Effect::SlideInBelow,
        Effect::SlideInAbove,
        Effect::SlideOutDown,
        Effect::SlideOutUp,
        Effect::Bend,
        Effect::BendHalf,
        Effect::BendRelease,
        Effect::PreBend,
        Effect::Vibrato,
        Effect::PalmMute,
        Effect::LetRing,
        Effect::Dead,
        Effect::Ghost,
        Effect::Accent,
        Effect::HeavyAccent,
        Effect::Staccato,
        Effect::Harmonic,
        Effect::ArtificialHarmonic,
        Effect::PinchHarmonic,
        Effect::TappedHarmonic,
        Effect::Tremolo,
        Effect::Trill,
        Effect::Grace,
        Effect::StrokeDown,
        Effect::StrokeUp,
        Effect::PickDown,
        Effect::PickUp,
        Effect::Tap,
        Effect::Slap,
        Effect::Pop,
        Effect::FadeIn,
        Effect::Dip,
    ];

    /// A stable name (for the interfaces).
    pub fn id(self) -> &'static str {
        match self {
            Effect::Tie => "tie",
            Effect::Hammer => "hammer",
            Effect::Slide => "slide",
            Effect::ShiftSlide => "shift-slide",
            Effect::SlideInBelow => "slide-in-below",
            Effect::SlideInAbove => "slide-in-above",
            Effect::SlideOutDown => "slide-out-down",
            Effect::SlideOutUp => "slide-out-up",
            Effect::Bend => "bend",
            Effect::BendHalf => "bend-half",
            Effect::BendRelease => "bend-release",
            Effect::PreBend => "pre-bend",
            Effect::Vibrato => "vibrato",
            Effect::PalmMute => "palm-mute",
            Effect::LetRing => "let-ring",
            Effect::Dead => "dead",
            Effect::Ghost => "ghost",
            Effect::Accent => "accent",
            Effect::HeavyAccent => "heavy-accent",
            Effect::Staccato => "staccato",
            Effect::Harmonic => "harmonic",
            Effect::ArtificialHarmonic => "artificial-harmonic",
            Effect::PinchHarmonic => "pinch-harmonic",
            Effect::TappedHarmonic => "tapped-harmonic",
            Effect::Tremolo => "tremolo",
            Effect::Trill => "trill",
            Effect::Grace => "grace",
            Effect::StrokeDown => "stroke-down",
            Effect::StrokeUp => "stroke-up",
            Effect::PickDown => "pick-down",
            Effect::PickUp => "pick-up",
            Effect::Tap => "tap",
            Effect::Slap => "slap",
            Effect::Pop => "pop",
            Effect::FadeIn => "fade-in",
            Effect::Dip => "dip",
        }
    }

    pub fn from_id(id: &str) -> Option<Effect> {
        Effect::ALL.iter().copied().find(|e| e.id() == id)
    }

    /// Its name for buttons, and its key (if it has one).
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Effect::Tie => ("Tie", "L"),
            Effect::Hammer => ("Hammer-on / pull-off", "H"),
            Effect::Slide => ("Legato slide", "S"),
            Effect::ShiftSlide => ("Shift slide", ""),
            Effect::SlideInBelow => ("Slide in from below", ""),
            Effect::SlideInAbove => ("Slide in from above", ""),
            Effect::SlideOutDown => ("Slide out downwards", ""),
            Effect::SlideOutUp => ("Slide out upwards", ""),
            Effect::Bend => ("Bend (full)", "B"),
            Effect::BendHalf => ("Bend (half)", ""),
            Effect::BendRelease => ("Bend and release", ""),
            Effect::PreBend => ("Pre-bend and release", ""),
            Effect::Vibrato => ("Vibrato", "V"),
            Effect::PalmMute => ("Palm mute", "P"),
            Effect::LetRing => ("Let ring", "I"),
            Effect::Dead => ("Dead note", "X"),
            Effect::Ghost => ("Ghost note", "G"),
            Effect::Accent => ("Accent", "A"),
            Effect::HeavyAccent => ("Heavy accent", ""),
            Effect::Staccato => ("Staccato", ""),
            Effect::Harmonic => ("Natural harmonic", "N"),
            Effect::ArtificialHarmonic => ("Artificial harmonic", ""),
            Effect::PinchHarmonic => ("Pinch harmonic", ""),
            Effect::TappedHarmonic => ("Tapped harmonic", ""),
            Effect::Tremolo => ("Tremolo picking", ""),
            Effect::Trill => ("Trill", ""),
            Effect::Grace => ("Grace note", ""),
            Effect::StrokeDown => ("Strum down", ""),
            Effect::StrokeUp => ("Strum up", ""),
            Effect::PickDown => ("Downstroke", ""),
            Effect::PickUp => ("Upstroke", ""),
            Effect::Tap => ("Tap", ""),
            Effect::Slap => ("Slap", ""),
            Effect::Pop => ("Pop", ""),
            Effect::FadeIn => ("Fade in", ""),
            Effect::Dip => ("Whammy dip", ""),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_notes_and_moves() {
        let mut e = Editor::default();
        e.cursor.string = 5;
        e.set_duration(8);
        e.digit(1);
        e.digit(2);
        assert_eq!(e.note().unwrap().fret, 12);
        assert_eq!(e.beat().unwrap().dur, Duration::new(8));
        // The bar was filled out with rests after the eighth.
        let ticks: u32 = e.voice().iter().map(|b| b.dur.ticks()).sum();
        assert_eq!(ticks, e.doc.measures[0].ticks());
        e.right();
        e.digit(5);
        assert_eq!(e.cursor.beat, 1);
        assert_eq!(e.note().unwrap().fret, 5);
        e.undo();
        assert!(e.note().is_none());
        e.redo();
        assert_eq!(e.note().unwrap().fret, 5);
        assert!(e.dirty);
    }

    #[test]
    fn notes_on_rests_take_the_chosen_value() {
        let mut e = Editor::default();
        e.digit(3);
        assert_eq!(e.beat().unwrap().dur, Duration::new(4));
        // The rest of the bar: a dotted half rest.
        assert_eq!(e.voice().len(), 2);
    }

    #[test]
    fn effects_toggle() {
        let mut e = Editor::default();
        e.digit(3);
        e.toggle(Effect::Hammer);
        assert!(e.is_on(Effect::Hammer));
        e.toggle(Effect::Bend);
        assert!(e.is_on(Effect::Bend));
        e.toggle(Effect::Bend);
        assert!(!e.is_on(Effect::Bend));
        e.toggle(Effect::PalmMute);
        assert!(e.note().unwrap().fx.palm_mute);
    }

    #[test]
    fn bars_and_clipboard() {
        let mut e = Editor::default();
        e.digit(7);
        e.copy();
        e.go(3, 0, 0, 0);
        e.paste();
        assert_eq!(e.doc.tracks[0].bars[3], e.doc.tracks[0].bars[0]);
        let n = e.doc.measures.len();
        e.insert_bar();
        assert_eq!(e.doc.measures.len(), n + 1);
        e.selection = Some((0, 1));
        e.delete_bars();
        assert_eq!(e.doc.measures.len(), n - 1);
        e.set_signature((3, 4));
        assert_eq!(e.doc.measures[0].sig, (3, 4));
        assert_eq!(
            e.doc.tracks[0].bars[0].voice_ticks(0),
            e.doc.measures[0].ticks()
        );
    }

    #[test]
    fn moving_right_adds_beats_and_bars() {
        let mut e = Editor::default();
        e.set_duration(2);
        e.digit(0);
        e.right();
        assert_eq!(e.cursor.beat, 1);
        e.right();
        assert_eq!((e.cursor.measure, e.cursor.beat), (1, 0));
        e.end();
        let n = e.doc.measures.len();
        e.right();
        assert_eq!(e.doc.measures.len(), n + 1);
        assert_eq!(e.cursor.measure, n);
    }

    #[test]
    fn retunes_keeping_pitch() {
        let mut e = Editor::default();
        e.digit(5); // low E string, fret 5: A
        e.set_tuning(0, vec![38, 45, 50, 55, 59, 64], true);
        let n = e.doc.tracks[0].bars[0].voices[0][0].notes[0].clone();
        assert_eq!(e.doc.tracks[0].key_of(&n), 45);
    }
}
