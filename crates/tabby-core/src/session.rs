//! Everything an open Tabby window works with, whatever draws it: the
//! editor and its document, where it was opened from, the player and how
//! it plays (speed, loop, metronome), and the settings. The desktop app
//! and the Android app drive the same session.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use tablature::doc::{perform, Document, Performance};

use crate::editor::{Cursor, Editor, NoteRef};
use crate::files::{self, Kind};
use crate::original::Original;
use crate::player::{self, Player};
use crate::recovery::{Recovery, Unsaved};
use crate::settings::{LastSong, Settings};

/// The speeds offered for practice, as fractions of the written tempo.
pub const SPEEDS: [f64; 11] = [0.25, 0.4, 0.5, 0.6, 0.7, 0.75, 0.8, 0.9, 1.0, 1.25, 1.5];

/// Where a box of text being typed in belongs: the cursor, and what was
/// selected.
#[derive(Clone, Debug)]
struct Place {
    cursor: Cursor,
    selection: Option<(usize, usize)>,
    picked: Vec<NoteRef>,
    /// The song's tracks and bars: with others now, the place may be gone.
    size: (usize, usize),
}

pub struct Session {
    pub editor: Editor,
    pub player: Player,
    pub settings: Settings,
    /// The file the document came from (opened or saved to).
    pub path: Option<PathBuf>,
    /// The file it was imported from (a MIDI file or chiptune), shown in
    /// the title until saved as tab.
    pub imported_from: Option<PathBuf>,
    /// Which of its tunes was imported (a file holding several).
    pub imported_sub: Option<u32>,
    pub perf: Performance,
    /// The editor generation the performance was made for.
    perf_generation: u64,
    /// The metronome's clicks in it.
    clicks: Vec<(f64, bool)>,
    /// Counts the songs opened, imported and begun, to tell whether it is
    /// still the same one.
    pub song: u64,
    /// The boxes of text being typed in, and where each belongs (None: to a
    /// song no longer open).
    typing: Vec<(String, Option<Place>)>,
    /// The practice speed (1 as written).
    pub speed: f64,
    /// Loop the selected bars while playing.
    pub looping: bool,
    /// Follow the playhead with the cursor while playing.
    pub follow: bool,
    /// The name of the SoundFont in use, or why there is none.
    pub soundfont_name: String,
    /// The game music the song came from, played beside it and saved in
    /// it (GP5, MXL).
    pub original: Option<Original>,
    /// A warning about the file just opened (its extension is wrong for
    /// what it holds), for the window to show and take.
    pub warning: Option<String>,
    /// Where unsaved changes are kept (see [`Session::recover`]).
    recovery: Option<Recovery>,
}

impl Session {
    pub fn new(settings: Settings) -> Session {
        let player = Player::new();
        player.set_volume(settings.volume);
        player.set_metronome(settings.metronome);
        player.set_count_in(settings.count_in);
        let mut s = Session {
            editor: Editor::default(),
            player,
            settings,
            path: None,
            imported_from: None,
            imported_sub: None,
            perf: Performance::default(),
            perf_generation: 0,
            clicks: Vec::new(),
            song: 0,
            typing: Vec::new(),
            speed: 1.0,
            looping: false,
            follow: true,
            soundfont_name: String::new(),
            original: None,
            warning: None,
            recovery: None,
        };
        s.player.set_source(s.settings.sound);
        s.load_soundfont();
        s.refresh();
        s
    }

    /// The window's title: the song, its file, and whether it's changed.
    pub fn title(&self) -> String {
        let d = &self.editor.doc;
        let name = match (&self.path, &self.imported_from) {
            (Some(p), _) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            (None, Some(p)) => {
                let zip = files::in_archive(p)
                    .and_then(|(a, _)| a.file_name().map(|n| n.to_string_lossy().into_owned()));
                let how = match (files::kind(p), zip) {
                    (Kind::Import, _) => "imported".to_string(),
                    (_, Some(z)) => format!("in {z}: save as to keep changes"),
                    _ => "read only: save as GP5".to_string(),
                };
                format!(
                    "{} ({how})",
                    p.file_name()
                        .map(|n| n.to_string_lossy())
                        .unwrap_or_default()
                )
            }
            (None, None) => "New song".to_string(),
        };
        let star = if self.editor.dirty { "• " } else { "" };
        if d.info.title.trim().is_empty() {
            format!("{star}{name}")
        } else {
            format!("{star}{} — {name}", d.info.title.trim())
        }
    }

    // ------------------------------------------------------------ files

    /// Opens a tab file, or imports a MIDI file or chiptune (its first
    /// tune; see [`Session::import`] for the others).
    pub fn open(&mut self, path: &Path) -> Result<()> {
        match files::kind(path) {
            Kind::Tab | Kind::ReadOnlyTab => {
                let opened = files::open_checked(path)?;
                self.load(opened.doc, opened.original);
                self.warning = opened.warning;
                // A file Tabby can't write back keeps its name for Save As.
                self.path = files::save_target(Some(path));
                self.imported_from = if self.path.is_none() {
                    Some(path.to_path_buf())
                } else {
                    None
                };
                self.imported_sub = None;
            }
            Kind::Import => return self.import(path, None),
            Kind::Unknown => return Err(anyhow!("Tabby can't open {}", path.display())),
        }
        self.after_load(path);
        Ok(())
    }

    /// Imports tune `sub` of a MIDI file or chiptune as a new document.
    pub fn import(&mut self, path: &Path, sub: Option<u32>) -> Result<()> {
        let (d, original) = files::import_with_original(path, sub)?;
        self.imported(d, original, path, sub);
        self.after_load(path);
        Ok(())
    }

    /// Takes a document imported (perhaps on another thread) from tune
    /// `sub` of `path`.
    pub fn imported(
        &mut self,
        d: Document,
        original: Option<Original>,
        path: &Path,
        sub: Option<u32>,
    ) {
        self.load(d, original);
        self.path = None;
        self.imported_from = Some(path.to_path_buf());
        self.imported_sub = sub;
        self.remember_song(false);
        // Nothing to lose until it is edited: opening another file
        // (or another of its tunes) doesn't ask to save it (the game's
        // music is still there).
        self.editor.dirty = false;
    }

    /// Takes another song in place of the one open.
    pub fn load(&mut self, d: Document, original: Option<Original>) {
        self.editor.load(d);
        self.set_original(original);
        self.song += 1;
        for t in &mut self.typing {
            t.1 = None;
        }
    }

    // ----------------------------------------------------- boxes of text

    fn size(&self) -> (usize, usize) {
        let d = &self.editor.doc;
        (d.tracks.len(), d.measures.len())
    }

    fn place(&self) -> Place {
        let e = &self.editor;
        Place {
            cursor: e.cursor,
            selection: e.selection,
            picked: e.picked.clone(),
            size: self.size(),
        }
    }

    fn go_to(&mut self, p: Place) {
        let e = &mut self.editor;
        e.cursor = p.cursor;
        e.selection = p.selection;
        e.picked = p.picked;
        e.clamp();
    }

    /// A box of text (`field`) is gone into: what is typed there is for
    /// where the cursor is now, wherever it has moved to by the time the
    /// text is handed over (a click on another beat, the playing).
    pub fn start_typing(&mut self, field: &str) {
        self.typing.retain(|t| t.0 != field);
        let here = self.place();
        self.typing.push((field.to_string(), Some(here)));
    }

    /// The box is left, whatever was typed in it handed over.
    pub fn stop_typing(&mut self, field: &str) {
        self.typing.retain(|t| t.0 != field);
    }

    /// Does `f`, which takes the text typed in `field`, where that typing
    /// began ([`Session::start_typing`]; else at the cursor). None, doing
    /// nothing, when the song it was for has gone.
    pub fn typed<R>(&mut self, field: &str, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
        let began = self.typing.iter().position(|t| t.0 == field);
        let there = match began.map(|i| self.typing.remove(i).1) {
            None => return Some(f(self)),
            Some(None) => return None,
            Some(Some(p)) => p,
        };
        if there.size != self.size() {
            return Some(f(self));
        }
        let now = self.place();
        self.go_to(there);
        let r = f(self);
        self.go_to(now);
        Some(r)
    }

    /// Whether the song is tune `sub` of `path`, as imported.
    pub fn is_tune(&self, path: &Path, sub: Option<u32>) -> bool {
        self.path.is_none()
            && self.imported_from.as_deref() == Some(path)
            && self.imported_sub == sub
    }

    fn after_load(&mut self, path: &Path) {
        self.settings.add_recent(path);
        self.remember_song(false);
        self.settings.save();
        self.player.stop();
        self.refresh();
    }

    /// Starts a new song.
    pub fn new_document(&mut self) {
        self.load(Document::new(), None);
        self.path = None;
        self.imported_from = None;
        self.imported_sub = None;
        self.settings.last_song = None;
        self.player.stop();
        self.refresh();
    }

    // --------------------------------------------------- unsaved changes

    /// Keeps a copy of the song's unsaved changes in `dir` from now on, and
    /// brings back a song left there by a Tabby that ended without asking
    /// about them: still unsaved, and of the file it was. What to tell the
    /// user then.
    pub fn recover(&mut self, dir: &Path) -> Option<String> {
        let (mut recovery, song) = match Recovery::start(dir) {
            Ok(r) => r,
            Err(e) => {
                log::warn!("can't keep unsaved changes in {}: {e}", dir.display());
                return None;
            }
        };
        let told = song.map(|song| {
            let place = LastSong {
                path: PathBuf::new(),
                sub: None,
                track: song.track,
                measure: song.measure,
            };
            self.load(song.doc, song.original);
            self.path = song.path;
            self.imported_from = song.imported_from;
            self.imported_sub = song.imported_sub;
            self.editor.dirty = true;
            self.restore_place(&place);
            self.refresh();
            recovery.is_of((self.song, self.editor.generation));
            let file = self.path.as_ref().and_then(|p| p.file_name());
            match file {
                Some(f) => format!(
                    "Brought back the changes to {} that weren't saved",
                    f.to_string_lossy()
                ),
                None => "Brought back the song that wasn't saved".into(),
            }
        });
        self.recovery = Some(recovery);
        told
    }

    /// Keeps the copy of unsaved changes as the song is: written a little
    /// after each change (or `at_once`), gone once nothing is unsaved.
    fn keep_unsaved(&mut self, at_once: bool) {
        let Some(r) = &mut self.recovery else { return };
        if !self.editor.dirty {
            r.clear();
            return;
        }
        let now = (self.song, self.editor.generation);
        if r.due(now, at_once) {
            let mut song = Unsaved::new(self.editor.doc.clone());
            song.path = self.path.clone();
            song.imported_from = self.imported_from.clone();
            song.imported_sub = self.imported_sub;
            song.track = self.editor.cursor.track;
            song.measure = self.editor.cursor.measure;
            song.original = self.original.clone();
            r.keep(now, song);
        }
    }

    /// The app may be ended from here on without a word: what isn't saved is
    /// put on the disk now.
    pub fn keep_unsaved_now(&mut self) {
        self.keep_unsaved(true);
        if let Some(r) = &self.recovery {
            r.wait(std::time::Duration::from_secs(2));
        }
    }

    /// Tabby ends, the user asked about unsaved changes: their copy goes.
    pub fn forget_unsaved(&mut self) {
        if let Some(mut r) = self.recovery.take() {
            r.clear();
        }
    }

    /// Keeps which song is open for next time (see
    /// [`Settings::reopen_last`]): the file it was opened or imported
    /// from, and the cursor's track and bar (`at_cursor`; else its start).
    /// A new song not yet saved is nothing to reopen.
    pub fn remember_song(&mut self, at_cursor: bool) {
        let c = self.editor.cursor;
        let (track, measure) = if at_cursor {
            (c.track, c.measure)
        } else {
            (0, 0)
        };
        self.settings.last_song = match (&self.path, &self.imported_from) {
            (Some(p), _) => Some(LastSong {
                path: p.clone(),
                sub: None,
                track,
                measure,
            }),
            (None, Some(p)) => Some(LastSong {
                path: p.clone(),
                sub: self.imported_sub,
                track,
                measure,
            }),
            (None, None) => None,
        };
    }

    /// The song to reopen at start-up: the one open last time, if Tabby
    /// is to reopen it and its file is still there (on disk, or inside an
    /// archive, where a game's tunes are often kept). Not one on a network
    /// share: starting Tabby shouldn't spin up its disks.
    pub fn song_to_reopen(&self) -> Option<LastSong> {
        if !self.settings.reopen_last {
            return None;
        }
        self.settings
            .last_song
            .clone()
            .filter(|l| !files::is_remote(&l.path) && files::exists(&l.path))
    }

    /// Opens (or imports again) the song open last time, the cursor back on
    /// its bar. (Importing a chiptune is slow: the desktop does that in the
    /// background with [`Session::import`] and doesn't come here.)
    pub fn reopen(&mut self, last: &LastSong) -> Result<()> {
        match files::kind(&last.path) {
            Kind::Import => self.import(&last.path, last.sub)?,
            _ => self.open(&last.path)?,
        }
        self.restore_place(last);
        Ok(())
    }

    /// The cursor on the track and bar it was on last time (as near as the
    /// song has).
    pub fn restore_place(&mut self, last: &LastSong) {
        let doc = &self.editor.doc;
        let track = last.track.min(doc.tracks.len().saturating_sub(1));
        let bars = doc.tracks.get(track).map_or(0, |t| t.bars.len());
        self.editor.cursor = crate::Cursor {
            track,
            measure: last.measure.min(bars.saturating_sub(1)),
            ..crate::Cursor::default()
        };
        self.remember_song(true);
    }

    /// Saves to the file it came from. Errors (asking for a name) when
    /// there is none Tabby can write.
    pub fn save(&mut self) -> Result<()> {
        let Some(p) = self.path.clone() else {
            return Err(anyhow!("choose where to save it"));
        };
        self.save_as(&p)
    }

    pub fn save_as(&mut self, path: &Path) -> Result<()> {
        let path = files::with_extension(path);
        files::save_with_original(&self.editor.doc, &path, self.original.as_ref())?;
        if files::kind(&path) == Kind::Tab {
            self.path = Some(path.clone());
            self.imported_from = None;
            self.imported_sub = None;
            self.editor.dirty = false;
            self.settings.add_recent(&path);
            self.remember_song(true);
            self.settings.save();
        }
        Ok(())
    }

    /// A name to offer for Save As.
    pub fn suggested_name(&self, ext: &str) -> String {
        files::suggest_name(
            &self.editor.doc,
            self.path.as_deref().or(self.imported_from.as_deref()),
            ext,
        )
    }

    // ------------------------------------------------- original music

    /// The game music to play beside the song (None: there is none).
    pub fn set_original(&mut self, original: Option<Original>) {
        if self.original == original {
            return;
        }
        let feed = original.as_ref().and_then(|o| match o.unpack() {
            Ok(p) => Some(std::sync::Arc::new(crate::feed::Feed::start(
                p,
                o.sub,
                self.player.rate(),
            ))),
            Err(e) => {
                log::warn!("can't unpack the original music: {e}");
                None
            }
        });
        self.player.set_original(feed);
        self.original = original;
    }

    /// What plays: 0 the SoundFont, 1 the original music, 2 both.
    pub fn set_sound(&mut self, sound: u8) {
        self.settings.sound = sound.min(2);
        self.player.set_source(self.settings.sound);
        self.settings.save();
    }

    /// Whether the original music is what is heard (or part of it).
    pub fn hearing_original(&self) -> bool {
        self.original.is_some() && self.settings.sound != 0
    }

    // --------------------------------------------------------- playing

    /// Plays the document as it is now (after edits).
    pub fn refresh(&mut self) {
        if self.perf_generation == self.editor.generation {
            return;
        }
        self.perf_generation = self.editor.generation;
        let perf = perform(&self.editor.doc);
        let clicks = player::clicks(&self.editor.doc, &perf);
        // (A mute, a title or a marker changes nothing played: the playing
        // isn't interrupted for it.)
        if perf != self.perf || clicks != self.clicks {
            self.player.load(&perf, &clicks);
            self.perf = perf;
            self.clicks = clicks;
        }
        self.update_audible();
        self.update_loop();
    }

    /// Mute and solo as the tracks have them.
    pub fn update_audible(&mut self) {
        let t = &self.editor.doc.tracks;
        let any_solo = t.iter().any(|t| t.solo);
        self.player.set_audible(
            t.iter()
                .map(|t| if any_solo { t.solo } else { !t.mute })
                .collect(),
        );
    }

    pub fn update_loop(&mut self) {
        let range = if self.looping {
            let (a, b) = self.editor.selected();
            let start = self.perf.measure_start(a, 0.0);
            let end = start.and_then(|s| {
                self.perf
                    .bars
                    .iter()
                    .filter(|x| x.measure == b && x.start_ms >= s - 1.0)
                    .map(|x| x.end_ms)
                    .next()
            });
            start.zip(end)
        } else {
            None
        };
        self.player.set_loop(range);
    }

    pub fn set_looping(&mut self, on: bool) {
        self.looping = on;
        self.update_loop();
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed.clamp(0.1, 4.0);
        self.player.set_speed(self.speed);
    }

    /// One step slower or faster through [`SPEEDS`].
    pub fn step_speed(&mut self, up: bool) {
        let now = self.speed;
        let next = if up {
            SPEEDS.iter().copied().find(|&s| s > now + 1e-9)
        } else {
            SPEEDS.iter().copied().rev().find(|&s| s < now - 1e-9)
        };
        if let Some(s) = next {
            self.set_speed(s);
        }
    }

    /// Plays from the cursor's beat (or goes on from where it paused).
    pub fn play_pause(&mut self) {
        self.refresh();
        let st = self.player.status();
        if st.playing || st.counting_in {
            self.player.pause();
        } else {
            self.player.play();
        }
    }

    /// Moves the playhead to `ms`, and the cursor to the beat there (in
    /// its track).
    pub fn seek_ms(&mut self, ms: f64) {
        self.refresh();
        self.player.seek(ms);
        let track = self.editor.cursor.track;
        if let Some(b) = self.perf.beat_at(track, ms) {
            let (m, k) = (b.measure, b.beat);
            let c = &mut self.editor.cursor;
            c.measure = m;
            c.voice = 0;
            c.beat = k;
            self.editor.clamp();
        }
    }

    /// Moves the playhead to the cursor.
    pub fn seek_to_cursor(&mut self) {
        self.refresh();
        let c = self.editor.cursor;
        let at = self
            .perf
            .beats
            .iter()
            .find(|b| {
                b.track == c.track
                    && b.measure == c.measure
                    && b.voice == c.voice
                    && b.beat == c.beat
            })
            .map(|b| b.start_ms)
            .or_else(|| self.perf.measure_start(c.measure, 0.0));
        if let Some(ms) = at {
            self.player.seek(ms);
        }
    }

    pub fn stop(&mut self) {
        self.player.stop();
    }

    /// Where the playhead is, and (while playing, if following) the cursor
    /// moved to the beat sounding: (ms, the beat's measure and index).
    pub fn tick(&mut self) -> (f64, Option<(usize, usize)>) {
        self.keep_unsaved(false);
        let st = self.player.status();
        let c = self.editor.cursor;
        let beat = self
            .perf
            .beat_at(c.track, st.pos_ms)
            .map(|b| (b.measure, b.beat));
        if st.playing && self.follow {
            if let Some((m, b)) = beat {
                if (self.editor.cursor.measure, self.editor.cursor.beat) != (m, b)
                    || self.editor.cursor.voice != 0
                {
                    self.editor.cursor.measure = m;
                    self.editor.cursor.voice = 0;
                    self.editor.cursor.beat = b;
                    // On the string of the beat's lowest note (a rest
                    // leaves it where it was).
                    if let Some(s) = self.lowest_string(c.track, m, b) {
                        self.editor.cursor.string = s;
                    }
                }
            }
        }
        (st.pos_ms, beat)
    }

    /// The string of the lowest-sounding note of a beat (in voice 0).
    fn lowest_string(&self, track: usize, measure: usize, beat: usize) -> Option<u8> {
        let t = self.editor.doc.tracks.get(track)?;
        let b = t.bars.get(measure)?.voices.first()?.get(beat)?;
        b.notes
            .iter()
            .min_by_key(|n| (t.key_of(n), n.string))
            .map(|n| n.string)
    }

    /// The cursor's track on the fretboard: the bar playing (or, stopped,
    /// the cursor's bar, its beat lit).
    pub fn fretboard(&self) -> Option<crate::fretboard::Board> {
        let st = self.player.status();
        let c = self.editor.cursor;
        let ms = if st.playing || st.counting_in {
            st.pos_ms
        } else {
            self.perf
                .beats
                .iter()
                .find(|b| {
                    b.track == c.track
                        && b.measure == c.measure
                        && b.voice == c.voice
                        && b.beat == c.beat
                })
                .map(|b| b.start_ms)
                .or_else(|| self.perf.measure_start(c.measure, st.pos_ms))
                .unwrap_or(st.pos_ms)
        };
        crate::fretboard::board(&self.editor.doc, &self.perf, c.track, ms)
    }

    /// Plays the note under the cursor (after typing it).
    pub fn audition(&mut self) {
        if !self.settings.audition {
            return;
        }
        // The song as it is now first: taking it up afterwards would cut
        // the note off.
        self.refresh();
        let e = &self.editor;
        let Some(n) = e.note() else { return };
        let t = e.track();
        let ch = self.perf.channels.get(e.cursor.track).copied().unwrap_or(0);
        self.player.audition(ch, t.program, t.key_of(n), t.drums);
    }

    // ------------------------------------------------------- SoundFonts

    /// Loads the SoundFont the settings name (or the first one found).
    pub fn load_soundfont(&mut self) {
        match self.settings.soundfont_path() {
            Some(p) => match player::load_soundfont(&p) {
                Ok(f) => {
                    self.player.set_soundfont(Some(f));
                    self.soundfont_name = files::stem(&p);
                }
                Err(e) => {
                    log::warn!("{e}");
                    self.player.set_soundfont(None);
                    self.soundfont_name = format!("Can't load {}", files::stem(&p));
                }
            },
            None => {
                self.player.set_soundfont(None);
                self.soundfont_name =
                    "No SoundFont: choose a folder of SF2 files in Settings".into();
            }
        }
    }

    /// Plays through the SoundFont in `path` (a file in the SoundFont
    /// folder, or one anywhere).
    pub fn choose_soundfont(&mut self, path: &Path) {
        if crate::settings::is_builtin_soundfont(path) {
            self.settings.soundfont = Some(crate::builtin_font::NAME.into());
            self.settings.save();
            self.load_soundfont();
            return;
        }
        if self.settings.soundfont_dir.is_none() {
            self.settings.soundfont_dir = path.parent().map(Path::to_path_buf);
        }
        let in_dir = self.settings.soundfont_dir.as_deref() == path.parent();
        self.settings.soundfont = Some(if in_dir {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            path.to_string_lossy().into_owned()
        });
        self.settings.save();
        self.load_soundfont();
    }

    /// Takes every SoundFont in `dir` as the choices (the one in use stays
    /// if it is there, else the first is used). False if it isn't a folder.
    pub fn set_soundfont_dir(&mut self, dir: &Path) -> bool {
        if !dir.is_dir() {
            return false;
        }
        self.settings.soundfont_dir = Some(dir.to_path_buf());
        self.settings.save();
        self.load_soundfont();
        true
    }

    /// The next (or previous) SoundFont in the folder.
    pub fn cycle_soundfont(&mut self, step: i32) {
        let all = self.settings.soundfonts();
        if all.is_empty() {
            return;
        }
        let cur = self.settings.soundfont_path();
        let i = cur
            .and_then(|c| all.iter().position(|p| *p == c))
            .unwrap_or(0) as i32;
        let j = (i + step).rem_euclid(all.len() as i32) as usize;
        self.choose_soundfont(&all[j].clone());
    }

    pub fn set_metronome(&mut self, on: bool) {
        self.settings.metronome = on;
        self.player.set_metronome(on);
        self.settings.save();
    }

    pub fn set_count_in(&mut self, on: bool) {
        self.settings.count_in = on;
        self.player.set_count_in(on);
        self.settings.save();
    }

    pub fn set_volume(&mut self, v: f32) {
        self.settings.volume = v.clamp(0.0, 1.0);
        self.player.set_volume(self.settings.volume);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_edits_and_saves() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TABBY_HOME", dir.path());
        let mut s = Session::new(Settings::default());
        s.editor.digit(3);
        s.refresh();
        assert!(!s.perf.notes.is_empty());
        assert!(s.save().is_err());
        let p = dir.path().join("x.gp5");
        s.save_as(&p).unwrap();
        assert!(!s.editor.dirty);
        assert_eq!(s.path.as_deref(), Some(p.as_path()));
        s.new_document();
        s.open(&p).unwrap();
        assert_eq!(s.editor.doc.tracks[0].bars[0].voices[0][0].notes[0].fret, 3);
        // Saved as MusicXML: written, but the document stays the GP5.
        s.save_as(&dir.path().join("x.musicxml")).unwrap();
        s.set_speed(0.5);
        s.step_speed(true);
        assert_eq!(s.speed, 0.6);
        s.step_speed(false);
        assert_eq!(s.speed, 0.5);
        // From a speed that isn't one of the steps, to the nearest one that
        // way (and no further than the last).
        s.set_speed(0.55);
        s.step_speed(true);
        assert_eq!(s.speed, 0.6);
        s.set_speed(0.55);
        s.step_speed(false);
        assert_eq!(s.speed, 0.5);
        s.set_speed(2.0);
        s.step_speed(true);
        assert_eq!(s.speed, 2.0);
        s.step_speed(false);
        assert_eq!(s.speed, 1.5);
        assert!(s.title().contains("x.musicxml"));
        // A name with a full stop in it is a name, not a format.
        s.save_as(&dir.path().join("Mr. Brownstone")).unwrap();
        assert!(dir.path().join("Mr. Brownstone.gp5").is_file());
    }

    #[test]
    fn text_goes_where_its_typing_began() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TABBY_HOME", dir.path());
        let mut s = Session::new(Settings::default());
        for _ in 0..3 {
            s.editor.digit(5);
            s.editor.right();
        }
        s.editor.home();
        let text = |s: &Session, k: usize| s.editor.doc.tracks[0].bars[0].voices[0][k].text.clone();
        // Typed over the first beat, handed over once the cursor (clicked
        // away) is on the third.
        s.act("typing", 0, "text");
        s.editor.right();
        s.editor.right();
        s.act("text", 0, "Solo");
        assert_eq!(text(&s, 0).as_deref(), Some("Solo"));
        assert_eq!(text(&s, 2), None);
        assert_eq!(s.editor.cursor.beat, 2);
        // Without going into the box again, it's for the cursor's beat.
        s.act("text", 0, "Here");
        assert_eq!(text(&s, 2).as_deref(), Some("Here"));
        // Left with nothing typed, it's forgotten.
        s.act("typing", 0, "text");
        s.stop_typing("text");
        s.editor.left();
        s.act("text", 0, "There");
        assert_eq!(text(&s, 1).as_deref(), Some("There"));
        // The song it was typed for gone: nowhere.
        s.act("typing", 0, "marker");
        s.new_document();
        s.act("marker", 0, "Verse");
        assert_eq!(s.editor.doc.measures[0].marker, None);
        assert!(!s.editor.dirty);
    }

    #[test]
    fn a_mute_leaves_the_playing_be() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TABBY_HOME", dir.path());
        let mut s = Session::new(Settings::default());
        s.editor.digit(5);
        s.refresh();
        let (perf, before) = (s.perf.clone(), s.perf_generation);
        s.act("mute", 0, "");
        s.refresh();
        assert!(s.perf_generation > before && s.perf == perf);
        s.editor.digit(7);
        s.refresh();
        assert!(s.perf != perf);
    }

    #[test]
    fn the_built_in_soundfont_is_always_there() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TABBY_HOME", dir.path());
        let fonts = dir.path().join("fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        // No SoundFonts in the folder: the built-in one plays.
        let mut s = Session::new(Settings {
            soundfont_dir: Some(fonts.clone()),
            ..Settings::default()
        });
        assert!(s.player.has_soundfont());
        assert_eq!(s.soundfont_name, crate::builtin_font::NAME);
        assert_eq!(s.settings.soundfonts().len(), 1);
        // One in the folder: it is listed first (and used), the built-in
        // one after it, still to be chosen.
        std::fs::write(fonts.join("a.sf2"), crate::builtin_font::sf2()).unwrap();
        s.set_soundfont_dir(&fonts);
        assert_eq!(s.soundfont_name, "a");
        let all = s.settings.soundfonts();
        assert_eq!(all.len(), 2);
        assert!(crate::settings::is_builtin_soundfont(&all[1]));
        s.choose_soundfont(&all[1]);
        assert_eq!(s.soundfont_name, crate::builtin_font::NAME);
        assert_eq!(s.settings.soundfont_dir.as_deref(), Some(fonts.as_path()));
        assert!(s.player.has_soundfont());
        s.cycle_soundfont(1);
        assert_eq!(s.soundfont_name, "a");
        s.cycle_soundfont(-1);
        assert_eq!(s.soundfont_name, crate::builtin_font::NAME);
    }

    #[test]
    fn reopens_the_last_song() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TABBY_HOME", dir.path());
        let mut s = Session::new(Settings::default());
        s.editor.digit(5);
        let p = dir.path().join("last.gp5");
        s.save_as(&p).unwrap();
        assert_eq!(
            s.settings.last_song.as_ref().map(|l| l.path.clone()),
            Some(p.clone())
        );
        // A new song, unsaved, is nothing to reopen.
        s.new_document();
        assert!(s.song_to_reopen().is_none());
        s.open(&p).unwrap();
        s.remember_song(true);
        let mut t = Session::new(s.settings.clone());
        let last = t.song_to_reopen().expect("a song to reopen");
        t.reopen(&last).unwrap();
        assert_eq!(t.path.as_deref(), Some(p.as_path()));
        assert_eq!(t.editor.doc.tracks[0].bars[0].voices[0][0].notes[0].fret, 5);
        // Not when the setting is off, nor when the file is gone.
        t.settings.reopen_last = false;
        assert!(t.song_to_reopen().is_none());
        t.settings.reopen_last = true;
        std::fs::remove_file(&p).unwrap();
        assert!(t.song_to_reopen().is_none());
        // Nor one on a network share.
        if let Some(l) = t.settings.last_song.as_mut() {
            l.path = PathBuf::from("smb://nas/music/song.gp5");
        }
        assert!(t.song_to_reopen().is_none());
    }
}
