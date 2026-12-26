//! The original game music played beside the tab: the file decoded (by
//! Chippy's emulators) on a thread of its own, slowed down or sped up to
//! the practice speed at its own pitch (WSOLA time stretching), into a
//! buffer the player takes from in step with the song.
//!
//! The song's clock and the original's run together: the tab was written
//! from the original's notes at the same tempo, so a place in the song (in
//! ms) is the same place in the original. After a seek the player waits
//! (its clock held) until the emulator has caught up.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration as StdDuration;

/// Frames kept ready ahead of the player.
const AHEAD: usize = 12_000;
/// Frames decoded at a time.
const CHUNK: usize = 1024;

#[derive(Default)]
struct State {
    buf: VecDeque<(f32, f32)>,
    /// Decoding from the place last asked for (else the player waits).
    ready: bool,
    /// A place to go to (ms), not yet taken by the thread.
    seek: Option<f64>,
    speed: f64,
    stop: bool,
    /// Frames the player went without (it ran dry): dropped when they come,
    /// so that the music stays with the song.
    owed: usize,
    /// Why it can't play.
    error: Option<String>,
}

struct Shared {
    st: Mutex<State>,
    cv: Condvar,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// The original music, decoding.
pub struct Feed {
    shared: Arc<Shared>,
}

impl Feed {
    /// Starts decoding tune `sub` of the file at `path` at `rate` frames a
    /// second, from the start.
    pub fn start(path: PathBuf, sub: Option<u32>, rate: u32) -> Feed {
        let shared = Arc::new(Shared {
            st: Mutex::new(State {
                seek: Some(0.0),
                speed: 1.0,
                ..Default::default()
            }),
            cv: Condvar::new(),
        });
        let s = shared.clone();
        std::thread::Builder::new()
            .name("tabby-original".into())
            .spawn(move || run(s, path, sub, rate.max(8000)))
            .ok();
        Feed { shared }
    }

    /// Goes to `ms` (what was decoded is dropped; the player waits).
    pub fn seek(&self, ms: f64) {
        let mut st = self.shared.lock();
        st.buf.clear();
        st.ready = false;
        st.owed = 0;
        st.seek = Some(ms.max(0.0));
        self.shared.cv.notify_all();
    }

    /// Plays at `speed` from `ms` on.
    pub fn set_speed(&self, speed: f64, ms: f64) {
        {
            let mut st = self.shared.lock();
            if (st.speed - speed).abs() < 1e-9 {
                return;
            }
            st.speed = speed;
        }
        self.seek(ms);
    }

    /// Whether the player can go on (decoding from where it is).
    pub fn ready(&self) -> bool {
        let st = self.shared.lock();
        st.ready || st.error.is_some()
    }

    pub fn error(&self) -> Option<String> {
        self.shared.lock().error.clone()
    }

    /// Adds the next frames into `left` and `right` (scaled by `gain`);
    /// false (nothing added) while it is catching up after a seek.
    pub fn mix(&self, left: &mut [f32], right: &mut [f32], gain: f32) -> bool {
        let mut st = self.shared.lock();
        if !st.ready {
            return st.error.is_some();
        }
        let frames = left.len().min(right.len());
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            match st.buf.pop_front() {
                Some((a, b)) => {
                    *l += a * gain;
                    *r += b * gain;
                }
                None => {
                    // It fell behind (a slow machine): the player waits for
                    // it as after a seek, rather than going on without it.
                    st.ready = false;
                    st.owed += frames - i;
                    break;
                }
            }
        }
        self.shared.cv.notify_all();
        true
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.cv.notify_all();
    }
}

#[cfg(feature = "import")]
fn open(
    path: PathBuf,
    sub: Option<u32>,
    rate: u32,
) -> anyhow::Result<Box<dyn chippy_core::decode::Decoder>> {
    use chippy_core::decode::{open_decoder, DecodeOptions};
    let opts = DecodeOptions {
        sample_rate: rate,
        // Played as long as the tab goes on (the tab ends it).
        default_length_ms: 30 * 60_000,
        fade_ms: 0,
        loops: 8.0,
        ..Default::default()
    };
    let t = chippy_core::TrackRef {
        loc: chippy_core::Location::Fs(path),
        sub,
    };
    open_decoder(&t, &opts)
}

#[cfg(not(feature = "import"))]
fn open(_: PathBuf, _: Option<u32>, _: u32) -> anyhow::Result<Box<dyn Source>> {
    Err(anyhow::anyhow!("this build of Tabby can't play game music"))
}

/// What a decoder does, for builds without one.
#[cfg(not(feature = "import"))]
trait Source: Send {
    fn sample_rate(&self) -> u32;
    fn read(&mut self, out: &mut [f32]) -> anyhow::Result<usize>;
    fn seek_step(&mut self, ms: u64) -> anyhow::Result<bool>;
}

fn run(shared: Arc<Shared>, path: PathBuf, sub: Option<u32>, rate: u32) {
    let mut dec = match open(path, sub, rate) {
        Ok(d) => d,
        Err(e) => {
            log::warn!("the original music can't be played: {e}");
            shared.lock().error = Some(e.to_string());
            return;
        }
    };
    let src_rate = dec.sample_rate().max(8000);
    let mut stretch = Stretch::default();
    let mut resample = Resample::new(src_rate, rate);
    let mut raw = vec![0.0f32; CHUNK * 2];
    let mut frames: Vec<f32> = Vec::with_capacity(CHUNK * 4);
    let mut out: Vec<f32> = Vec::with_capacity(CHUNK * 8);
    let mut ended = false;
    loop {
        let speed;
        {
            let mut st = shared.lock();
            if st.stop {
                return;
            }
            if let Some(ms) = st.seek.take() {
                drop(st);
                stretch = Stretch::default();
                resample = Resample::new(src_rate, rate);
                ended = false;
                // Emulators get there by playing up to it: a bit at a
                // time, so a newer seek can take over.
                loop {
                    match dec.seek_step(ms as u64) {
                        Ok(true) => break,
                        Ok(false) => {
                            let st = shared.lock();
                            if st.seek.is_some() || st.stop {
                                break;
                            }
                        }
                        Err(e) => {
                            log::warn!("original music: {e}");
                            break;
                        }
                    }
                }
                continue;
            }
            if st.buf.len() >= AHEAD {
                let _ = shared
                    .cv
                    .wait_timeout(st, StdDuration::from_millis(20))
                    .map(|_| ());
                continue;
            }
            speed = st.speed;
        }
        let n = if ended {
            0
        } else {
            match dec.read(&mut raw) {
                Ok(n) => n,
                Err(e) => {
                    log::warn!("original music: {e}");
                    0
                }
            }
        };
        frames.clear();
        if n == 0 {
            // Past its end: silence while the tab goes on.
            ended = true;
            frames.resize(CHUNK * 2, 0.0);
        } else {
            resample.run(&raw[..n * 2], &mut frames);
        }
        out.clear();
        stretch.run(&frames, speed, &mut out);
        let mut st = shared.lock();
        if st.seek.is_some() {
            continue;
        }
        let late = st.owed.min(out.len() / 2);
        st.owed -= late;
        st.buf.extend(
            out.as_chunks::<2>()
                .0
                .iter()
                .skip(late)
                .map(|f| (f[0], f[1])),
        );
        if st.buf.len() >= 2048 || ended {
            st.ready = true;
        }
    }
}

/// Linear resampling of stereo frames (for decoders that keep their own
/// rate).
struct Resample {
    step: f64,
    pos: f64,
    last: (f32, f32),
}

impl Resample {
    fn new(from: u32, to: u32) -> Resample {
        Resample {
            step: from as f64 / to as f64,
            pos: 0.0,
            last: (0.0, 0.0),
        }
    }

    fn run(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if (self.step - 1.0).abs() < 1e-9 {
            out.extend_from_slice(input);
            return;
        }
        let n = input.len() / 2;
        let at = |i: isize| -> (f32, f32) {
            if i < 0 {
                self.last
            } else {
                (input[i as usize * 2], input[i as usize * 2 + 1])
            }
        };
        // `pos` is relative to the frame before this input (-1).
        while self.pos < n as f64 {
            let i = self.pos.floor() as isize - 1;
            let f = (self.pos - self.pos.floor()) as f32;
            let (a, b) = (at(i), at(i + 1));
            out.push(a.0 + (b.0 - a.0) * f);
            out.push(a.1 + (b.1 - a.1) * f);
            self.pos += self.step;
        }
        self.pos -= n as f64;
        if n > 0 {
            self.last = at(n as isize - 1);
        }
    }
}

/// WSOLA: the music slower or faster, keeping its pitch. Grains of the
/// input, each the one nearest where it should be that best continues
/// the last, overlapped under Hann windows.
#[derive(Default)]
struct Stretch {
    /// Input not yet used (stereo frames, interleaved).
    inp: Vec<f32>,
    /// Where the next grain should come from, in frames of `inp`.
    ana: f64,
    /// Where the last grain's natural continuation starts.
    prev: Option<usize>,
    /// The windowed grains overlapping, not yet sent out.
    acc: Vec<f32>,
}

const GRAIN: usize = 2048;
const HOP: usize = GRAIN / 2;
const SEARCH: usize = 384;

impl Stretch {
    fn run(&mut self, input: &[f32], speed: f64, out: &mut Vec<f32>) {
        if (speed - 1.0).abs() < 1e-6 && self.prev.is_none() {
            out.extend_from_slice(input);
            return;
        }
        if self.acc.is_empty() {
            self.acc = vec![0.0; GRAIN * 2];
        }
        self.inp.extend_from_slice(input);
        let frames = |v: &Vec<f32>| v.len() / 2;
        loop {
            let nominal = self.ana.round().max(0.0) as usize;
            let lo = nominal.saturating_sub(SEARCH);
            let hi = nominal + SEARCH;
            if hi + GRAIN > frames(&self.inp) {
                break;
            }
            let p = match self.prev {
                Some(target) if target + HOP <= frames(&self.inp) => {
                    let inp = &self.inp;
                    let mono = |i: usize| inp[i * 2] + inp[i * 2 + 1];
                    let mut best = (f32::MIN, nominal);
                    let mut c = lo;
                    while c <= hi {
                        let mut sum = 0.0;
                        let mut i = 0;
                        while i < HOP {
                            sum += mono(c + i) * mono(target + i);
                            i += 4;
                        }
                        if sum > best.0 {
                            best = (sum, c);
                        }
                        c += 4;
                    }
                    best.1
                }
                _ => nominal,
            };
            for i in 0..GRAIN {
                let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / GRAIN as f32).cos();
                self.acc[i * 2] += self.inp[(p + i) * 2] * w;
                self.acc[i * 2 + 1] += self.inp[(p + i) * 2 + 1] * w;
            }
            out.extend_from_slice(&self.acc[..HOP * 2]);
            self.acc.copy_within(HOP * 2.., 0);
            for v in &mut self.acc[(GRAIN - HOP) * 2..] {
                *v = 0.0;
            }
            self.ana += HOP as f64 * speed;
            // What is behind both the next search and the last grain's
            // continuation is let go of.
            let cut = (self.ana.floor() as usize)
                .saturating_sub(SEARCH)
                .min(p + HOP);
            self.inp.drain(..cut * 2);
            self.ana -= cut as f64;
            self.prev = Some(p + HOP - cut);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let v = (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5;
                [v, v]
            })
            .collect()
    }

    #[test]
    fn stretches_to_the_speed() {
        for speed in [0.5, 0.75, 1.25] {
            let mut s = Stretch::default();
            let mut out = Vec::new();
            let input = tone(48_000 * 2);
            for c in input.chunks(2048) {
                s.run(c, speed, &mut out);
            }
            let got = out.len() as f64 / 2.0;
            let want = 96_000.0 / speed;
            assert!((got - want).abs() < want * 0.03, "{speed}: {got} vs {want}");
            // Still a tone, not clicks: no jumps bigger than a sine's.
            let mid = &out[20_000..out.len() - 20_000];
            let frames = mid.as_chunks::<2>().0;
            let jump = frames
                .iter()
                .zip(frames.iter().skip(1))
                .map(|(a, b)| (a[0] - b[0]).abs())
                .fold(0.0, f32::max);
            assert!(jump < 0.12, "{speed}: {jump}");
        }
    }

    #[test]
    fn running_dry_holds_the_song() {
        let feed = Feed {
            shared: Arc::new(Shared {
                st: Mutex::new(State {
                    buf: [(1.0, 1.0); 40].into(),
                    ready: true,
                    ..Default::default()
                }),
                cv: Condvar::new(),
            }),
        };
        let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
        assert!(feed.mix(&mut l, &mut r, 1.0));
        assert_eq!(l.iter().sum::<f32>(), 40.0);
        // The song waits until there is more, and those missed are owed.
        assert!(!feed.ready());
        assert_eq!(feed.shared.lock().owed, 24);
        assert!(!feed.mix(&mut l, &mut r, 1.0));
        feed.seek(0.0);
        assert_eq!(feed.shared.lock().owed, 0);
    }

    #[test]
    fn resamples() {
        let mut r = Resample::new(44_100, 48_000);
        let mut out = Vec::new();
        for c in tone(44_100).chunks(1000) {
            r.run(c, &mut out);
        }
        let n = out.len() / 2;
        assert!((n as i64 - 48_000).abs() < 4, "{n}");
    }
}
