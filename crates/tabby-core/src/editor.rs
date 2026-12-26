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

/// Bars copied, with what matters of the track they came from.
#[derive(Clone, Debug)]
pub struct Clip {
    pub bars: Vec<Bar>,
    pub heads: Vec<MeasureHead>,
    pub drums: bool,
    pub strings: Vec<u8>,
}

#[derive(Clone, Debug)]
struct Snapshot {
    doc: Document,
    cursor: Cursor,
    picked: Vec<NoteRef>,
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
            picked: self.picked.clone(),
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
        self.last_digit = None;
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
            let was = self.back_to(s);
            self.redo.push(was);
        }
    }

    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            let was = self.back_to(s);
            self.undo.push(was);
        }
    }

    /// Goes to a document kept for undo or redo, giving the one there was.
    /// What isn't an undo step stays as it is: the song's details, and the
    /// tracks muted and soloed.
    fn back_to(&mut self, s: Snapshot) -> Snapshot {
        let was = Snapshot {
            doc: std::mem::replace(&mut self.doc, s.doc),
            cursor: std::mem::replace(&mut self.cursor, s.cursor),
            picked: std::mem::replace(&mut self.picked, s.picked),
        };
        self.doc.info = was.doc.info.clone();
        let old = &was.doc.tracks;
        let same_count = old.len() == self.doc.tracks.len();
        for (i, t) in self.doc.tracks.iter_mut().enumerate() {
            let here = old.get(i);
            let from = here
                .filter(|o| o.name == t.name)
                .or_else(|| old.iter().find(|o| o.name == t.name))
                .or(here.filter(|_| same_count));
            if let Some(o) = from {
                (t.mute, t.solo) = (o.mute, o.solo);
            }
        }
        self.last_digit = None;
        self.changed();
        was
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
        // (Full too with less left than any note value.)
        let have = self.track().bars[c.measure].voice_ticks(c.voice);
        let left = self.doc.measures[c.measure].ticks().saturating_sub(have);
        let full = Duration::fill(left).is_empty();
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
                n.set_fret(fret);
                n.tie = false;
                n.fx.dead = false;
            }
            None => {
                b.notes.push(Note::new(s, fret));
                b.notes.sort_by_key(|n| n.string);
            }
        }
        // (The first note of a second voice: rests after it.)
        let c = self.cursor;
        let bar = &self.doc.tracks[c.track].bars[c.measure];
        if bar.voice_ticks(c.voice) < self.doc.measures[c.measure].ticks() {
            self.fit();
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
            e.picked.clear();
        });
    }

    /// Adds a rest of the current value before the cursor's beat.
    pub fn insert_beat(&mut self) {
        let d = self.duration;
        self.edit(|e| {
            let i = e.cursor.beat.min(e.voice().len());
            e.voice_mut().insert(i, Beat::rest(d));
            e.fit();
            e.picked.clear();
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

    /// Gives the cursor's beat (and new beats) this many dots.
    pub fn set_dots(&mut self, dots: u8) {
        let cur = self.beat().map_or(self.duration, |b| b.dur);
        self.duration = cur.dotted(dots.min(2));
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

    /// Changes the cursor's beat.
    pub fn with_beat(&mut self, f: impl FnOnce(&mut Beat)) {
        if self.beat().is_none() {
            return;
        }
        self.edit(|e| f(e.beat_mut()));
    }

    /// The notes an effect goes on: those picked out, else the cursor's
    /// (palm muting and letting ring: its whole beat's).
    fn effect_notes(&self, fx: Effect) -> Vec<NoteRef> {
        let picks = self.picks();
        if !picks.is_empty() {
            return picks;
        }
        if !matches!(fx, Effect::PalmMute | Effect::LetRing) {
            return self.cursor_note().into_iter().collect();
        }
        let c = self.cursor;
        self.beat()
            .into_iter()
            .flat_map(|b| &b.notes)
            .map(|n| NoteRef {
                measure: c.measure,
                voice: c.voice,
                beat: c.beat,
                string: n.string,
            })
            .collect()
    }

    /// The beats an effect (or a dynamic) goes on, by a note reference
    /// each: those of the notes picked out, else the cursor's.
    fn effect_beats(&self) -> Vec<NoteRef> {
        let mut beats = self.picks();
        beats.sort();
        beats.dedup_by_key(|r| (r.measure, r.voice, r.beat));
        if beats.is_empty() && self.beat().is_some() {
            let c = self.cursor;
            beats.push(NoteRef {
                measure: c.measure,
                voice: c.voice,
                beat: c.beat,
                string: c.string,
            });
        }
        beats
    }

    fn beat_at(&self, r: &NoteRef) -> Option<&Beat> {
        let bar = self.track().bars.get(r.measure)?;
        bar.voices.get(r.voice)?.get(r.beat)
    }

    fn beat_at_mut(&mut self, r: &NoteRef) -> Option<&mut Beat> {
        let bar = self.doc.tracks[self.cursor.track].bars.get_mut(r.measure)?;
        bar.voices.get_mut(r.voice)?.get_mut(r.beat)
    }

    /// Puts an effect on the note (or beat) under the cursor or the notes
    /// picked out, or takes it off (if all of them have it).
    pub fn toggle(&mut self, fx: Effect) {
        let on = !self.is_on(fx);
        self.set_effects(&[(fx, on)]);
    }

    /// Of these effects, which exclude each other, only `which` on.
    pub fn choose_effect(&mut self, all: &[Effect], which: Option<Effect>) {
        let mut set: Vec<(Effect, bool)> = all
            .iter()
            .filter(|&&fx| Some(fx) != which)
            .map(|&fx| (fx, false))
            .collect();
        set.extend(which.map(|fx| (fx, true)));
        self.set_effects(&set);
    }

    /// Puts effects on and takes others off, in one undo step (none if
    /// they are like that already).
    fn set_effects(&mut self, set: &[(Effect, bool)]) {
        let mut notes: Vec<(NoteRef, Effect, bool)> = Vec::new();
        let mut beats: Vec<(NoteRef, Effect, bool)> = Vec::new();
        for &(fx, on) in set {
            if fx.of_beat() {
                beats.extend(self.effect_beats().into_iter().map(|r| (r, fx, on)));
            } else {
                notes.extend(self.effect_notes(fx).into_iter().map(|r| (r, fx, on)));
            }
        }
        notes.retain(|(r, fx, on)| self.note_at(r).is_some_and(|n| fx.on_note(n) != *on));
        beats.retain(|(r, fx, on)| self.beat_at(r).is_some_and(|b| fx.on_beat(b) != *on));
        if notes.is_empty() && beats.is_empty() {
            return;
        }
        self.edit(|e| {
            let t = e.cursor.track;
            for (r, fx, on) in notes {
                if let Some(n) = e.note_at_mut(t, &r) {
                    fx.set_note(n, on);
                }
            }
            for (r, fx, on) in beats {
                if let Some(b) = e.beat_at_mut(&r) {
                    fx.set_beat(b, on);
                }
            }
        });
    }

    /// Whether an effect is on for the cursor's note (or beat), or all of
    /// the notes picked out.
    pub fn is_on(&self, fx: Effect) -> bool {
        let all = |on: Vec<bool>| !on.is_empty() && on.into_iter().all(|x| x);
        if fx.of_beat() {
            let beats = self.effect_beats();
            all(beats
                .iter()
                .filter_map(|r| self.beat_at(r))
                .map(|b| fx.on_beat(b))
                .collect())
        } else {
            // (The cursor's note says it for its beat.)
            let refs = match self.cursor_note().filter(|_| self.picks().is_empty()) {
                Some(c) => vec![c],
                None => self.effect_notes(fx),
            };
            all(refs
                .iter()
                .filter_map(|r| self.note_at(r))
                .map(|n| fx.on_note(n))
                .collect())
        }
    }

    /// Sets the loudness of the notes picked out, or of the cursor's
    /// beat's.
    pub fn set_velocity(&mut self, v: u8) {
        let picks = self.picks();
        if picks.is_empty() {
            if self.beat().is_some_and(|b| !b.is_rest()) {
                self.with_beat(|b| {
                    for n in &mut b.notes {
                        n.velocity = v;
                    }
                });
            }
            return;
        }
        self.edit(|e| {
            let t = e.cursor.track;
            for r in &picks {
                if let Some(n) = e.note_at_mut(t, r) {
                    n.velocity = v;
                }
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
                n.set_fret(fret as u8);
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
                n.set_fret(fret as u8);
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
    /// cursor's note by `semitones`, keeping each note on its string where
    /// it can and moving it to the nearest free one that reaches it where
    /// it can't. False (and nothing changed) if one of them fits nowhere.
    pub fn transpose(&mut self, semitones: i32) -> bool {
        let t = self.track();
        if t.drums || semitones == 0 {
            return true;
        }
        let mut refs = self.picks();
        let picking = !refs.is_empty();
        if refs.is_empty() && self.selection.is_some() {
            let (a, b) = self.selected();
            for (m, bar) in t.bars.iter().enumerate().take(b + 1).skip(a) {
                for (v, voice) in bar.voices.iter().enumerate() {
                    for (k, beat) in voice.iter().enumerate() {
                        refs.extend(beat.notes.iter().map(|n| NoteRef {
                            measure: m,
                            voice: v,
                            beat: k,
                            string: n.string,
                        }));
                    }
                }
            }
        } else if refs.is_empty() {
            refs.extend(self.cursor_note());
        }
        if refs.is_empty() {
            return true;
        }
        // The ones that move first make room for the others.
        refs.sort();
        if semitones > 0 {
            refs.reverse();
        }
        let frets = t.frets as i32;
        let mut beats: Vec<(NoteRef, Beat)> = Vec::new();
        let mut moved = Vec::with_capacity(refs.len());
        for r in &refs {
            let at = |x: &NoteRef| (x.measure, x.voice, x.beat);
            if beats.last().is_none_or(|(x, _)| at(x) != at(r)) {
                let Some(b) = self.beat_at(r) else { continue };
                beats.push((*r, b.clone()));
            }
            let Some((_, beat)) = beats.last_mut() else {
                continue;
            };
            let Some(old) = beat.note_on(r.string) else {
                continue;
            };
            let fits = |f: i32| (0..=frets).contains(&f);
            let fret = old.fret as i32 + semitones;
            let to = if fits(fret) {
                Some((r.string, fret))
            } else if old.fx.dead {
                // It has no pitch to change.
                Some((r.string, old.fret as i32))
            } else {
                let key = fret + t.strings[r.string as usize] as i32;
                (0..t.strings.len() as u8)
                    .filter(|&s| beat.note_on(s).is_none())
                    .map(|s| (s, key - t.strings[s as usize] as i32))
                    .filter(|&(_, f)| fits(f))
                    .min_by_key(|&(s, _)| s.abs_diff(r.string))
            };
            let Some((string, fret)) = to else {
                return false;
            };
            if let Some(n) = beat.note_on_mut(r.string) {
                n.string = string;
                n.set_fret(fret as u8);
            }
            moved.push(NoteRef { string, ..*r });
        }
        let cursor = self.cursor_note();
        self.edit(|e| {
            for (r, mut beat) in beats {
                beat.notes.sort_by_key(|n| n.string);
                if let Some(b) = e.beat_at_mut(&r) {
                    *b = beat;
                }
            }
            for (from, to) in refs.iter().zip(&moved) {
                if Some(*from) == cursor {
                    e.cursor.string = to.string;
                }
            }
            if picking {
                moved.sort();
                e.picked = moved;
            }
        });
        true
    }

    // ----------------------------------------------------------- bars

    pub fn insert_bar(&mut self) {
        self.edit(|e| {
            let m = e.cursor.measure;
            e.add_measure(m);
        });
    }

    /// Puts an empty bar in at `m` with the cursor on it; the bars
    /// selected stay the ones they were.
    fn add_measure(&mut self, m: usize) {
        self.doc.insert_measure(m);
        self.cursor.measure = m;
        self.cursor.beat = 0;
        self.picked.clear();
        let after = |x: usize| if x >= m { x + 1 } else { x };
        self.selection = self.selection.map(|(a, b)| (after(a), after(b)));
    }

    pub fn append_bar(&mut self) {
        self.edit(|e| {
            let m = e.cursor.measure + 1;
            e.add_measure(m);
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
            e.picked.clear();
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
            drums: self.track().drums,
            strings: self.track().strings.clone(),
        });
    }

    pub fn cut(&mut self) {
        self.copy();
        self.clear_bars();
    }

    /// Pastes copied bars over the bars from the cursor's on (adding bars
    /// at the end as needed), each filled out or cut to its new bar's
    /// length. Notes keep their strings: those tuned the same, on an
    /// instrument with more or fewer (a seven-string's lower six). The
    /// error says why they can't be pasted here.
    pub fn paste(&mut self) -> Result<(), String> {
        let Some(clip) = self.clip.clone() else {
            return Ok(());
        };
        let track = self.track();
        if clip.drums != track.drums {
            return Err(if clip.drums {
                "Those are bars of drums: paste them into a drum track".into()
            } else {
                "Those aren't bars of drums: paste them into another track".into()
            });
        }
        // How many strings up the clip's lowest is.
        let place = |long: &[u8], short: &[u8]| {
            let mut all = long.windows(short.len().max(1));
            all.position(|w| w == short).map(|i| i as i32)
        };
        let up = if clip.drums {
            0
        } else {
            place(&track.strings, &clip.strings)
                .or_else(|| place(&clip.strings, &track.strings).map(|i| -i))
                .unwrap_or(0)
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
                let track = &mut e.doc.tracks[t];
                let n_strings = track.strings.len() as i32;
                let mut bar = bar.clone();
                for b in bar.voices.iter_mut().flatten() {
                    b.notes
                        .retain(|n| (0..n_strings).contains(&(n.string as i32 + up)));
                    for n in &mut b.notes {
                        n.string = (n.string as i32 + up) as u8;
                        if !track.drums {
                            // (A longer neck's notes are kept.)
                            track.frets = track.frets.max(n.fret);
                        }
                    }
                }
                track.bars[m] = bar;
            }
            e.doc.normalize();
            e.picked.clear();
            e.cursor.beat = 0;
            e.selection = Some((start, start + clip.bars.len() - 1));
        });
        Ok(())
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

    /// The tempo written at bar `m` (the song's, at the first), to two
    /// places; None if it goes on as before.
    pub fn tempo_text(&self, m: usize) -> Option<String> {
        let t = match m {
            0 => Some(self.doc.tempo),
            m => self.doc.measures.get(m).and_then(|h| h.tempo),
        };
        t.map(|t| format!("{}", (t * 100.0).round() / 100.0))
    }

    /// The tempo typed for the cursor's bar (or the first selected):
    /// nothing for none there. The error says what's wrong with it.
    pub fn type_tempo(&mut self, text: &str) -> Result<(), String> {
        let t = text
            .trim()
            .trim_start_matches('♩')
            .trim_start()
            .trim_start_matches('=')
            .trim();
        if t.is_empty() {
            self.set_tempo(None);
            return Ok(());
        }
        // As it was: there may be more to it than is shown.
        if self.tempo_text(self.selected().0).as_deref() == Some(t) {
            return Ok(());
        }
        match t.replace(',', ".").parse::<f64>() {
            Ok(b) if b.is_finite() && b > 0.0 => {
                self.set_tempo(Some(b));
                Ok(())
            }
            _ => Err("A tempo is a number of beats a minute".into()),
        }
    }

    /// A tempo change at the cursor's bar, or the first selected (None:
    /// none there).
    pub fn set_tempo(&mut self, bpm: Option<f64>) {
        let m = self.selected().0;
        let bpm = bpm.filter(|b| b.is_finite()).map(|b| b.clamp(10.0, 400.0));
        let now = match m {
            0 => Some(self.doc.tempo),
            m => self.doc.measures[m].tempo,
        };
        if bpm == now || (m == 0 && bpm.is_none()) {
            return;
        }
        self.edit(|e| match (m, bpm) {
            (0, Some(b)) => e.doc.tempo = b,
            _ => e.doc.measures[m].tempo = bpm,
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
            e.picked.clear();
            e.cursor.track = i;
            e.cursor.beat = 0;
            e.selection = None;
        });
    }

    pub fn remove_track(&mut self, i: usize) {
        if self.doc.tracks.len() <= 1 || i >= self.doc.tracks.len() {
            return;
        }
        self.edit(|e| {
            if i == e.cursor.track {
                e.picked.clear();
                e.selection = None;
            }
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
                    .flat_map(|b| b.voices.iter_mut())
                    .flatten()
                {
                    let notes = std::mem::take(&mut b.notes);
                    let open = |nt: &Note| old.get(nt.string as usize).copied().unwrap_or(40);
                    let keys: Vec<(u8, u8)> =
                        notes.iter().map(|nt| (nt.string, open(nt))).collect();
                    let pitches: Vec<i32> = notes
                        .iter()
                        .map(|nt| open(nt) as i32 + nt.fret as i32)
                        .collect();
                    let places = place_notes(&keys, &pitches, &strings, frets);
                    for (mut nt, p) in notes.into_iter().zip(places) {
                        if let Some((s, f)) = p {
                            nt.string = s;
                            nt.set_fret(f);
                            b.notes.push(nt);
                        }
                    }
                    b.notes.sort_by_key(|n| n.string);
                }
                e.picked.clear();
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
                for r in &mut e.picked {
                    r.string += 1;
                }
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
                e.picked.retain(|r| r.string > 0);
                for r in &mut e.picked {
                    r.string -= 1;
                }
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

/// A chord's notes placed on newly tuned strings: each on its own. Those
/// whose string is still there (tuned as it was, else the same one
/// counting from the lowest) stay on it, and the others go as low on the
/// neck as they can. `from` is each note's string and its old tuning.
fn place_notes(
    from: &[(u8, u8)],
    pitches: &[i32],
    strings: &[u8],
    frets: i32,
) -> Vec<Option<(u8, u8)>> {
    let mut order: Vec<usize> = (0..pitches.len()).collect();
    order.sort_by_key(|&i| pitches[i]);
    let mut used = vec![false; strings.len()];
    let mut out = vec![None; pitches.len()];
    let at = |i: usize, s: usize| {
        let f = pitches[i] - strings[s] as i32;
        (0..=frets).contains(&f).then_some((s as u8, f as u8))
    };
    for stay in [true, false] {
        for &i in &order {
            if out[i].is_some() {
                continue;
            }
            let free = |s: &usize| *s < strings.len() && !used[*s];
            let (string, open) = (from[i].0 as usize, from[i].1);
            let best = if stay {
                let same = (0..strings.len())
                    .filter(|&s| strings[s] == open)
                    .min_by_key(|s| s.abs_diff(string));
                Some(same.unwrap_or(string))
                    .filter(free)
                    .and_then(|s| at(i, s))
            } else {
                (0..strings.len())
                    .filter(free)
                    .filter_map(|s| at(i, s))
                    .min_by_key(|&(s, f)| (f, std::cmp::Reverse(s)))
            };
            if let Some((s, _)) = best {
                used[s as usize] = true;
                out[i] = best;
            }
        }
    }
    out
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

    /// Done to the whole beat (else to a note).
    pub fn of_beat(self) -> bool {
        matches!(
            self,
            Effect::StrokeDown
                | Effect::StrokeUp
                | Effect::PickDown
                | Effect::PickUp
                | Effect::Tap
                | Effect::Slap
                | Effect::Pop
                | Effect::FadeIn
                | Effect::Dip
        )
    }

    fn slide(self) -> Option<Slide> {
        Some(match self {
            Effect::Slide => Slide::Legato,
            Effect::ShiftSlide => Slide::Shift,
            Effect::SlideInBelow => Slide::InBelow,
            Effect::SlideInAbove => Slide::InAbove,
            Effect::SlideOutDown => Slide::OutDown,
            Effect::SlideOutUp => Slide::OutUp,
            _ => return None,
        })
    }

    fn bend(self) -> Option<Bend> {
        Some(match self {
            Effect::Bend => Bend::up(100),
            Effect::BendHalf => Bend::up(50),
            Effect::BendRelease => Bend::up_release(100),
            Effect::PreBend => Bend::release(100),
            _ => return None,
        })
    }

    fn harmonic(self) -> Option<Harmonic> {
        Some(match self {
            Effect::Harmonic => Harmonic::Natural,
            Effect::ArtificialHarmonic => Harmonic::Artificial,
            Effect::PinchHarmonic => Harmonic::Pinch,
            Effect::TappedHarmonic => Harmonic::Tapped,
            _ => return None,
        })
    }

    /// Whether a note has it.
    fn on_note(self, n: &Note) -> bool {
        if let Some(s) = self.slide() {
            return n.fx.slide == s;
        }
        if let Some(b) = self.bend() {
            return n.fx.bend.as_ref() == Some(&b);
        }
        if let Some(h) = self.harmonic() {
            return n.fx.harmonic == h;
        }
        match self {
            Effect::Tie => n.tie,
            Effect::Hammer => n.fx.hammer,
            Effect::Vibrato => n.fx.vibrato,
            Effect::PalmMute => n.fx.palm_mute,
            Effect::LetRing => n.fx.let_ring,
            Effect::Dead => n.fx.dead,
            Effect::Ghost => n.fx.ghost,
            Effect::Accent => n.fx.accent,
            Effect::HeavyAccent => n.fx.heavy_accent,
            Effect::Staccato => n.fx.staccato,
            Effect::Tremolo => n.fx.tremolo.is_some(),
            Effect::Trill => n.fx.trill.is_some(),
            Effect::Grace => n.fx.grace.is_some(),
            _ => false,
        }
    }

    /// Puts it on a note, or takes it off.
    fn set_note(self, n: &mut Note, on: bool) {
        if let Some(s) = self.slide() {
            n.fx.slide = if on { s } else { Slide::None };
        } else if let Some(b) = self.bend() {
            n.fx.bend = on.then_some(b);
        } else if let Some(h) = self.harmonic() {
            n.fx.harmonic = if on { h } else { Harmonic::None };
        }
        match self {
            Effect::Tie => n.tie = on,
            Effect::Hammer => n.fx.hammer = on,
            Effect::Vibrato => n.fx.vibrato = on,
            Effect::PalmMute => n.fx.palm_mute = on,
            Effect::LetRing => n.fx.let_ring = on,
            Effect::Dead => n.fx.dead = on,
            Effect::Ghost => n.fx.ghost = on,
            Effect::Accent => n.fx.accent = on,
            Effect::HeavyAccent => n.fx.heavy_accent = on,
            Effect::Staccato => n.fx.staccato = on,
            Effect::Tremolo => n.fx.tremolo = on.then_some(16),
            Effect::Trill => n.fx.trill = on.then_some((n.fret.saturating_add(2), 16)),
            Effect::Grace => {
                n.fx.grace = on.then_some(Grace {
                    fret: n.fret.saturating_sub(2),
                    base: 32,
                    dead: false,
                    on_beat: false,
                    transition: 3,
                })
            }
            _ => {}
        }
    }

    /// Whether a beat has it.
    fn on_beat(self, b: &Beat) -> bool {
        match self {
            Effect::StrokeDown => b.fx.stroke == Stroke::Down,
            Effect::StrokeUp => b.fx.stroke == Stroke::Up,
            Effect::PickDown => b.fx.pick == 1,
            Effect::PickUp => b.fx.pick == 2,
            Effect::Tap => b.fx.technique == Technique::Tap,
            Effect::Slap => b.fx.technique == Technique::Slap,
            Effect::Pop => b.fx.technique == Technique::Pop,
            Effect::FadeIn => b.fx.fade_in,
            Effect::Dip => b.fx.tremolo_bar.is_some(),
            _ => false,
        }
    }

    /// Puts it on a beat, or takes it off.
    fn set_beat(self, b: &mut Beat, on: bool) {
        let stroke = |s| if on { s } else { Stroke::None };
        let technique = |t| if on { t } else { Technique::None };
        match self {
            Effect::StrokeDown => b.fx.stroke = stroke(Stroke::Down),
            Effect::StrokeUp => b.fx.stroke = stroke(Stroke::Up),
            Effect::PickDown => b.fx.pick = if on { 1 } else { 0 },
            Effect::PickUp => b.fx.pick = if on { 2 } else { 0 },
            Effect::Tap => b.fx.technique = technique(Technique::Tap),
            Effect::Slap => b.fx.technique = technique(Technique::Slap),
            Effect::Pop => b.fx.technique = technique(Technique::Pop),
            Effect::FadeIn => b.fx.fade_in = on,
            Effect::Dip => {
                b.fx.tremolo_bar = on.then(|| Bend {
                    points: vec![(0, 0), (30, -100), (60, 0)],
                })
            }
            _ => {}
        }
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
        e.paste().unwrap();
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

    fn at(measure: usize, beat: usize, string: u8) -> NoteRef {
        NoteRef {
            measure,
            voice: 0,
            beat,
            string,
        }
    }

    fn frets(e: &Editor, m: usize) -> Vec<Vec<(u8, u8)>> {
        e.doc.tracks[e.cursor.track].bars[m].voices[0]
            .iter()
            .map(|b| b.notes.iter().map(|n| (n.string, n.fret)).collect())
            .collect()
    }

    #[test]
    fn undo_leaves_details_and_mutes() {
        let mut e = Editor::default();
        e.add_track(Track::bass("Bass"));
        e.digit(3);
        e.set_info("title", "Song");
        e.toggle_mute(0);
        e.toggle_solo(1);
        e.undo();
        assert!(e.note().is_none());
        assert_eq!(e.doc.info.title, "Song");
        assert!(e.doc.tracks[0].mute && e.doc.tracks[1].solo);
        e.undo();
        assert_eq!(e.doc.tracks.len(), 1);
        assert!(e.doc.tracks[0].mute);
        e.redo();
        e.redo();
        assert_eq!(e.note().unwrap().fret, 3);
        assert_eq!(e.doc.info.title, "Song");
        assert!(e.doc.tracks[0].mute);
    }

    #[test]
    fn a_second_digit_only_follows_the_first() {
        let mut e = Editor::default();
        e.digit(1);
        e.delete_note();
        e.digit(2);
        assert_eq!(e.note().unwrap().fret, 2);
        e.undo();
        assert!(e.note().is_none());
    }

    #[test]
    fn the_second_voice_is_filled_out() {
        let mut e = Editor::default();
        e.set_voice(1);
        e.digit(3);
        let bar = &e.doc.tracks[0].bars[0];
        assert_eq!(bar.voice_ticks(1), e.doc.measures[0].ticks());
        assert_eq!(bar.voices[1][0].dur, Duration::new(4));
    }

    #[test]
    fn dots_are_set_whatever_they_were() {
        let mut e = Editor::default();
        e.digit(3);
        for n in [0, 2, 1, 1, 0] {
            e.set_dots(n);
            assert_eq!(e.beat().unwrap().dur.dots, n);
        }
    }

    #[test]
    fn effects_go_on_all_the_notes_picked() {
        let mut e = Editor::default();
        for (beat, fret) in [(0, 5), (1, 7)] {
            e.go(0, 0, beat, 2);
            e.digit(fret);
        }
        e.toggle(Effect::Vibrato);
        e.pick(vec![at(0, 0, 2), at(0, 1, 2)], false);
        // One has it: it goes on both, then off both.
        assert!(!e.is_on(Effect::Vibrato));
        let on = |e: &Editor, fx: Effect| -> Vec<bool> {
            [0, 1]
                .iter()
                .map(|&b| {
                    let b = &e.doc.tracks[0].bars[0].voices[0][b];
                    fx.on_note(&b.notes[0]) || fx.on_beat(b)
                })
                .collect()
        };
        e.toggle(Effect::Vibrato);
        assert_eq!(on(&e, Effect::Vibrato), [true, true]);
        assert!(e.is_on(Effect::Vibrato));
        e.toggle(Effect::Vibrato);
        assert_eq!(on(&e, Effect::Vibrato), [false, false]);
        for fx in [Effect::PalmMute, Effect::PickUp] {
            e.toggle(fx);
            assert_eq!(on(&e, fx), [true, true], "{fx:?}");
        }
        // One of several, in one step.
        let slides = [Effect::Slide, Effect::ShiftSlide];
        e.choose_effect(&slides, Some(Effect::Slide));
        e.choose_effect(&slides, Some(Effect::ShiftSlide));
        assert_eq!(on(&e, Effect::ShiftSlide), [true, true]);
        e.undo();
        assert_eq!(on(&e, Effect::Slide), [true, true]);
        e.choose_effect(&slides, None);
        assert_eq!(on(&e, Effect::Slide), [false, false]);
        e.set_velocity(31);
        let v = &e.doc.tracks[0].bars[0].voices[0];
        assert!(v[..2].iter().all(|b| b.notes[0].velocity == 31));
    }

    #[test]
    fn transposes_whole_or_not_at_all() {
        let mut e = Editor::default();
        // An open A and D: down a tone, the A goes to the low E string.
        for (s, f) in [(1, 0), (2, 4)] {
            e.go(0, 0, 0, s);
            e.set_fret(f);
        }
        e.toggle(Effect::Trill);
        e.pick(vec![at(0, 0, 1), at(0, 0, 2)], false);
        assert!(e.transpose(-2));
        assert_eq!(frets(&e, 0)[0], [(0, 3), (2, 2)]);
        assert_eq!(e.picks(), [at(0, 0, 0), at(0, 0, 2)]);
        // The trill goes with its note.
        assert_eq!(e.note().unwrap().fx.trill, Some((4, 16)));
        // Below the low E: nothing changes.
        assert!(!e.transpose(-4));
        assert_eq!(frets(&e, 0)[0], [(0, 3), (2, 2)]);
        // Selected bars, and the cursor's note (the cursor going with it).
        e.picked.clear();
        e.selection = Some((0, 0));
        assert!(e.transpose(2));
        assert_eq!(frets(&e, 0)[0], [(0, 5), (2, 4)]);
        e.selection = None;
        e.set_fret(0);
        assert!(e.transpose(-1));
        assert_eq!(e.cursor.string, 1);
        assert_eq!(e.note().unwrap().fret, 4);
    }

    #[test]
    fn picks_follow_the_notes() {
        let mut e = Editor::default();
        e.digit(3);
        e.go(1, 0, 0, 0);
        e.digit(5);
        e.pick(vec![at(1, 0, 0)], false);
        e.cursor.measure = 0;
        e.insert_bar();
        // Not whatever is at that place now.
        assert!(e.picks().is_empty());
        e.undo();
        assert_eq!(e.picks(), [at(1, 0, 0)]);
        // Bars selected stay the ones they were.
        e.selection = Some((1, 1));
        e.insert_bar();
        assert_eq!(e.selection, Some((2, 2)));
        assert_eq!((e.cursor.measure, e.cursor.beat), (0, 0));
        e.append_bar();
        assert_eq!(e.selection, Some((3, 3)));
    }

    #[test]
    fn pastes_what_fits() {
        let mut e = Editor::default();
        e.digit(3);
        e.copy();
        // Into bars of 3/4: filled exactly.
        e.go(2, 0, 0, 0);
        e.set_signature((3, 4));
        e.paste().unwrap();
        let bar = &e.doc.tracks[0].bars[2];
        assert_eq!(bar.voice_ticks(0), e.doc.measures[2].ticks());
        assert_eq!(bar.voices[0][0].notes[0].fret, 3);
        // On a seven-string: the strings tuned the same.
        e.add_track(Track {
            strings: vec![35, 40, 45, 50, 55, 59, 64],
            ..Track::guitar("7")
        });
        e.go(0, 0, 0, 0);
        e.paste().unwrap();
        assert_eq!(frets(&e, 0)[0], [(1, 3)]);
        // Not among the drums.
        e.add_track(Track::drums("Drums"));
        let before = e.generation;
        assert!(e.paste().is_err());
        assert_eq!(e.generation, before);
    }

    #[test]
    fn tempos_typed() {
        let mut e = Editor::default();
        e.doc.tempo = 117.647;
        assert_eq!(e.tempo_text(0).as_deref(), Some("117.65"));
        // Left as it was: nothing lost, and no undo step.
        e.type_tempo("117.65").unwrap();
        assert_eq!(e.doc.tempo, 117.647);
        assert!(!e.can_undo());
        for bad in ["nan", "inf", "-5", "0", "fast"] {
            assert!(e.type_tempo(bad).is_err(), "{bad}");
        }
        e.type_tempo(" ♩ = 92,5 ").unwrap();
        assert_eq!(e.doc.tempo, 92.5);
        // The bar shown: the first selected.
        e.go(4, 0, 0, 0);
        e.selection = Some((2, 3));
        e.type_tempo("60").unwrap();
        assert_eq!(e.doc.measures[2].tempo, Some(60.0));
        e.type_tempo("").unwrap();
        assert_eq!(e.doc.measures[2].tempo, None);
    }

    /// Dropping the low string moves its notes only.
    #[test]
    fn retuning_leaves_the_other_strings() {
        let mut e = Editor::default();
        for (s, f) in [(0, 5), (1, 7), (2, 7)] {
            e.go(0, 0, 0, s);
            e.set_fret(f);
        }
        e.set_tuning(0, vec![38, 45, 50, 55, 59, 64], true);
        assert_eq!(frets(&e, 0)[0], [(0, 7), (1, 7), (2, 7)]);
        // A string more below: each is on the string it was.
        e.set_tuning(0, vec![33, 38, 45, 50, 55, 59, 64], true);
        assert_eq!(frets(&e, 0)[0], [(1, 7), (2, 7), (3, 7)]);
    }
}
