//! Unsaved changes, kept on the disk as they are made: the song comes back
//! with them if Tabby ends without asking about them (a crash, a power cut,
//! Android clearing the app away in the background).
//!
//! Each running Tabby has a folder of its own under `recovery/` beside the
//! settings, held by a lock on a file in it that goes when Tabby does,
//! however it ends. In it are the song as it is (`song.zip`: the document
//! whole, where it was opened from, the cursor's place) and the game music
//! it came with, which is written once. The song's own file is never touched:
//! only saving writes that. Once the song is saved, or its changes are given
//! up, the copy goes.

use std::fs::{self, File, TryLockError};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tablature::doc::Document;

use crate::files;
use crate::original::Original;

/// Written once nothing has changed for this long...
const QUIET: Duration = Duration::from_secs(2);
/// ...or, changing all the while, this long after the first change.
const AT_MOST: Duration = Duration::from_secs(10);
/// Running this long, the song brought back isn't what ends Tabby.
const SETTLED: Duration = Duration::from_secs(10);
/// How many times in a row a song is brought back without Tabby settling.
const TRIES: u32 = 3;
/// The most Tabbys with a folder each.
const SLOTS: usize = 32;

const SONG: &str = "song.zip";
const ENTRY: &str = "song.json";
const ASIDE: &str = "set-aside.zip";
const COUNT: &str = "tries";

/// A song with changes not saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unsaved {
    /// As in [`crate::Session`].
    pub path: Option<PathBuf>,
    pub imported_from: Option<PathBuf>,
    pub imported_sub: Option<u32>,
    /// Where the cursor is.
    pub track: usize,
    pub measure: usize,
    pub doc: Document,
    #[serde(skip)]
    pub original: Option<Original>,
    /// The file beside it holding the game music.
    #[serde(default)]
    music: Option<String>,
}

impl Unsaved {
    pub fn new(doc: Document) -> Unsaved {
        Unsaved {
            path: None,
            imported_from: None,
            imported_sub: None,
            track: 0,
            measure: 0,
            doc,
            original: None,
            music: None,
        }
    }

    fn to_zip(&self) -> Result<Vec<u8>> {
        let mut s = self.clone();
        // (A name that isn't Unicode can't be written: the song still is.)
        for p in [&mut s.path, &mut s.imported_from] {
            if p.as_ref().is_some_and(|p| p.to_str().is_none()) {
                *p = None;
            }
        }
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let how = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        w.start_file(ENTRY, how)?;
        w.write_all(&serde_json::to_vec(&s)?)?;
        Ok(w.finish()?.into_inner())
    }

    fn read(slot: &Path) -> Result<Unsaved> {
        let bytes = fs::read(slot.join(SONG))?;
        let mut json = Vec::new();
        zip::ZipArchive::new(Cursor::new(bytes))?
            .by_name(ENTRY)?
            .read_to_end(&mut json)?;
        let mut s: Unsaved = serde_json::from_slice(&json)?;
        s.original = s
            .music
            .as_ref()
            .filter(|n| is_music(n))
            .and_then(|n| fs::read(slot.join(n)).ok())
            .and_then(|b| Original::from_zip(&b));
        Ok(s)
    }
}

fn is_music(name: &str) -> bool {
    name.starts_with("music-") && name.ends_with(".zip") && !name.contains(['/', '\\', ':'])
}

enum Job {
    Keep(Box<Unsaved>),
    Clear,
    /// Says when what was asked before it is done.
    Done(Sender<()>),
}

/// This Tabby's folder, and what is in it.
pub struct Recovery {
    slot: PathBuf,
    jobs: Option<Sender<Job>>,
    worker: Option<JoinHandle<()>>,
    /// The song (and its changes) in the copy; None: there is no copy.
    kept: Option<(u64, u64)>,
    /// The changes seen last, when, and when the first of those not in the
    /// copy came.
    seen: Option<((u64, u64), Instant, Instant)>,
    /// When a song was brought back, until Tabby has settled with it.
    brought: Option<Instant>,
    /// Locked for as long as Tabby runs.
    _lock: Option<File>,
}

impl Recovery {
    /// Takes a folder in `dir`: one a Tabby now gone has left a song in (the
    /// newest), or a free one. The song, if there is one, stays there until
    /// it is saved or given up.
    pub fn start(dir: &Path) -> Result<(Recovery, Option<Unsaved>)> {
        fs::create_dir_all(dir)?;
        let mut free = None;
        let mut left: Option<(std::time::SystemTime, PathBuf, File)> = None;
        for k in 0..SLOTS {
            let slot = dir.join(k.to_string());
            // (A new one only if none there will do.)
            if !slot.is_dir() && (free.is_some() || left.is_some()) {
                continue;
            }
            fs::create_dir_all(&slot)?;
            let Some(lock) = lock(&slot)? else {
                continue;
            };
            match fs::metadata(slot.join(SONG)).and_then(|m| m.modified()) {
                Ok(t) if left.as_ref().is_none_or(|l| t > l.0) => left = Some((t, slot, lock)),
                Ok(_) => {}
                Err(_) if free.is_none() => free = Some((slot, lock)),
                Err(_) => {}
            }
        }
        let mut song = None;
        if let Some((_, slot, lock)) = left {
            song = bring_back(&slot);
            free = Some((slot, lock));
        }
        let Some((slot, lock)) = free else {
            anyhow::bail!("too many are running");
        };
        let (jobs, rx) = mpsc::channel();
        let (at, music) = (
            slot.clone(),
            song.as_ref()
                .and_then(|s| s.original.clone().zip(s.music.clone())),
        );
        let worker = std::thread::Builder::new()
            .name("recovery".into())
            .spawn(move || work(&at, &rx, music))?;
        let recovery = Recovery {
            slot,
            jobs: Some(jobs),
            worker: Some(worker),
            kept: None,
            seen: None,
            brought: song.is_some().then(Instant::now),
            _lock: Some(lock),
        };
        Ok((recovery, song))
    }

    /// The copy is of the song as it is now (just brought back).
    pub fn is_of(&mut self, now: (u64, u64)) {
        self.kept = Some(now);
    }

    /// Whether the song, `now` (which song, which of its changes), is to be
    /// written: a while after it changed, or `at_once`.
    pub fn due(&mut self, now: (u64, u64), at_once: bool) -> bool {
        self.settle(at_once);
        self.due_at(now, Instant::now()) || (at_once && self.kept != Some(now))
    }

    fn due_at(&mut self, now: (u64, u64), t: Instant) -> bool {
        if self.kept == Some(now) {
            self.seen = None;
            return false;
        }
        let (_, last, first) = match self.seen {
            Some(s) if s.0 == now => s,
            Some(s) => (now, t, s.2),
            None => (now, t, t),
        };
        self.seen = Some((now, last, first));
        t - last >= QUIET || t - first >= AT_MOST
    }

    /// Writes the copy, in the background.
    pub fn keep(&mut self, now: (u64, u64), song: Unsaved) {
        self.kept = Some(now);
        self.seen = None;
        self.ask(Job::Keep(Box::new(song)));
    }

    /// Nothing is unsaved: the copy goes, if there is one.
    pub fn clear(&mut self) {
        self.seen = None;
        if self.kept.take().is_some() {
            self.settle(true);
            self.ask(Job::Clear);
        }
    }

    /// Waits for what was asked to be done, `at_most` this long.
    pub fn wait(&self, at_most: Duration) {
        let (tx, rx) = mpsc::channel();
        self.ask(Job::Done(tx));
        let _ = rx.recv_timeout(at_most);
    }

    fn ask(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    /// The song brought back hasn't ended Tabby.
    fn settle(&mut self, at_once: bool) {
        if self
            .brought
            .is_some_and(|t| at_once || t.elapsed() >= SETTLED)
        {
            self.brought = None;
            let _ = fs::remove_file(self.slot.join(COUNT));
        }
    }
}

impl Drop for Recovery {
    /// What was asked is done before the folder is let go.
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

/// Locks the folder; None when another Tabby has it.
fn lock(slot: &Path) -> Result<Option<File>> {
    let f = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(slot.join("lock"))?;
    Ok(match f.try_lock() {
        Ok(()) => Some(f),
        Err(TryLockError::WouldBlock) => None,
        // (No locks there: on Android, where only one runs.)
        Err(TryLockError::Error(_)) => Some(f),
    })
}

/// The song left in the folder. One that Tabby has ended with time after
/// time, or that can't be read, is put aside, or Tabby would never start.
fn bring_back(slot: &Path) -> Option<Unsaved> {
    let count = slot.join(COUNT);
    let tries = fs::read_to_string(&count)
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let song = if tries >= TRIES {
        Err(anyhow::anyhow!("Tabby didn't last with it, {tries} times"))
    } else {
        let _ = fs::write(&count, (tries + 1).to_string());
        Unsaved::read(slot)
    };
    match song {
        Ok(s) => Some(s),
        Err(e) => {
            log::warn!("unsaved changes in {} put aside: {e}", slot.display());
            let _ = fs::rename(slot.join(SONG), slot.join(ASIDE));
            let _ = fs::remove_file(&count);
            None
        }
    }
}

/// Writes what is asked for, in order (of several waiting, only the last
/// matters). `music` is the game music there already, and its file.
fn work(slot: &Path, jobs: &Receiver<Job>, mut music: Option<(Original, String)>) {
    while let Ok(first) = jobs.recv() {
        let (mut last, mut done) = (None, Vec::new());
        for job in std::iter::once(first).chain(jobs.try_iter()) {
            match job {
                Job::Done(tx) => done.push(tx),
                job => last = Some(job),
            }
        }
        let r = match last {
            Some(Job::Keep(song)) => write(slot, *song, &mut music),
            Some(Job::Clear) => {
                music = None;
                let gone = fs::remove_file(slot.join(SONG));
                sweep(slot, None);
                gone.map_err(Into::into)
            }
            _ => Ok(()),
        };
        if let Err(e) = r {
            log::warn!("the unsaved changes' copy in {}: {e}", slot.display());
        }
        for tx in done {
            let _ = tx.send(());
        }
    }
}

fn write(slot: &Path, mut song: Unsaved, music: &mut Option<(Original, String)>) -> Result<()> {
    if music.as_ref().map(|m| &m.0) != song.original.as_ref() {
        // Under another name: the song there now may still need the old one.
        let was = music.take();
        if let Some(o) = &song.original {
            let n = was
                .and_then(|m| {
                    m.1.strip_prefix("music-")?
                        .strip_suffix(".zip")?
                        .parse()
                        .ok()
                })
                .map_or(0u32, |n: u32| n.wrapping_add(1));
            let name = format!("music-{n}.zip");
            files::write_surely(&slot.join(&name), &o.to_zip()?)?;
            *music = Some((o.clone(), name));
        }
    }
    song.music = music.as_ref().map(|m| m.1.clone());
    files::write_surely(&slot.join(SONG), &song.to_zip()?)?;
    sweep(slot, song.music.as_deref());
    Ok(())
}

/// Clears away game music but `keep`.
fn sweep(slot: &Path, keep: Option<&str>) {
    for f in fs::read_dir(slot).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if is_music(&name) && Some(name.as_str()) != keep {
            let _ = fs::remove_file(f.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use crate::Session;
    use std::sync::Arc;
    use tablature::doc::{
        Bar, Beat, Bend, Duration as Length, Grace, Harmonic, Note, Slide, Stroke, Technique, Track,
    };

    /// A song with something in every place.
    fn rich() -> Document {
        let mut d = Document::new();
        d.info.title = "Tëst".into();
        d.info.notice = "Mine".into();
        d.tempo = 133.7;
        d.format = "Guitar Pro 5".into();
        let h = &mut d.measures[0];
        h.tempo = Some(90.25);
        (h.repeat_open, h.repeat_close, h.endings) = (true, 2, 5);
        (h.key, h.minor, h.swing) = (-3, true, true);
        h.marker = Some("Verse".into());
        let mut n = Note::new(4, 7);
        n.velocity = 101;
        n.fx.ghost = true;
        n.fx.slide = Slide::OutDown;
        n.fx.harmonic = Harmonic::Pinch;
        n.fx.bend = Some(Bend::up_release(100));
        n.fx.trill = Some((9, 16));
        n.fx.tremolo = Some(32);
        n.fx.left_finger = 2;
        n.fx.grace = Some(Grace {
            fret: 5,
            base: 32,
            dead: false,
            on_beat: true,
            transition: 1,
        });
        let mut b = Beat {
            dur: Length::new(2).dotted(1),
            notes: vec![Note::new(3, 0), n],
            text: Some("slowly".into()),
            ..Default::default()
        };
        b.fx.stroke = Stroke::Up;
        b.fx.pick = 1;
        b.fx.technique = Technique::Slap;
        b.fx.fade_in = true;
        b.fx.tremolo_bar = Some(Bend::release(-50));
        b.fx.chord = Some("Em7".into());
        let tied = Beat {
            dur: Length::new(8).tuplet(3, 2),
            notes: vec![Note {
                tie: true,
                ..Note::new(3, 0)
            }],
            ..Default::default()
        };
        d.tracks[0].bars = vec![Bar {
            voices: vec![vec![b, tied], vec![Beat::rest(Length::new(1))]],
        }];
        let mut bass = Track::bass("Bass");
        (bass.mute, bass.solo, bass.frets, bass.capo) = (true, true, 20, 2);
        (bass.color, bass.volume, bass.pan) = ((1, 2, 3), 33, 12);
        bass.bars = vec![Bar::default()];
        d.tracks.push(bass);
        d
    }

    /// What this version wrote is read by every later one: Tabby may be
    /// updated between ending and starting again. (A copy as version 1 wrote
    /// it: never change it. Fields added since read as unset.)
    #[test]
    fn reads_the_first_versions_copies() {
        let s: Unsaved = serde_json::from_str(include_str!("../testdata/unsaved-1.json")).unwrap();
        let mut want = Unsaved::new(rich());
        want.path = Some("/music/song.gp5".into());
        (want.track, want.measure) = (1, 0);
        want.music = Some("music-3.zip".into());
        assert_eq!(s, want);
        // And now's the same, written and read.
        let now = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Unsaved>(&now).unwrap(), s);
    }

    fn session(dir: &Path) -> (Session, Option<String>) {
        let mut s = Session::new(Settings::default());
        let told = s.recover(dir);
        (s, told)
    }

    fn copies(dir: &Path) -> usize {
        let slots = fs::read_dir(dir).unwrap().flatten();
        slots.filter(|s| s.path().join(SONG).exists()).count()
    }

    #[test]
    fn a_song_comes_back_after_a_crash() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("recovery");
        let music = Original {
            sub: Some(4),
            files: vec![("tune.nsf".into(), Arc::new(vec![7; 5000]))],
        };
        let doc = {
            let (mut s, told) = session(&dir);
            assert_eq!(told, None);
            // Nothing is kept while nothing is unsaved.
            s.keep_unsaved_now();
            assert_eq!(copies(&dir), 0);
            s.load(rich(), Some(music.clone()));
            s.path = Some(tmp.path().join("song.gp5"));
            s.editor.cursor.track = 1;
            s.editor.set_info("title", "Changed");
            s.keep_unsaved_now();
            assert_eq!(copies(&dir), 1);
            s.editor.set_info("artist", "Me");
            s.keep_unsaved_now();
            s.editor.doc.clone()
            // (Dropped with no word: as good as a crash.)
        };
        {
            let (s, told) = session(&dir);
            assert!(told.unwrap().contains("song.gp5"));
            assert_eq!(s.editor.doc, doc);
            assert!(s.editor.dirty);
            assert_eq!(s.editor.cursor.track, 1);
            assert_eq!(s.path, Some(tmp.path().join("song.gp5")));
            assert_eq!(s.original, Some(music.clone()));
        }
        // It ended again with nothing done: still there. Saved, it is gone.
        let (mut s, told) = session(&dir);
        assert!(told.is_some());
        assert_eq!(s.original, Some(music));
        s.save().unwrap();
        s.keep_unsaved_now();
        assert_eq!(copies(&dir), 0);
        assert!(fs::read_dir(dir.join("0"))
            .unwrap()
            .flatten()
            .all(|f| !is_music(&f.file_name().to_string_lossy())));
        drop(s);
        // Given up on closing: gone too.
        let (mut s, told) = session(&dir);
        assert_eq!(told, None);
        s.editor.set_info("title", "Again");
        s.keep_unsaved_now();
        s.forget_unsaved();
        assert_eq!(copies(&dir), 0);
        assert_eq!(session(&dir).1, None);
    }

    #[test]
    fn each_running_tabby_keeps_its_own() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut a, _) = session(tmp.path());
        a.editor.set_info("title", "A");
        a.keep_unsaved_now();
        // Another beside it doesn't take the song of one still running.
        let (mut b, told) = session(tmp.path());
        assert_eq!(told, None);
        b.editor.set_info("title", "B");
        b.keep_unsaved_now();
        assert_eq!(copies(tmp.path()), 2);
        b.forget_unsaved();
        assert_eq!(copies(tmp.path()), 1);
        drop((a, b));
        let (c, told) = session(tmp.path());
        assert!(told.is_some());
        assert_eq!(c.editor.doc.info.title, "A");
        assert!(!tmp.path().join("2").exists());
    }

    #[test]
    fn a_song_that_ends_tabby_is_put_aside() {
        let tmp = tempfile::tempdir().unwrap();
        {
            let (mut s, _) = session(tmp.path());
            s.editor.set_info("title", "Trouble");
            s.keep_unsaved_now();
        }
        for _ in 0..TRIES {
            assert!(session(tmp.path()).1.is_some());
        }
        assert_eq!(session(tmp.path()).1, None);
        assert!(tmp.path().join("0").join(ASIDE).exists());
        // So is one that can't be read.
        fs::write(tmp.path().join("0").join(SONG), b"nonsense").unwrap();
        assert_eq!(session(tmp.path()).1, None);
        assert_eq!(copies(tmp.path()), 0);
    }

    #[test]
    fn is_written_a_little_after_a_change() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut r, _) = Recovery::start(tmp.path()).unwrap();
        let t = Instant::now();
        let s = Duration::from_secs;
        assert!(!r.due_at((1, 1), t));
        assert!(!r.due_at((1, 1), t + s(1)));
        assert!(!r.due_at((1, 2), t + s(2)));
        assert!(!r.due_at((1, 2), t + s(3)));
        assert!(r.due_at((1, 2), t + s(4)));
        r.keep((1, 2), Unsaved::new(Document::new()));
        assert!(!r.due_at((1, 2), t + s(9)));
        // Changing all the while: every so often.
        let n = (0..30)
            .filter(|&k| r.due_at((1, 3 + k), t + s(10 + k)))
            .count();
        assert_eq!(n, 20);
    }
}
