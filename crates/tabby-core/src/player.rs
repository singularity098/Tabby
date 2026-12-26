//! Playing the song through a SoundFont: the document's MIDI events
//! ([`tablature::doc::perform`]) sent to RustySynth on time, and its sound
//! sent to the speakers (cpal: ALSA, WASAPI, CoreAudio, or Oboe on
//! Android).
//!
//! The speed can be changed while playing (slower to learn a passage,
//! faster to practise it): the song's clock runs at that rate, so the
//! notes come sooner or later but keep their pitch. A loop plays a stretch
//! of bars over and over; a metronome clicks the beats, and a count-in
//! clicks a bar before playing starts.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Result};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};
use tablature::doc::perform::{Event, Msg, Performance};

use crate::feed::Feed;

/// How often (in frames) events are sent to the synthesizer.
const BLOCK: usize = 64;

/// What plays.
struct Engine {
    synth: Option<Synthesizer>,
    font: Option<Arc<SoundFont>>,
    rate: u32,
    events: Vec<Event>,
    /// Metronome clicks (ms): accented (bar starts) or not.
    clicks: Vec<(f64, bool)>,
    bars: Vec<(f64, f64)>,
    next: usize,
    next_click: usize,
    /// Where in the song (ms at the written tempo).
    pos: f64,
    end: f64,
    playing: bool,
    speed: f64,
    volume: f32,
    /// Tracks heard (by track index).
    audible: Vec<bool>,
    metronome: bool,
    /// A loop: (from, to) ms.
    looping: Option<(f64, f64)>,
    /// Clicks still to come before playing starts (count-in), and ms to
    /// the next.
    count_in: Option<(u32, f64, f64)>,
    count_in_on: bool,
    /// Frames rendered but not yet sent out.
    left: Vec<f32>,
    right: Vec<f32>,
    buffered: usize,
    /// The original game music, and what is heard: 0 the SoundFont, 1 the
    /// original, 2 both.
    feed: Option<Arc<Feed>>,
    source: u8,
    /// A note typed, sounding: its channel and key, and the frames until
    /// it is let go.
    typed: Option<(i32, i32, usize)>,
    /// A note was typed since the song last set the channels up.
    auditioned: bool,
}

/// How long a note typed sounds (ms): an organ would hold it for ever.
const TYPED_MS: usize = 600;

impl Engine {
    /// The original heard (rather than, or with, the SoundFont).
    fn original_on(&self) -> bool {
        self.source != 0 && self.feed.is_some()
    }

    fn all_off(&mut self) {
        self.typed = None;
        if let Some(s) = &mut self.synth {
            s.note_off_all(false);
            for ch in 0..16 {
                s.process_midi_message(ch, 0xE0, 0, 64);
            }
        }
    }

    /// Sends what the song has set up to `pos` (programs, controllers),
    /// without its notes: after a seek.
    fn replay_setup(&mut self) {
        self.auditioned = false;
        let Some(s) = &mut self.synth else { return };
        s.reset();
        for e in self.events.iter().take(self.next) {
            match e.msg {
                Msg::Program { .. } | Msg::Control { .. } => {
                    let (st, a, b) = e.msg.bytes();
                    s.process_midi_message(
                        (st & 0x0f) as i32,
                        (st & 0xf0) as i32,
                        a as i32,
                        b as i32,
                    );
                }
                _ => {}
            }
        }
    }

    fn seek(&mut self, ms: f64) {
        self.all_off();
        self.pos = ms.clamp(0.0, self.end.max(0.0));
        // (A hair before is there too: a bar's start and its first note's can
        // differ by the rounding.)
        self.next = self.events.partition_point(|e| e.ms < self.pos - 0.001);
        self.next_click = self.clicks.partition_point(|c| c.0 < self.pos);
        self.replay_setup();
        if let Some(f) = &self.feed {
            f.seek(self.pos);
        }
    }

    fn click(&mut self, accent: bool) {
        if let Some(s) = &mut self.synth {
            // Woodblocks on the drum channel.
            let key = if accent { 76 } else { 77 };
            s.note_on(9, key, if accent { 120 } else { 95 });
        }
    }

    fn render(&mut self, frames: usize) {
        self.left[..frames].fill(0.0);
        self.right[..frames].fill(0.0);
        let original = self.original_on();
        if self.synth.is_none() && !original {
            return;
        }
        // Only the original: the tab's notes aren't played (the metronome
        // still is).
        let notes = !(original && self.source == 1);
        let mut done = 0;
        while done < frames {
            let n = BLOCK.min(frames - done);
            let step = n as f64 * 1000.0 / self.rate as f64;
            let mut mix = false;
            if let Some((ch, key, left)) = self.typed {
                self.typed = (left > n).then(|| (ch, key, left - n));
                if let (None, Some(s)) = (self.typed, &mut self.synth) {
                    s.note_off(ch, key);
                }
            }
            if let Some((left, wait, every)) = self.count_in {
                let wait = wait - step;
                if wait <= 0.0 {
                    if left == 0 {
                        self.count_in = None;
                        self.playing = true;
                    } else {
                        self.click(false);
                        self.count_in = Some((left - 1, wait + every, every));
                    }
                } else {
                    self.count_in = Some((left, wait, every));
                }
            } else if self.playing && (!original || self.feed.as_ref().is_some_and(|f| f.ready())) {
                // (While the original catches up after a seek, the song's
                // clock waits for it.)
                mix = original;
                let to = self.pos + step * self.speed;
                while self.next < self.events.len() && self.events[self.next].ms < to {
                    let e = self.events[self.next];
                    self.next += 1;
                    let heard = notes && self.audible.get(e.track).copied().unwrap_or(true);
                    let (st, a, b) = e.msg.bytes();
                    if !heard && matches!(e.msg, Msg::NoteOn { .. }) {
                        continue;
                    }
                    if let Some(s) = &mut self.synth {
                        s.process_midi_message(
                            (st & 0x0f) as i32,
                            (st & 0xf0) as i32,
                            a as i32,
                            b as i32,
                        );
                    }
                }
                while self.next_click < self.clicks.len() && self.clicks[self.next_click].0 < to {
                    let (_, accent) = self.clicks[self.next_click];
                    self.next_click += 1;
                    if self.metronome {
                        self.click(accent);
                    }
                }
                self.pos = to;
                if let Some((a, b)) = self.looping {
                    if self.pos >= b {
                        self.seek(a);
                    }
                } else if self.pos >= self.end + 1500.0 {
                    self.playing = false;
                    self.all_off();
                    self.pos = self.end;
                }
            }
            if let Some(s) = self.synth.as_mut() {
                s.render(
                    &mut self.left[done..done + n],
                    &mut self.right[done..done + n],
                );
            }
            if mix {
                if let Some(f) = &self.feed {
                    let gain = if self.source == 2 { 0.7 } else { 1.0 };
                    f.mix(
                        &mut self.left[done..done + n],
                        &mut self.right[done..done + n],
                        gain,
                    );
                }
            }
            done += n;
        }
    }
}

/// What the interface sees of the player.
#[derive(Clone, Copy, Debug, Default)]
pub struct Status {
    pub pos_ms: f64,
    pub playing: bool,
    pub counting_in: bool,
}

/// Plays the song.
pub struct Player {
    engine: Arc<Mutex<Engine>>,
    pos: Arc<AtomicU64>,
    playing: Arc<AtomicBool>,
    _stream: Option<cpal::Stream>,
    pub error: Option<String>,
}

// The stream is only touched from the thread that made the player; the
// engine is behind a mutex.
unsafe impl Send for Player {}

impl Player {
    /// Opens the sound output (or, failing that, a player that plays
    /// nothing and says why).
    pub fn new() -> Player {
        let engine = Arc::new(Mutex::new(Engine {
            synth: None,
            font: None,
            rate: 48_000,
            events: Vec::new(),
            clicks: Vec::new(),
            bars: Vec::new(),
            next: 0,
            next_click: 0,
            pos: 0.0,
            end: 0.0,
            playing: false,
            speed: 1.0,
            volume: 0.8,
            audible: Vec::new(),
            metronome: false,
            looping: None,
            count_in: None,
            count_in_on: false,
            left: vec![0.0; 8192],
            right: vec![0.0; 8192],
            buffered: 0,
            feed: None,
            source: 1,
            typed: None,
            auditioned: false,
        }));
        let pos = Arc::new(AtomicU64::new(0));
        let playing = Arc::new(AtomicBool::new(false));
        let (stream, error) = match open_stream(engine.clone(), pos.clone(), playing.clone()) {
            Ok(s) => (Some(s), None),
            Err(e) => {
                log::warn!("no sound output: {e}");
                (None, Some(format!("No sound output: {e}")))
            }
        };
        Player {
            engine,
            pos,
            playing,
            _stream: stream,
            error,
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Engine) -> R) -> R {
        let mut e = self.engine.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut e)
    }

    /// Plays through this SoundFont from now on.
    pub fn set_soundfont(&self, font: Option<Arc<SoundFont>>) {
        self.with(|e| {
            e.font = font.clone();
            e.synth = font.and_then(|f| {
                let mut st = SynthesizerSettings::new(e.rate as i32);
                st.maximum_polyphony = 128;
                Synthesizer::new(&f, &st).ok()
            });
            e.replay_setup();
        });
    }

    pub fn has_soundfont(&self) -> bool {
        self.with(|e| e.synth.is_some())
    }

    /// Loads the song as played (keeping the place in it).
    pub fn load(&self, perf: &Performance, beats: &[(f64, bool)]) {
        self.with(|e| {
            e.events = perf.events.clone();
            e.clicks = beats.to_vec();
            e.bars = perf.bars.iter().map(|b| (b.start_ms, b.end_ms)).collect();
            e.end = perf.end_ms;
            let pos = e.pos.min(e.end);
            e.seek(pos);
        });
    }

    pub fn play(&self) {
        self.with(|e| {
            if e.playing || e.count_in.is_some() {
                return;
            }
            if e.pos >= e.end - 1.0 {
                e.seek(0.0);
            } else if e.auditioned {
                // (The typed note's sound may be on a channel another track
                // has here: a song of many tracks passes them round.)
                e.typed = None;
                e.replay_setup();
            }
            if e.count_in_on {
                // A bar of clicks at the tempo where playing starts, as
                // many as its beats (three in 3/4).
                let (len, beats) = e.bars.iter().find(|b| b.0 <= e.pos && e.pos < b.1).map_or(
                    (2000.0, 4u32),
                    |b| {
                        let here = |c: &&(f64, bool)| c.0 >= b.0 - 0.5 && c.0 < b.1 - 0.5;
                        let n = e.clicks.iter().filter(here).count();
                        (b.1 - b.0, n.max(1) as u32)
                    },
                );
                let every = len / beats as f64 / e.speed;
                e.count_in = Some((beats, 0.0, every));
            } else {
                e.playing = true;
            }
        });
    }

    pub fn pause(&self) {
        self.with(|e| {
            e.playing = false;
            e.count_in = None;
            e.all_off();
        });
    }

    pub fn toggle(&self) {
        if self.status().playing || self.status().counting_in {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn stop(&self) {
        self.with(|e| {
            e.playing = false;
            e.count_in = None;
            e.seek(0.0);
        });
    }

    pub fn seek(&self, ms: f64) {
        self.with(|e| e.seek(ms));
        self.pos.store(ms.max(0.0).to_bits(), Ordering::Relaxed);
    }

    /// The playing speed: 1 as written, 0.5 half as fast.
    pub fn set_speed(&self, speed: f64) {
        self.with(|e| {
            e.speed = speed.clamp(0.1, 4.0);
            if let Some(f) = &e.feed {
                f.set_speed(e.speed, e.pos);
            }
        });
    }

    /// The rate the sound output plays at.
    pub fn rate(&self) -> u32 {
        self.with(|e| e.rate)
    }

    /// The original music to play beside the tab (None: there is none).
    pub fn set_original(&self, feed: Option<Arc<Feed>>) {
        self.with(|e| {
            if let Some(f) = &feed {
                f.set_speed(e.speed, e.pos);
                f.seek(e.pos);
            }
            e.feed = feed;
        });
    }

    /// What is heard: 0 the SoundFont, 1 the original (when there is
    /// one), 2 both.
    pub fn set_source(&self, source: u8) {
        self.with(|e| {
            if e.source != source {
                e.source = source.min(2);
                e.all_off();
                if let Some(f) = &e.feed {
                    f.seek(e.pos);
                }
            }
        });
    }

    /// Why the original can't be played, if it can't.
    pub fn original_error(&self) -> Option<String> {
        self.with(|e| e.feed.as_ref().and_then(|f| f.error()))
    }

    pub fn set_volume(&self, v: f32) {
        self.with(|e| e.volume = v.clamp(0.0, 1.5));
    }

    /// Which tracks are heard.
    pub fn set_audible(&self, audible: Vec<bool>) {
        self.with(|e| {
            e.audible = audible;
            if let Some(s) = &mut e.synth {
                s.note_off_all(false);
            }
        });
    }

    pub fn set_metronome(&self, on: bool) {
        self.with(|e| e.metronome = on);
    }

    pub fn set_count_in(&self, on: bool) {
        self.with(|e| e.count_in_on = on);
    }

    /// Plays from `from` to `to` (ms) over and over; None plays on.
    pub fn set_loop(&self, range: Option<(f64, f64)>) {
        self.with(|e| {
            e.looping = range.filter(|r| r.1 > r.0 + 10.0);
            if let Some((a, b)) = e.looping {
                if e.pos < a || e.pos >= b {
                    e.seek(a);
                }
            }
        });
    }

    /// Plays one note at once (a note typed, so it can be heard).
    pub fn audition(&self, channel: u8, program: u8, key: u8, drums: bool) {
        self.with(|e| {
            if e.playing {
                return;
            }
            let frames = e.rate as usize * TYPED_MS / 1000;
            let before = e.typed.take();
            if let Some(s) = &mut e.synth {
                let (ch, key) = (if drums { 9 } else { channel.min(15) as i32 }, key as i32);
                if let Some((ch, key, _)) = before {
                    s.note_off(ch, key);
                }
                if !drums {
                    s.process_midi_message(ch, 0xC0, program as i32, 0);
                }
                s.note_off(ch, key);
                s.note_on(ch, key, 100);
                e.typed = Some((ch, key, frames));
                e.auditioned = true;
            }
        });
    }

    pub fn status(&self) -> Status {
        let (pos, playing, counting) = self.with(|e| (e.pos, e.playing, e.count_in.is_some()));
        self.pos.store(pos.to_bits(), Ordering::Relaxed);
        self.playing.store(playing, Ordering::Relaxed);
        Status {
            pos_ms: pos,
            playing,
            counting_in: counting,
        }
    }
}

#[cfg(test)]
impl Player {
    /// Renders `frames` frames as the sound output would (for tests).
    fn render_offline(&self, frames: usize) -> (Vec<f32>, f64) {
        self.with(|e| {
            let mut out = Vec::new();
            let mut left = frames;
            while left > 0 {
                let n = left.min(1024);
                e.render(n);
                out.extend_from_slice(&e.left[..n]);
                left -= n;
            }
            (out, e.pos)
        })
    }
}

impl Default for Player {
    fn default() -> Self {
        Player::new()
    }
}

/// The built-in SoundFont ([`crate::builtin_font`]), made the first time
/// it is asked for.
pub fn builtin_soundfont() -> Arc<SoundFont> {
    static FONT: std::sync::OnceLock<Arc<SoundFont>> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        let bytes = crate::builtin_font::sf2();
        Arc::new(SoundFont::new(&mut &bytes[..]).expect("the built-in SoundFont loads"))
    })
    .clone()
}

/// Loads a SoundFont (SF2): the file at `path`, or the built-in one for its
/// name ([`crate::settings::is_builtin_soundfont`]).
pub fn load_soundfont(path: &std::path::Path) -> Result<Arc<SoundFont>> {
    if crate::settings::is_builtin_soundfont(path) {
        return Ok(builtin_soundfont());
    }
    let f = std::fs::File::open(path).map_err(|e| anyhow!("can't open {}: {e}", path.display()))?;
    let mut r = std::io::BufReader::new(f);
    let font = SoundFont::new(&mut r)
        .map_err(|e| anyhow!("{} is not a usable SoundFont: {e:?}", path.display()))?;
    Ok(Arc::new(font))
}

/// Loads a SoundFont from its bytes (Android hands over files that way).
pub fn soundfont_from_bytes(data: &[u8]) -> Result<Arc<SoundFont>> {
    let mut r = std::io::Cursor::new(data);
    let font = SoundFont::new(&mut r).map_err(|e| anyhow!("not a usable SoundFont: {e:?}"))?;
    Ok(Arc::new(font))
}

fn open_stream(
    engine: Arc<Mutex<Engine>>,
    _pos: Arc<AtomicU64>,
    _playing: Arc<AtomicBool>,
) -> Result<cpal::Stream> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| anyhow!("no output device"))?;
    let config = device.default_output_config()?;
    let rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    {
        let mut e = engine.lock().unwrap();
        e.rate = rate;
    }
    let err = |e| log::warn!("sound output: {e}");
    // Renders `frames` frames, handing each (frame, left, right) to `out`.
    let fill = move |out: &mut dyn FnMut(usize, f32, f32), frames: usize| {
        let mut e = engine.lock().unwrap_or_else(|p| p.into_inner());
        const CHUNK: usize = 1024;
        let mut done = 0;
        while done < frames {
            if e.buffered == 0 {
                e.render(CHUNK);
                e.buffered = CHUNK;
            }
            let start = CHUNK - e.buffered;
            let take = e.buffered.min(frames - done);
            let vol = e.volume;
            for i in 0..take {
                out(done + i, e.left[start + i] * vol, e.right[start + i] * vol);
            }
            e.buffered -= take;
            done += take;
        }
    };
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config.into(),
            move |data: &mut [f32], _| {
                let frames = data.len() / channels;
                data.fill(0.0);
                fill(
                    &mut |i, l, r| {
                        data[i * channels] = l;
                        if channels > 1 {
                            data[i * channels + 1] = r;
                        }
                    },
                    frames,
                );
            },
            err,
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config.into(),
            move |data: &mut [i16], _| {
                let frames = data.len() / channels;
                data.fill(0);
                let q = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0) as i16;
                fill(
                    &mut |i, l, r| {
                        data[i * channels] = q(l);
                        if channels > 1 {
                            data[i * channels + 1] = q(r);
                        }
                    },
                    frames,
                );
            },
            err,
            None,
        )?,
        f => return Err(anyhow!("unsupported sample format {f:?}")),
    };
    stream.play()?;
    Ok(stream)
}

/// The metronome's clicks for a performance: each beat of each bar as
/// played, the first of each bar accented.
pub fn clicks(doc: &tablature::doc::Document, perf: &Performance) -> Vec<(f64, bool)> {
    let mut out = Vec::new();
    for b in &perf.bars {
        let sig = doc.measures[b.measure].sig;
        let n = tablature::meter::beats_in(sig).max(1);
        for k in 0..n {
            out.push((
                b.start_ms + (b.end_ms - b.start_ms) * k as f64 / n as f64,
                k == 0,
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tablature::doc::{perform, Beat, Document, Duration, Note};

    #[test]
    fn plays_through_a_soundfont_at_any_speed() {
        let path = std::path::Path::new("/usr/share/sounds/sf2/TimGM6mb.sf2");
        if !path.exists() {
            eprintln!("no test SoundFont; skipped");
            return;
        }
        let mut d = Document::new();
        d.tracks[0].bars[0].voices[0] = vec![Beat {
            dur: Duration::new(1),
            notes: vec![Note::new(0, 0)],
            ..Default::default()
        }];
        let perf = perform(&d);
        let p = Player::new();
        p.set_soundfont(Some(load_soundfont(path).unwrap()));
        p.load(&perf, &clicks(&d, &perf));
        p.play();
        let rate = p.with(|e| e.rate) as usize;
        let (a, pos) = p.render_offline(rate / 2);
        assert!(a.iter().any(|s| s.abs() > 0.001), "silent");
        assert!((pos - 500.0).abs() < 5.0, "{pos}");
        p.set_speed(0.5);
        let (_, pos2) = p.render_offline(rate / 2);
        assert!((pos2 - 750.0).abs() < 5.0, "{pos2}");
        // Muted: no new notes.
        p.seek(0.0);
        p.set_audible(vec![false]);
        let (b, _) = p.render_offline(rate / 4);
        assert!(b.iter().all(|s| s.abs() < 0.001));
    }

    #[test]
    fn a_typed_note_is_let_go() {
        let p = Player::new();
        p.set_soundfont(Some(builtin_soundfont()));
        // A drawbar organ, which sounds for as long as it is held.
        p.audition(0, 16, 60, false);
        let rate = p.with(|e| e.rate) as usize;
        let (a, _) = p.render_offline(rate / 5);
        assert!(a.iter().any(|s| s.abs() > 0.001), "silent");
        p.render_offline(rate * 4);
        assert!(p.with(|e| e.typed.is_none()));
        let (b, _) = p.render_offline(rate / 5);
        assert!(b.iter().all(|s| s.abs() < 0.001), "still sounding");
    }

    #[test]
    fn counts_in_the_bars_beats() {
        for (sig, beats) in [((3, 4), 3), ((4, 4), 4), ((6, 8), 2), ((5, 4), 5)] {
            let mut d = Document::new();
            for m in &mut d.measures {
                m.sig = sig;
            }
            d.normalize();
            let perf = perform(&d);
            let p = Player::new();
            p.load(&perf, &clicks(&d, &perf));
            p.set_count_in(true);
            p.play();
            let (n, _, every) = p.with(|e| e.count_in).unwrap();
            assert_eq!(n, beats, "{sig:?}");
            let bar = perf.bars[0].end_ms - perf.bars[0].start_ms;
            assert!((every * n as f64 - bar).abs() < 1.0, "{sig:?}: {every}");
        }
    }

    #[test]
    fn a_typed_note_leaves_the_songs_sounds() {
        let mut d = Document::new();
        d.tracks[0].bars[0].voices[0] = vec![Beat {
            dur: Duration::new(1),
            notes: vec![Note::new(3, 5)],
            ..Default::default()
        }];
        let perf = perform(&d);
        let played = |typed: bool| {
            let p = Player::new();
            p.set_soundfont(Some(builtin_soundfont()));
            p.load(&perf, &[]);
            let rate = p.with(|e| e.rate) as usize;
            // Into the bar, the song's sound set up already.
            p.seek(20.0);
            p.seek(0.5);
            if typed {
                p.audition(perf.channels[0], 16, 60, false);
                p.render_offline(rate);
            }
            p.play();
            p.with(|e| e.next = 0);
            // (Struck again, without what sets its sound.)
            p.with(|e| e.events.retain(|e| matches!(e.msg, Msg::NoteOn { .. })));
            p.with(|e| e.events.iter_mut().for_each(|e| e.ms = 1.0));
            p.render_offline(rate / 4).0
        };
        let (a, b) = (played(false), played(true));
        assert!(a.iter().any(|s| s.abs() > 0.001), "silent");
        let off = a
            .iter()
            .zip(&b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(off < 1e-3, "{off}");
    }
}
