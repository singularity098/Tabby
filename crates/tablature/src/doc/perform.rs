//! Playing a [`Document`]: the bars in the order played, each beat at its
//! time (with the tempo changes and swing), and each note as MIDI events,
//! its effects played as well as MIDI can: bends, slides and vibrato as
//! pitch bends, hammer-ons softer, palm mutes and staccato shorter, let
//! ring held on, grace notes, trills and tremolo picking struck.

use super::{Bend, Document, Harmonic, Note, Slide, Stroke, Track, PPQ};
use crate::meter::{beats_in, compound, Bar as MeterBar, Meter};

/// A MIDI message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Msg {
    NoteOn {
        ch: u8,
        key: u8,
        vel: u8,
    },
    NoteOff {
        ch: u8,
        key: u8,
    },
    Program {
        ch: u8,
        program: u8,
    },
    Control {
        ch: u8,
        cc: u8,
        value: u8,
    },
    /// -8192..=8191; the bend range is 12 semitones.
    PitchBend {
        ch: u8,
        value: i16,
    },
}

impl Msg {
    /// The message as MIDI bytes (status, data 1, data 2).
    pub fn bytes(&self) -> (u8, u8, u8) {
        match *self {
            Msg::NoteOn { ch, key, vel } => (0x90 | ch, key, vel),
            Msg::NoteOff { ch, key } => (0x80 | ch, key, 0),
            Msg::Program { ch, program } => (0xC0 | ch, program, 0),
            Msg::Control { ch, cc, value } => (0xB0 | ch, cc, value),
            Msg::PitchBend { ch, value } => {
                let v = (value as i32 + 8192).clamp(0, 16383) as u16;
                (0xE0 | ch, (v & 0x7f) as u8, (v >> 7) as u8)
            }
        }
    }

    pub fn channel(&self) -> u8 {
        self.bytes().0 & 0x0f
    }
}

/// A message at a time (ms at the written tempo), from a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub ms: f64,
    pub track: usize,
    pub msg: Msg,
}

/// Where a beat was played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatSpan {
    pub track: usize,
    pub measure: usize,
    pub voice: usize,
    pub beat: usize,
    pub start_ms: f64,
    pub end_ms: f64,
}

/// A bar as played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayedBar {
    pub measure: usize,
    pub start_ms: f64,
    pub end_ms: f64,
}

/// A note as heard.
#[derive(Clone, Debug, PartialEq)]
pub struct Sounding {
    pub track: usize,
    pub string: u8,
    pub key: u8,
    pub velocity: u8,
    pub start_ms: f64,
    pub end_ms: f64,
    /// Reached without striking (hammered, or slid to).
    pub legato: bool,
    /// Pitch changes across it: (ms, semitones from `key`).
    pub bends: Vec<(f64, f64)>,
    pub let_ring: bool,
    /// A dead (muted) note: a click, no pitch to speak of.
    pub dead: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Performance {
    /// In time order.
    pub events: Vec<Event>,
    pub beats: Vec<BeatSpan>,
    pub bars: Vec<PlayedBar>,
    pub notes: Vec<Sounding>,
    pub end_ms: f64,
    /// The channel each track plays on.
    pub channels: Vec<u8>,
}

impl Performance {
    /// The bar played at `ms` (index into `bars`).
    pub fn bar_at(&self, ms: f64) -> Option<usize> {
        let i = self.bars.partition_point(|b| b.start_ms <= ms);
        i.checked_sub(1)
    }

    /// The first time bar `measure` is played, from `after` on if it is
    /// played again then.
    pub fn measure_start(&self, measure: usize, after: f64) -> Option<f64> {
        self.bars
            .iter()
            .filter(|b| b.measure == measure)
            .map(|b| b.start_ms)
            .find(|&t| t >= after - 1.0)
            .or_else(|| {
                self.bars
                    .iter()
                    .find(|b| b.measure == measure)
                    .map(|b| b.start_ms)
            })
    }

    /// The beat of `track` sounding at `ms`.
    pub fn beat_at(&self, track: usize, ms: f64) -> Option<&BeatSpan> {
        self.beats
            .iter()
            .filter(|b| b.track == track && b.voice == 0)
            .find(|b| b.start_ms <= ms && ms < b.end_ms)
    }
}

/// The channel each track plays on: the drums on 10, the rest in turn on
/// the others.
pub fn channels(doc: &Document) -> Vec<u8> {
    let mut next = 0u8;
    doc.tracks
        .iter()
        .map(|t| {
            if t.drums {
                9
            } else {
                let c = next;
                next = (next + 1) % 15;
                if c >= 9 {
                    c + 1
                } else {
                    c
                }
            }
        })
        .collect()
}

/// The tempo map: ticks from the start (as played) to ms.
struct TempoMap {
    /// (tick, ms, bpm from there).
    points: Vec<(u64, f64, f64)>,
}

impl TempoMap {
    fn ms(&self, tick: f64) -> f64 {
        let i = self.points.partition_point(|p| p.0 as f64 <= tick).max(1) - 1;
        let (t0, ms0, bpm) = self.points[i];
        ms0 + (tick - t0 as f64) / PPQ as f64 * 60_000.0 / bpm
    }
}

/// Swung eighths: the second eighth of each beat starts two thirds of the
/// way through it.
fn swing(t: u32) -> f64 {
    let beat = PPQ;
    let q = (t / beat) * beat;
    let r = (t - q) as f64;
    let half = beat as f64 / 2.0;
    let r = if r <= half {
        r * 4.0 / 3.0
    } else {
        half * 4.0 / 3.0 + (r - half) * 2.0 / 3.0
    };
    q as f64 + r
}

/// The key a harmonic sounds: a natural one by where it is touched over
/// the open string, the rest an octave above the fretted note.
fn harmonic_key(h: Harmonic, fret: u8, key: u8) -> u8 {
    let open = key as i32 - fret as i32;
    let k = match h {
        Harmonic::None => key as i32,
        Harmonic::Natural => match fret {
            12 => open + 12,
            7 | 19 => open + 19,
            5 | 24 => open + 24,
            4 | 9 | 16 => open + 28,
            3 => open + 31,
            _ => key as i32 + 12,
        },
        _ => key as i32 + 12,
    };
    k.clamp(0, 127) as u8
}

/// Plays the document through.
pub fn perform(doc: &Document) -> Performance {
    let order = doc.play_order();
    let chans = channels(doc);

    // Where each bar played starts, in ticks, and the tempo map.
    let mut starts = Vec::with_capacity(order.len());
    let mut tick = 0u64;
    let mut bpm = doc.tempo.max(1.0);
    let mut points = vec![(0u64, 0.0, bpm)];
    // Each bar's own tempo: a repeat that goes back over a tempo change is
    // played as the bars it goes back to are written, not at the tempo it
    // comes from.
    let mut written = bpm;
    let tempos: Vec<f64> = doc
        .measures
        .iter()
        .map(|h| {
            written = h.tempo.filter(|&t| t > 0.0).unwrap_or(written);
            written
        })
        .collect();
    for &m in &order {
        let head = &doc.measures[m];
        let t = tempos[m];
        if (t - bpm).abs() > 1e-9 {
            let &(t0, ms0, b0) = points.last().unwrap();
            let ms = ms0 + (tick - t0) as f64 / PPQ as f64 * 60_000.0 / b0;
            if tick == t0 {
                points.last_mut().unwrap().2 = t;
            } else {
                points.push((tick, ms, t));
            }
            bpm = t;
        }
        starts.push(tick);
        tick += head.ticks() as u64;
    }
    let map = TempoMap { points };
    let end_ms = map.ms(tick as f64);

    let mut perf = Performance {
        end_ms,
        channels: chans.clone(),
        ..Default::default()
    };
    for (k, &m) in order.iter().enumerate() {
        perf.bars.push(PlayedBar {
            measure: m,
            start_ms: map.ms(starts[k] as f64),
            end_ms: map.ms((starts[k] + doc.measures[m].ticks() as u64) as f64),
        });
    }

    for (ti, track) in doc.tracks.iter().enumerate() {
        play_track(doc, ti, track, &order, &starts, &map, &mut perf);
    }

    // Let ring: held until the next note on the string, or for a while.
    let mut idx: Vec<usize> = (0..perf.notes.len()).collect();
    idx.sort_by(|&a, &b| perf.notes[a].start_ms.total_cmp(&perf.notes[b].start_ms));
    for (pos, &i) in idx.iter().enumerate() {
        if !perf.notes[i].let_ring {
            continue;
        }
        let (track, string, start) = (
            perf.notes[i].track,
            perf.notes[i].string,
            perf.notes[i].start_ms,
        );
        let next = idx[pos + 1..]
            .iter()
            .map(|&j| &perf.notes[j])
            .find(|n| n.track == track && n.string == string && n.start_ms > start)
            .map_or(start + 4000.0, |n| n.start_ms);
        let n = &mut perf.notes[i];
        n.end_ms = n.end_ms.max(next.min(start + 4000.0));
    }

    // The events.
    let mut events = Vec::new();
    for (ti, t) in doc.tracks.iter().enumerate() {
        let ch = chans[ti];
        // Pitch bend range: 12 semitones.
        for (cc, value) in [(101, 0), (100, 0), (6, 12), (38, 0), (101, 127), (100, 127)] {
            events.push(Event {
                ms: 0.0,
                track: ti,
                msg: Msg::Control { ch, cc, value },
            });
        }
        events.push(Event {
            ms: 0.0,
            track: ti,
            msg: Msg::Control {
                ch,
                cc: 7,
                value: t.volume.min(127),
            },
        });
        events.push(Event {
            ms: 0.0,
            track: ti,
            msg: Msg::Control {
                ch,
                cc: 10,
                value: t.pan.min(127),
            },
        });
        if !t.drums {
            events.push(Event {
                ms: 0.0,
                track: ti,
                msg: Msg::Program {
                    ch,
                    program: t.program.min(127),
                },
            });
        }
    }
    // At the same moment: note offs before note ons, so a note struck
    // again isn't cut by the end of the one before; and the bends of the
    // notes before, then the pitch the notes struck now start from (a bent
    // one's over its chord's), so a bend isn't carried into the next note.
    const OFF: u8 = 0;
    const SETUP: u8 = 1;
    const UNBENT: u8 = 2;
    const BENT: u8 = 3;
    const ON: u8 = 4;
    let mut events: Vec<(u8, Event)> = events.into_iter().map(|e| (SETUP, e)).collect();
    for n in &perf.notes {
        let ch = chans[n.track];
        let track = n.track;
        let bend = |ms: f64, semis: f64| Event {
            ms,
            track,
            msg: Msg::PitchBend {
                ch,
                value: (semis / 12.0 * 8191.0).round().clamp(-8192.0, 8191.0) as i16,
            },
        };
        // Each note starts from its own pitch.
        let from = n.bends.iter().rfind(|b| b.0 <= n.start_ms);
        match from {
            Some(b) => events.push((BENT, bend(n.start_ms, b.1))),
            None if ch != 9 => events.push((UNBENT, bend(n.start_ms, 0.0))),
            None => {}
        }
        events.push((
            ON,
            Event {
                ms: n.start_ms,
                track,
                msg: Msg::NoteOn {
                    ch,
                    key: n.key,
                    vel: n.velocity.clamp(1, 127),
                },
            },
        ));
        for &(ms, semis) in n.bends.iter().filter(|b| b.0 > n.start_ms) {
            events.push((SETUP, bend(ms, semis)));
        }
        events.push((
            OFF,
            Event {
                ms: n.end_ms.max(n.start_ms + 1.0),
                track,
                msg: Msg::NoteOff { ch, key: n.key },
            },
        ));
    }
    events.sort_by(|a, b| a.1.ms.total_cmp(&b.1.ms).then(a.0.cmp(&b.0)));
    perf.events = events.into_iter().map(|e| e.1).collect();
    perf
}

fn play_track(
    doc: &Document,
    ti: usize,
    track: &Track,
    order: &[usize],
    starts: &[u64],
    map: &TempoMap,
    perf: &mut Performance,
) {
    // The note last struck on each string: (index in perf.notes), for ties,
    // hammer-ons and slides.
    let n_strings = track.strings.len().max(1);
    let mut last: Vec<Option<usize>> = vec![None; n_strings];
    // What the note before asked of the next on its string.
    let mut legato_next = vec![false; n_strings];
    // When that note's beat ends as written, and the (played bar, voice) it
    // was last held in; none once its voice rests.
    let mut written_end = vec![0.0f64; n_strings];
    let mut held: Vec<Option<(usize, usize)>> = vec![None; n_strings];
    for (k, &m) in order.iter().enumerate() {
        let Some(bar) = track.bars.get(m) else {
            continue;
        };
        let head = &doc.measures[m];
        let bar_ticks = head.ticks();
        for (vi, voice) in bar.voices.iter().enumerate() {
            let mut at = 0u32;
            for (bi, beat) in voice.iter().enumerate() {
                let len = beat.dur.ticks();
                if at >= bar_ticks {
                    break;
                }
                let end = (at + len).min(bar_ticks);
                let pos = |t: u32| -> f64 {
                    let t = if head.swing && !compound(head.sig) {
                        swing(t)
                    } else {
                        t as f64
                    };
                    map.ms(starts[k] as f64 + t)
                };
                let start_ms = pos(at);
                let end_ms = pos(end);
                perf.beats.push(BeatSpan {
                    track: ti,
                    measure: m,
                    voice: vi,
                    beat: bi,
                    start_ms,
                    end_ms,
                });
                if beat.notes.is_empty() {
                    for h in held.iter_mut().filter(|h| h.is_some_and(|h| h.1 == vi)) {
                        *h = None;
                    }
                }
                let span = (end_ms - start_ms).max(1.0);
                let ms_per_tick = span / (end - at).max(1) as f64;
                let mut sorted: Vec<&Note> = beat.notes.iter().collect();
                if beat.fx.stroke == Stroke::Up {
                    sorted.sort_by_key(|n| std::cmp::Reverse(n.string));
                } else {
                    sorted.sort_by_key(|n| n.string);
                }
                let strum = if beat.fx.stroke == Stroke::None {
                    0.0
                } else {
                    (span / 4.0 / sorted.len().max(1) as f64).min(25.0)
                };
                for (order_in_chord, n) in sorted.into_iter().enumerate() {
                    let s = (n.string as usize).min(n_strings - 1);
                    if n.tie {
                        // Not one that ended bars ago: it would sound all
                        // the way here.
                        let near = held[s].is_some_and(|(bar, _)| k <= bar + 1);
                        if let (Some(i), true) = (last[s], near) {
                            held[s] = Some((k, vi));
                            written_end[s] = end_ms;
                            let prev = &mut perf.notes[i];
                            prev.end_ms = prev.end_ms.max(end_ms);
                            if track.drums {
                                continue;
                            }
                            // What the held part of the note does.
                            let glides = prev.bends.pop_if(|b| b.1 == f64::MAX).is_some();
                            if let Some(b) = &n.fx.bend {
                                prev.bends.retain(|b| b.0 < start_ms);
                                prev.bends.extend(bend_curve(b, start_ms, end_ms));
                            }
                            if n.fx.vibrato {
                                add_curve(prev, vibrato(start_ms, end_ms, 0.25));
                            }
                            match n.fx.slide {
                                Slide::OutDown => {
                                    add_curve(prev, slide_out(start_ms, end_ms, -5.0))
                                }
                                Slide::OutUp => add_curve(prev, slide_out(start_ms, end_ms, 5.0)),
                                _ => {}
                            }
                            let slides = matches!(n.fx.slide, Slide::Legato | Slide::Shift);
                            if glides || slides {
                                prev.bends.push((0.0, f64::MAX));
                            }
                            legato_next[s] |= n.fx.hammer || slides;
                            continue;
                        }
                    }
                    // A hammer-on or slide reaches only the note right after
                    // it: one to nothing, and the string played again bars
                    // later, held the note until then.
                    if start_ms > written_end[s] + 1.0 {
                        legato_next[s] = false;
                    }
                    held[s] = Some((k, vi));
                    written_end[s] = end_ms;
                    let mut key = track.key_of(n);
                    if n.fx.harmonic != Harmonic::None && !track.drums {
                        key = harmonic_key(n.fx.harmonic, n.fret, key);
                    }
                    let mut vel = n.velocity as f64;
                    if n.fx.ghost {
                        vel *= 0.55;
                    }
                    if n.fx.accent {
                        vel += 18.0;
                    }
                    if n.fx.heavy_accent {
                        vel += 30.0;
                    }
                    if n.fx.dead {
                        vel *= 0.7;
                    }
                    if n.fx.palm_mute {
                        vel *= 0.85;
                    }
                    let legato = legato_next[s] && !track.drums;
                    if legato {
                        vel *= 0.8;
                    }
                    let note_start = start_ms + strum * order_in_chord as f64;
                    let mut note_end = end_ms;
                    if n.fx.dead {
                        note_end = note_start + span.min(60.0);
                    } else if n.fx.staccato {
                        note_end = note_start + span * 0.5;
                    } else if n.fx.palm_mute {
                        note_end = note_start + span * 0.6;
                    } else if track.drums {
                        note_end = note_start + span.min(250.0);
                    }
                    // A grace note, struck before (or on) the beat.
                    let mut main_start = note_start;
                    if let Some(g) = n.fx.grace {
                        let glen =
                            super::Duration::new(g.base.clamp(8, 64)).ticks() as f64 * ms_per_tick;
                        // (The song's first beat has nothing before it.)
                        let (gs, ge) = if g.on_beat || note_start < glen {
                            main_start = note_start + glen.min(span / 2.0);
                            (note_start, main_start)
                        } else {
                            (note_start - glen, note_start)
                        };
                        let gk = if track.drums {
                            g.fret
                        } else {
                            (key as i32 - n.fret as i32 + g.fret as i32).clamp(0, 127) as u8
                        };
                        perf.notes.push(Sounding {
                            track: ti,
                            string: s as u8,
                            key: gk,
                            velocity: (vel * if g.dead { 0.5 } else { 0.85 }).clamp(1.0, 127.0)
                                as u8,
                            start_ms: gs,
                            end_ms: ge,
                            legato: false,
                            bends: Vec::new(),
                            let_ring: false,
                            dead: g.dead,
                        });
                    }
                    let vel = vel.clamp(1.0, 127.0) as u8;
                    // Trills and tremolo picking: the note struck over and
                    // over (or alternating with the trill's fret).
                    let repeat =
                        n.fx.trill
                            .map(|(_, b)| b)
                            .or(n.fx.tremolo)
                            .filter(|_| !n.fx.dead);
                    if let Some(base) = repeat {
                        let step = (super::Duration::new(base.clamp(8, 64)).ticks() as f64
                            * ms_per_tick)
                            .max(15.0);
                        let mut t = main_start;
                        let mut alt = false;
                        // (Struck once at least, however short.)
                        let note_end = note_end.max(main_start + 2.0);
                        while t < note_end - 1.0 {
                            let k2 = match (n.fx.trill, alt) {
                                (Some((f, _)), true) => {
                                    (key as i32 - n.fret as i32 + f as i32).clamp(0, 127) as u8
                                }
                                _ => key,
                            };
                            perf.notes.push(Sounding {
                                track: ti,
                                string: s as u8,
                                key: k2,
                                velocity: if alt && n.fx.trill.is_some() {
                                    (vel as f64 * 0.8) as u8
                                } else {
                                    vel
                                },
                                start_ms: t,
                                end_ms: (t + step).min(note_end),
                                legato: false,
                                bends: Vec::new(),
                                let_ring: false,
                                dead: false,
                            });
                            t += step;
                            alt = !alt;
                        }
                        last[s] = Some(perf.notes.len() - 1);
                        legato_next[s] = false;
                        continue;
                    }
                    let mut sounding = Sounding {
                        track: ti,
                        string: s as u8,
                        key,
                        velocity: vel,
                        start_ms: main_start,
                        end_ms: note_end.max(main_start + 1.0),
                        legato,
                        bends: Vec::new(),
                        let_ring: n.fx.let_ring,
                        dead: n.fx.dead,
                    };
                    if !track.drums {
                        if let Some(b) = &n.fx.bend {
                            add_curve(&mut sounding, bend_curve(b, main_start, note_end));
                        }
                        if let Some(b) = &beat.fx.tremolo_bar {
                            add_curve(&mut sounding, bend_curve(b, main_start, note_end));
                        }
                        if n.fx.vibrato {
                            add_curve(&mut sounding, vibrato(main_start, note_end, 0.25));
                        }
                        let (from, to) = (sounding.start_ms, sounding.end_ms);
                        let sixteenth = PPQ as f64 / 4.0 * ms_per_tick;
                        match n.fx.slide {
                            Slide::InBelow => {
                                add_curve(&mut sounding, slide_in(from, to, -3.0, sixteenth))
                            }
                            Slide::InAbove => {
                                add_curve(&mut sounding, slide_in(from, to, 3.0, sixteenth))
                            }
                            Slide::OutDown => add_curve(&mut sounding, slide_out(from, to, -5.0)),
                            Slide::OutUp => add_curve(&mut sounding, slide_out(from, to, 5.0)),
                            _ => {}
                        }
                    }
                    perf.notes.push(sounding);
                    let idx = perf.notes.len() - 1;
                    // A slide to this note from the one before it on the
                    // string: the pitch glides there over the end of it.
                    if let (Some(prev), true) = (last[s], legato_next[s]) {
                        let target = perf.notes[idx].key as f64 - perf.notes[prev].key as f64;
                        if perf.notes[prev]
                            .bends
                            .last()
                            .is_some_and(|b| b.1 == f64::MAX)
                        {
                            perf.notes[prev].bends.pop();
                            let next_start = perf.notes[idx].start_ms;
                            let p = &mut perf.notes[prev];
                            let from = (p.end_ms - (p.end_ms - p.start_ms) * 0.4).max(p.start_ms);
                            // From wherever a bend has left it.
                            let was = level(&p.bends, from);
                            p.bends.retain(|b| b.0 < from);
                            for i in 0..=8 {
                                let f = i as f64 / 8.0;
                                let at = was + (target - was) * f;
                                p.bends.push((from + (p.end_ms - from) * f, at));
                            }
                            // The slide reaches the note: no new attack if legato.
                            p.end_ms = p.end_ms.max(next_start);
                        }
                    }
                    last[s] = Some(idx);
                    legato_next[s] =
                        n.fx.hammer || matches!(n.fx.slide, Slide::Legato | Slide::Shift);
                    if matches!(n.fx.slide, Slide::Legato | Slide::Shift) {
                        // Marks the glide for the next note to fill in.
                        perf.notes[idx].bends.push((0.0, f64::MAX));
                    }
                }
                // Strings not played here and not tied keep nothing pending.
                at += len;
            }
        }
    }
    // Slides that never reached a note.
    for n in perf.notes.iter_mut().filter(|n| n.track == ti) {
        n.bends.retain(|b| b.1 != f64::MAX);
    }
}

/// A pitch curve: (ms, semitones), in order.
type Curve = Vec<(f64, f64)>;

/// How far a curve bends at `ms`: straight from point to point, holding its
/// last; nothing before its first.
fn level(c: &[(f64, f64)], ms: f64) -> f64 {
    let i = c.partition_point(|p| p.0 <= ms);
    match (i.checked_sub(1).map(|k| c[k]), c.get(i)) {
        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (ms - a.0) / (b.0 - a.0).max(1e-9),
        (Some(a), None) => a.1,
        (None, _) => 0.0,
    }
}

/// Bends a note by `c` on top of what it does already (vibrato on a bent
/// note wavers about the pitch it is bent to).
fn add_curve(n: &mut Sounding, c: Curve) {
    if n.bends.is_empty() {
        n.bends = c;
        return;
    }
    let mut times: Vec<f64> = n.bends.iter().chain(&c).map(|p| p.0).collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    n.bends = times
        .into_iter()
        .map(|t| (t, level(&n.bends, t) + level(&c, t)))
        .collect();
}

fn bend_curve(b: &Bend, start: f64, end: f64) -> Curve {
    let steps = 16;
    (0..=steps)
        .map(|i| {
            let f = i as f64 / steps as f64;
            (start + (end - start) * f, b.semitones_at(f))
        })
        .collect()
}

fn vibrato(start: f64, end: f64, depth: f64) -> Curve {
    let mut out = Vec::new();
    let mut t = start + 60.0;
    while t < end {
        let phase = (t - start - 60.0) / 1000.0 * 5.5 * std::f64::consts::TAU;
        out.push((t, depth * phase.sin()));
        t += 20.0;
    }
    out.push((end.max(start), 0.0));
    out
}

fn slide_in(start: f64, end: f64, from: f64, len: f64) -> Curve {
    let len = len.min((end - start) / 2.0);
    (0..=6)
        .map(|i| {
            let f = i as f64 / 6.0;
            (start + len * f, from * (1.0 - f))
        })
        .collect()
}

fn slide_out(start: f64, end: f64, to: f64) -> Curve {
    let from = start + (end - start) * 0.6;
    (0..=6)
        .map(|i| {
            let f = i as f64 / 6.0;
            (from + (end - from) * f, to * f)
        })
        .collect()
}

/// The song as notes in milliseconds (see [`Document::to_song`]).
pub(crate) fn to_song(doc: &Document) -> crate::Song {
    let perf = perform(doc);
    let order = doc.play_order();
    let mut bars = Vec::new();
    for (k, pb) in perf.bars.iter().enumerate() {
        let head = &doc.measures[order[k]];
        let n = beats_in(head.sig);
        let len = pb.end_ms - pb.start_ms;
        bars.push(MeterBar {
            start_ms: pb.start_ms,
            beats: (0..n)
                .map(|b| pb.start_ms + len * b as f64 / n as f64)
                .collect(),
            sig: head.sig,
        });
    }
    let mut parts = Vec::new();
    for (ti, t) in doc.tracks.iter().enumerate() {
        let mut notes: Vec<&Sounding> = perf
            .notes
            .iter()
            .filter(|n| n.track == ti && !n.dead)
            .collect();
        if notes.is_empty() {
            continue;
        }
        notes.sort_by(|a, b| {
            a.start_ms
                .total_cmp(&b.start_ms)
                .then(a.string.cmp(&b.string))
        });
        let fretted = !t.drums;
        let mut p = crate::Part {
            name: t.name.clone(),
            drums: t.drums,
            program: t.program,
            channel: Some(perf.channels[ti]),
            ..Default::default()
        };
        if fretted {
            p.strings = t
                .strings
                .iter()
                .map(|&s| s.saturating_add(t.capo))
                .collect();
            p.capo = t.capo;
            p.written = notes.iter().map(|n| Some(n.string)).collect();
        }
        p.notes = notes
            .iter()
            .map(|n| crate::Note {
                start_ms: n.start_ms,
                dur_ms: (n.end_ms - n.start_ms).max(1.0),
                key: n.key,
                velocity: n.velocity,
                legato: n.legato,
            })
            .collect();
        parts.push(p);
    }
    let i = &doc.info;
    let mut comments = Vec::new();
    if !i.instructions.is_empty() {
        comments.push(i.instructions.clone());
    }
    if !i.notice.is_empty() {
        comments.push(i.notice.clone());
    }
    crate::Song {
        title: i.title.clone(),
        subtitle: i.subtitle.clone(),
        artist: i.artist.clone(),
        album: i.album.clone(),
        words: i.words.clone(),
        music: i.music.clone(),
        copyright: i.copyright.clone(),
        tab_by: i.tab_by.clone(),
        comments,
        format: doc.format.clone(),
        parts,
        meter: Meter {
            bars,
            end_ms: perf.end_ms,
            exact: true,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    fn doc_with(beats: Vec<Beat>) -> Document {
        let mut d = Document::new();
        d.measures.truncate(2);
        for t in &mut d.tracks {
            t.bars.truncate(2);
        }
        d.tracks[0].bars[0].voices[0] = beats;
        d.normalize();
        d
    }

    fn beat(base: u8, notes: Vec<Note>) -> Beat {
        Beat {
            dur: Duration::new(base),
            notes,
            ..Default::default()
        }
    }

    /// A slide to nothing, a rest, and the string played again (or tied)
    /// later: the first note ends where it is written to.
    #[test]
    fn a_slide_or_tie_does_not_reach_over_a_rest() {
        let mut slide = Note::new(5, 9);
        slide.fx.slide = Slide::Shift;
        let play = |next: Note, between: Beat| {
            let d = doc_with(vec![
                beat(4, vec![slide.clone()]),
                between,
                beat(4, vec![next]),
            ]);
            perform(&d).notes
        };
        let rest = Beat::rest(Duration::new(4));
        let other = beat(4, vec![Note::new(4, 5)]);
        let mut tied = Note::new(5, 9);
        tied.tie = true;
        let first = play(Note::new(5, 2), rest.clone());
        let after = play(Note::new(5, 2), other);
        let tie = play(tied, rest);
        for notes in [&first, &after, &tie] {
            let n = &notes[0];
            assert!((n.end_ms - n.start_ms - 500.0).abs() < 1.0, "{n:?}");
            assert!(n.bends.is_empty(), "{n:?}");
            assert!(!notes.last().unwrap().legato);
        }
        // Right after it, the slide still glides there.
        let d = doc_with(vec![beat(4, vec![slide]), beat(4, vec![Note::new(5, 2)])]);
        let notes = perform(&d).notes;
        assert_eq!(notes[0].bends.last().unwrap().1, -7.0);
        assert!(notes[1].legato);
    }

    #[test]
    fn times_notes_and_ties() {
        let mut tied = Note::new(5, 3);
        tied.tie = true;
        let d = doc_with(vec![
            beat(4, vec![Note::new(5, 0)]),
            beat(4, vec![Note::new(5, 3)]),
            beat(4, vec![tied]),
        ]);
        let p = perform(&d);
        let n: Vec<(f64, f64, u8)> = p
            .notes
            .iter()
            .map(|n| (n.start_ms, n.end_ms, n.key))
            .collect();
        assert_eq!(n, vec![(0.0, 500.0, 64), (500.0, 1500.0, 67)]);
        assert_eq!(p.end_ms, 4000.0);
        assert_eq!(p.bars.len(), 2);
        let s = d.to_song();
        assert_eq!(s.parts[0].notes.len(), 2);
        assert_eq!(s.parts[0].written, vec![Some(5), Some(5)]);
    }

    #[test]
    fn repeats_and_tempo() {
        let mut d = doc_with(vec![beat(1, vec![Note::new(0, 0)])]);
        d.measures[0].repeat_open = true;
        d.measures[0].repeat_close = 1;
        d.measures[1].tempo = Some(240.0);
        let p = perform(&d);
        assert_eq!(
            p.bars.iter().map(|b| b.measure).collect::<Vec<_>>(),
            vec![0, 0, 1]
        );
        assert_eq!(p.end_ms, 5000.0);
        assert_eq!(p.notes.len(), 2);
    }

    #[test]
    fn bends_and_hammers() {
        let mut a = Note::new(2, 5);
        a.fx.hammer = true;
        let mut b = Note::new(2, 7);
        b.fx.bend = Some(Bend::up(100));
        let d = doc_with(vec![beat(4, vec![a]), beat(4, vec![b])]);
        let p = perform(&d);
        assert!(p.notes[1].legato);
        assert!(p.notes[1].velocity < p.notes[0].velocity);
        assert_eq!(p.notes[1].bends.last().unwrap().1, 2.0);
        assert!(p
            .events
            .iter()
            .any(|e| matches!(e.msg, Msg::PitchBend { value, .. } if value > 1000)));
    }

    /// The pitch bend in force when each note is struck, in semitones.
    fn bent_at_starts(p: &Performance) -> Vec<f64> {
        let mut now = 0.0;
        let mut out = Vec::new();
        for e in &p.events {
            match e.msg {
                Msg::PitchBend { value, .. } => now = value as f64 / 8191.0 * 12.0,
                Msg::NoteOn { .. } => out.push((now * 10.0_f64).round() / 10.0),
                _ => {}
            }
        }
        out
    }

    /// A bend or slide ends with its note: the next starts at its own pitch.
    #[test]
    fn a_bend_is_not_carried_into_the_next_note() {
        let next = || {
            vec![
                beat(4, vec![Note::new(2, 7)]),
                beat(4, vec![Note::new(3, 5)]),
            ]
        };
        let mut up = Note::new(2, 5);
        up.fx.bend = Some(Bend::up(100));
        let mut shift = Note::new(2, 5);
        shift.fx.slide = Slide::Shift;
        let mut out = Note::new(2, 5);
        out.fx.slide = Slide::OutDown;
        for n in [up, shift, out] {
            let mut beats = vec![beat(4, vec![n])];
            beats.extend(next());
            let p = perform(&doc_with(beats));
            assert_eq!(bent_at_starts(&p), vec![0.0, 0.0, 0.0]);
        }
        // One bent before it is struck starts bent, in a chord too.
        let mut pre = Note::new(2, 5);
        pre.fx.bend = Some(Bend::release(100));
        let p = perform(&doc_with(vec![beat(
            4,
            vec![Note::new(1, 5), pre, Note::new(3, 5)],
        )]));
        assert_eq!(bent_at_starts(&p), vec![2.0, 2.0, 2.0]);
    }

    /// A repeat goes back to the tempo the bar is written at.
    #[test]
    fn a_repeat_goes_back_to_the_bars_tempo() {
        let mut d = Document::new();
        d.measures[1].tempo = Some(240.0);
        d.measures[1].repeat_close = 1;
        let p = perform(&d);
        let ms: Vec<(usize, f64)> = p
            .bars
            .iter()
            .take(5)
            .map(|b| (b.measure, (b.end_ms - b.start_ms).round()))
            .collect();
        assert_eq!(
            ms,
            vec![
                (0, 2000.0),
                (1, 1000.0),
                (0, 2000.0),
                (1, 1000.0),
                (2, 1000.0)
            ]
        );
    }

    /// A grace note on the song's first beat is heard, and a trill too
    /// short to repeat is struck once.
    #[test]
    fn very_short_notes_are_still_struck() {
        let mut g = Note::new(2, 5);
        g.fx.grace = Some(Grace {
            fret: 3,
            base: 32,
            dead: false,
            on_beat: false,
            transition: 0,
        });
        let p = perform(&doc_with(vec![beat(4, vec![g])]));
        assert_eq!(p.notes.len(), 2);
        assert!(p.notes.iter().all(|n| n.end_ms > n.start_ms + 10.0));
        let mut t = Note::new(2, 5);
        t.fx.trill = Some((7, 16));
        t.fx.staccato = true;
        let mut d = doc_with(vec![Beat {
            dur: Duration::new(64).tuplet(9, 8),
            notes: vec![t],
            ..Default::default()
        }]);
        d.tempo = 1000.0;
        assert!(!perform(&d).notes.is_empty());
    }

    /// Vibrato on a bent note wavers about the bent pitch, held over into a
    /// tied note too, and a slide from the tied note glides.
    #[test]
    fn effects_add_up_and_reach_tied_notes() {
        let mut a = Note::new(2, 5);
        a.fx.bend = Some(Bend::up(100));
        a.fx.vibrato = true;
        let mut held = Note::new(2, 5);
        held.tie = true;
        held.fx.vibrato = true;
        held.fx.slide = Slide::Shift;
        let p = perform(&doc_with(vec![
            beat(4, vec![a]),
            beat(4, vec![held]),
            beat(4, vec![Note::new(2, 10)]),
        ]));
        assert_eq!(p.notes.len(), 2);
        let b = &p.notes[0].bends;
        assert!(b.windows(2).all(|w| w[0].0 <= w[1].0), "{b:?}");
        // Up by the first quarter of the first note; the glide is the last
        // two fifths of both.
        for (ms, v) in b.iter().filter(|b| (150.0..590.0).contains(&b.0)) {
            assert!((v - 2.0).abs() < 0.3, "{v} at {ms}");
        }
        assert!(b.iter().any(|b| b.0 > 510.0 && b.0 < 590.0 && b.1 != 2.0));
        assert_eq!(b.last().unwrap(), &(1000.0, 5.0));
        assert!(p.notes[1].legato);
    }
}
