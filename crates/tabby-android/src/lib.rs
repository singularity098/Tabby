//! Tabby for Android: `tabby-core`'s session, which the Jetpack Compose
//! app drives, exposed to Kotlin through UniFFI
//! (`io.github.singularity098.tabby.core`).
//!
//! The app asks for what it shows ([`Engine::view`], [`Engine::tab`],
//! [`Engine::frame`]) and sends what the user does as named actions
//! ([`Engine::act`], the same names the desktop's controls use). Files come
//! and go as bytes or copies in the app's cache, since Android hands out
//! documents rather than paths.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use tabby_core::files::{self, Kind};
use tabby_core::layout::{self, Layout, Style};
use tabby_core::paint::{self, Layer, TextKind};
use tabby_core::settings::Settings;
use tabby_core::Session;

#[cfg(target_os = "android")]
mod android_context;

uniffi::setup_scaffolding!();

#[derive(Debug, uniffi::Error)]
pub enum TabbyError {
    Failed { reason: String },
}

impl std::fmt::Display for TabbyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TabbyError::Failed { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for TabbyError {}

fn fail(e: impl std::fmt::Display) -> TabbyError {
    TabbyError::Failed {
        reason: e.to_string(),
    }
}

#[derive(uniffi::Record)]
pub struct EffectState {
    pub id: String,
    pub label: String,
    pub name: String,
    pub on: bool,
    pub beat: bool,
}

#[derive(uniffi::Record)]
pub struct TrackState {
    pub name: String,
    pub detail: String,
    pub drums: bool,
    pub bass: bool,
    pub muted: bool,
    pub soloed: bool,
    pub audible: bool,
    pub current: bool,
}

/// What the panels show.
#[derive(uniffi::Record)]
pub struct Panel {
    pub title: String,
    pub dirty: bool,
    pub base: u8,
    pub dots: u8,
    pub tuplet: u8,
    pub rest: bool,
    pub voice: u8,
    pub location: String,
    pub note_info: String,
    pub has_note: bool,
    pub dynamic: i32,
    pub effects: Vec<EffectState>,
    pub beat_text: String,
    pub can_undo: bool,
    pub can_redo: bool,
    pub has_clip: bool,
    pub has_selection: bool,
    pub signature: i32,
    pub signature_text: String,
    pub tempo: String,
    pub repeat_open: bool,
    pub repeat_times: i32,
    pub endings: String,
    pub marker: String,
    pub key: i32,
    pub swing: bool,
    pub bar_info: String,
    pub tracks: Vec<TrackState>,
    pub track: i32,
    pub track_name: String,
    pub program: i32,
    pub drums: bool,
    pub tuning: i32,
    pub tuning_text: String,
    pub capo: i32,
    pub strings: i32,
    pub volume: i32,
    pub pan: i32,
    pub song_title: String,
    pub artist: String,
    pub album: String,
    pub music: String,
    pub words: String,
    pub tab_by: String,
    pub copyright: String,
    pub format: String,
    pub speed: i32,
    pub speed_text: String,
    pub looping: bool,
    pub metronome: bool,
    pub count_in: bool,
    pub follow: bool,
    pub soundfont: String,
    pub has_soundfont: bool,
    pub volume_all: i32,
    pub audition: bool,
    pub theme: String,
    pub tab_scale: i32,
    /// The cursor: its row, beat (x, w) and string's y in the row.
    pub cursor_row: i32,
    pub cursor_x: f32,
    pub cursor_w: f32,
    pub cursor_y: f32,
    /// Bumped on every change to the song.
    pub generation: u64,
}

/// A line or a quadratic curve (through cx, cy). Layers: 0 staff, 1 heavy
/// (repeat bars), 2 curves (slurs, slides, bends), 3 rhythm.
#[derive(uniffi::Record)]
pub struct SegDraw {
    pub layer: u8,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub curved: bool,
    pub cx: f32,
    pub cy: f32,
}

#[derive(uniffi::Record)]
pub struct DotDraw {
    pub x: f32,
    pub y: f32,
    pub r: f32,
}

/// Text. Kinds: 0 note, 1 dim note, 2 second voice, 3 mark, 4 bar number,
/// 5 overfull bar's number, 6 time signature, 7 tempo, 8 marker, 9 ending,
/// 10 repeat count, 11 tuplet, 12 string name. Notes are centred on (x, y);
/// the rest start at x with their top at y.
#[derive(uniffi::Record)]
pub struct LabelDraw {
    pub kind: u8,
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub until: f32,
}

#[derive(uniffi::Record)]
pub struct BarDraw {
    pub x: f32,
    pub w: f32,
    pub selected: bool,
    pub overfull: bool,
}

#[derive(uniffi::Record)]
pub struct RowDraw {
    pub y: f32,
    pub height: f32,
    pub staff_top: f32,
    pub staff_bottom: f32,
    pub segs: Vec<SegDraw>,
    pub dots: Vec<DotDraw>,
    pub labels: Vec<LabelDraw>,
    pub bars: Vec<BarDraw>,
}

/// The tab laid out across a width.
#[derive(uniffi::Record)]
pub struct TabDraw {
    pub rows: Vec<RowDraw>,
    pub height: f32,
    pub generation: u64,
}

/// What moves while playing.
#[derive(uniffi::Record)]
pub struct Frame {
    /// 0 stopped or paused, 1 playing, 2 counting in.
    pub state: u8,
    pub progress: f32,
    pub position: String,
    pub time: String,
    pub play_row: i32,
    pub play_x: f32,
    /// The cursor moved (following the playing): the panels are stale.
    pub moved: bool,
}

struct Inner {
    s: Session,
    layout: Layout,
    width: f32,
    laid: (u64, i32, usize, Option<(usize, usize)>, i32),
}

impl Inner {
    fn relayout(&mut self) {
        let e = &self.s.editor;
        let scale = self.s.settings.tab_scale.clamp(0.6, 2.0);
        let key = (
            e.generation,
            self.width.round() as i32,
            e.cursor.track,
            e.selection,
            (scale * 100.0) as i32,
        );
        if key == self.laid {
            return;
        }
        self.laid = key;
        let style = Style {
            gap: 16.0 * scale,
            unit: 15.0 * scale,
            above: 76.0,
            below: 42.0,
            label: 22.0,
            digit: 8.0,
        };
        self.layout = layout::layout(&e.doc, e.cursor.track, self.width, style, e.selection);
    }
}

#[derive(uniffi::Object)]
pub struct Engine {
    inner: Mutex<Inner>,
}

impl Engine {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[uniffi::export]
impl Engine {
    /// Starts the session: settings and SoundFonts in `data_dir` (the
    /// app's private folder; SoundFonts in its `soundfonts` folder).
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Arc<Engine> {
        init_logging();
        let data = PathBuf::from(&data_dir);
        std::env::set_var("TABBY_HOME", &data);
        let _ = std::fs::create_dir_all(data.join("soundfonts"));
        let mut settings = Settings::load();
        if settings.soundfont_dir.is_none() {
            settings.soundfont_dir = Some(data.join("soundfonts"));
        }
        let s = Session::new(settings);
        Arc::new(Engine {
            inner: Mutex::new(Inner {
                s,
                layout: Layout::default(),
                width: 400.0,
                laid: (0, 0, 0, None, 0),
            }),
        })
    }

    /// Does a named action (see `tabby_core::actions`); a message to
    /// show, if any.
    pub fn act(&self, name: String, arg: i32, text: String) -> Option<String> {
        let mut g = self.lock();
        let r = g.s.act(&name, arg, &text);
        g.s.refresh();
        r
    }

    /// What the panels show.
    pub fn view(&self) -> Panel {
        let mut g = self.lock();
        g.s.refresh();
        g.relayout();
        let v = g.s.view();
        let c = g.s.editor.cursor;
        let (row, x, w) =
            layout::find_beat(&g.layout, c.measure, c.voice, c.beat).unwrap_or((0, 0.0, 20.0));
        let cy = paint::string_y(&g.layout, c.string as f32);
        Panel {
            title: v.title,
            dirty: v.dirty,
            base: v.base,
            dots: v.dots,
            tuplet: v.tuplet,
            rest: v.rest,
            voice: v.voice,
            location: v.where_,
            note_info: v.note_info,
            has_note: v.has_note,
            dynamic: v.dynamic,
            effects: v
                .effects
                .into_iter()
                .map(|e| EffectState {
                    id: e.id,
                    label: e.label,
                    name: e.name,
                    on: e.on,
                    beat: e.beat,
                })
                .collect(),
            beat_text: v.beat_text,
            can_undo: v.can_undo,
            can_redo: v.can_redo,
            has_clip: v.has_clip,
            has_selection: v.has_selection,
            signature: v.signature,
            signature_text: v.signature_text,
            tempo: v.tempo,
            repeat_open: v.repeat_open,
            repeat_times: v.repeat_times,
            endings: v.endings,
            marker: v.marker,
            key: v.key,
            swing: v.swing,
            bar_info: v.bar_info,
            tracks: v
                .tracks
                .into_iter()
                .map(|t| TrackState {
                    name: t.name,
                    detail: t.detail,
                    drums: t.drums,
                    bass: t.bass,
                    muted: t.muted,
                    soloed: t.soloed,
                    audible: t.audible,
                    current: t.current,
                })
                .collect(),
            track: v.track,
            track_name: v.track_name,
            program: v.program,
            drums: v.drums,
            tuning: v.tuning,
            tuning_text: v.tuning_text,
            capo: v.capo,
            strings: v.strings,
            volume: v.volume,
            pan: v.pan,
            song_title: v.song_title,
            artist: v.artist,
            album: v.album,
            music: v.music,
            words: v.words,
            tab_by: v.tab_by,
            copyright: v.copyright,
            format: v.format,
            speed: v.speed,
            speed_text: v.speed_text,
            looping: v.looping,
            metronome: v.metronome,
            count_in: v.count_in,
            follow: v.follow,
            soundfont: v.soundfont,
            has_soundfont: v.has_soundfont,
            volume_all: v.volume_all,
            audition: v.audition,
            theme: v.theme,
            tab_scale: v.tab_scale,
            cursor_row: row as i32,
            cursor_x: x,
            cursor_w: w.max(18.0),
            cursor_y: cy,
            generation: g.s.editor.generation,
        }
    }

    /// The tab laid out across `width` (dp).
    pub fn tab(&self, width: f32) -> TabDraw {
        let mut g = self.lock();
        g.width = width.max(200.0);
        g.relayout();
        let rows = paint::paint(&g.layout)
            .into_iter()
            .map(|r| RowDraw {
                y: r.y,
                height: r.height,
                staff_top: r.staff_top,
                staff_bottom: r.staff_bottom,
                segs: r
                    .segs
                    .iter()
                    .map(|s| SegDraw {
                        layer: match s.layer {
                            Layer::Staff => 0,
                            Layer::Heavy => 1,
                            Layer::Curve => 2,
                            Layer::Rhythm => 3,
                        },
                        x0: s.x0,
                        y0: s.y0,
                        x1: s.x1,
                        y1: s.y1,
                        curved: s.curve.is_some(),
                        cx: s.curve.map_or(0.0, |c| c.0),
                        cy: s.curve.map_or(0.0, |c| c.1),
                    })
                    .collect(),
                dots: r
                    .dots
                    .iter()
                    .map(|d| DotDraw {
                        x: d.x,
                        y: d.y,
                        r: d.r,
                    })
                    .collect(),
                labels: r
                    .labels
                    .into_iter()
                    .map(|l| LabelDraw {
                        kind: match l.kind {
                            TextKind::Note => 0,
                            TextKind::DimNote => 1,
                            TextKind::SecondNote => 2,
                            TextKind::Mark => 3,
                            TextKind::BarNumber => 4,
                            TextKind::BadBarNumber => 5,
                            TextKind::Signature => 6,
                            TextKind::Tempo => 7,
                            TextKind::Marker => 8,
                            TextKind::Ending => 9,
                            TextKind::RepeatCount => 10,
                            TextKind::Tuplet => 11,
                            TextKind::StringName => 12,
                        },
                        x: l.x,
                        y: l.y,
                        text: l.text,
                        until: l.until,
                    })
                    .collect(),
                bars: r
                    .bars
                    .iter()
                    .map(|b| BarDraw {
                        x: b.x,
                        w: b.w,
                        selected: b.selected,
                        overfull: b.overfull,
                    })
                    .collect(),
            })
            .collect();
        TabDraw {
            rows,
            height: g.layout.height,
            generation: g.s.editor.generation,
        }
    }

    /// A tap on the tab at (x, y) (dp, from its top): the cursor goes
    /// there, or with `select` the selection reaches its bar.
    pub fn tap(&self, x: f32, y: f32, select: bool) {
        let mut g = self.lock();
        let voice = g.s.editor.cursor.voice;
        if let Some((m, v, b, s)) = layout::hit(&g.layout, x, y, voice) {
            if select {
                g.s.editor.select_to(m);
            } else {
                g.s.editor.selection = None;
                g.s.editor.go(m, v, b, s);
            }
            if !g.s.player.status().playing {
                g.s.seek_to_cursor();
            }
        }
    }

    /// What moves while playing, asked for on every display frame.
    pub fn frame(&self) -> Frame {
        let mut g = self.lock();
        let st = g.s.player.status();
        let before = g.s.editor.cursor;
        let (pos, _) = g.s.tick();
        let moved = g.s.editor.cursor != before;
        let perf = &g.s.perf;
        let end = perf.end_ms.max(1.0);
        let bar = perf.bar_at(pos).map(|i| perf.bars[i].measure);
        let total = g.s.editor.doc.measures.len();
        let fmt = |ms: f64| {
            format!(
                "{}:{:02}",
                (ms / 60_000.0) as u64,
                (ms / 1000.0) as u64 % 60
            )
        };
        let position = match bar {
            Some(m) => format!("Bar {} of {total}", m + 1),
            None => format!("{total} bars"),
        };
        let time = format!("{} / {}", fmt(pos), fmt(end));
        let shown = st.playing || st.counting_in || pos > 0.5;
        let track = g.s.editor.cursor.track;
        let (mut play_row, mut play_x) = (-1, 0.0);
        if let Some(b) = perf.beat_at(track, pos).filter(|_| shown) {
            if let Some((row, x, w)) = layout::find_beat(&g.layout, b.measure, 0, b.beat) {
                let f =
                    ((pos - b.start_ms) / (b.end_ms - b.start_ms).max(1.0)).clamp(0.0, 1.0) as f32;
                play_row = row as i32;
                play_x = x + w * f;
            }
        }
        Frame {
            state: if st.counting_in {
                2
            } else if st.playing {
                1
            } else {
                0
            },
            progress: (pos / end).clamp(0.0, 1.0) as f32,
            position,
            time,
            play_row,
            play_x,
            moved,
        }
    }

    // ----------------------------------------------------------- files

    /// Whether a file (by name) is opened (tab) or imported (MIDI,
    /// chiptunes): 0 tab Tabby saves back, 1 tab saved as GP5, 2 import,
    /// 3 unknown.
    pub fn kind_of(&self, name: String) -> u8 {
        match files::kind(Path::new(&name)) {
            Kind::Tab => 0,
            Kind::ReadOnlyTab => 1,
            Kind::Import => 2,
            Kind::Unknown => 3,
        }
    }

    /// Opens a tab file (a copy in the cache, named as the original).
    pub fn open_file(&self, path: String) -> Result<(), TabbyError> {
        let p = PathBuf::from(&path);
        let doc = files::open(&p).map_err(fail)?;
        let mut g = self.lock();
        g.s.editor.load(doc);
        // Saving goes through the app (a document, not a path): keep only
        // the name, for the title.
        g.s.path = p.file_name().map(PathBuf::from);
        g.s.imported_from = None;
        g.s.player.stop();
        g.s.refresh();
        Ok(())
    }

    /// The tunes in a file to import (one line each).
    pub fn tunes(&self, path: String) -> Result<Vec<String>, TabbyError> {
        let list = files::tunes(Path::new(&path)).map_err(fail)?;
        Ok(list
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let len = t
                    .length_ms
                    .map(|ms| format!("  ({}:{:02})", ms / 60_000, ms / 1000 % 60))
                    .unwrap_or_default();
                format!("{}. {}{len}", i + 1, t.title)
            })
            .collect())
    }

    /// Imports tune `index` (as listed by [`Engine::tunes`]; -1 the file's
    /// own) of a MIDI file or chiptune. Slow for chiptunes: call it off the
    /// main thread.
    pub fn import_file(&self, path: String, index: i32) -> Result<(), TabbyError> {
        let p = PathBuf::from(&path);
        let sub = if index >= 0 {
            files::tunes(&p)
                .ok()
                .and_then(|t| t.get(index as usize).and_then(|t| t.sub))
        } else {
            None
        };
        let doc = files::import(&p, sub).map_err(fail)?;
        let mut g = self.lock();
        g.s.editor.load(doc);
        g.s.path = None;
        g.s.imported_from = Some(p);
        g.s.editor.dirty = true;
        g.s.player.stop();
        g.s.refresh();
        Ok(())
    }

    /// The song written in the format `name`'s extension says.
    pub fn document_bytes(&self, name: String) -> Result<Vec<u8>, TabbyError> {
        let g = self.lock();
        tabby_core::tablature::doc::write(&g.s.editor.doc, &name).map_err(fail)
    }

    /// The song was saved (by the app) as `name`.
    pub fn saved(&self, name: String) {
        let mut g = self.lock();
        if files::kind(Path::new(&name)) == Kind::Tab {
            g.s.path = Some(PathBuf::from(name));
            g.s.imported_from = None;
            g.s.editor.dirty = false;
        }
    }

    /// A file name to offer for saving.
    pub fn suggested_name(&self, ext: String) -> String {
        self.lock().s.suggested_name(&ext)
    }

    /// Plays through this SoundFont (a file in the SoundFonts folder).
    pub fn set_soundfont(&self, path: String) {
        self.lock().s.choose_soundfont(Path::new(&path));
    }

    /// The SoundFonts in the folder, by name.
    pub fn soundfonts(&self) -> Vec<String> {
        self.lock()
            .s
            .settings
            .soundfonts()
            .iter()
            .map(|p| files::stem(p))
            .collect()
    }

    pub fn pick_soundfont(&self, index: u32) {
        let mut g = self.lock();
        if let Some(p) = g.s.settings.soundfonts().get(index as usize).cloned() {
            g.s.choose_soundfont(&p);
        }
    }

    /// Lists for the panels' choices.
    pub fn programs(&self) -> Vec<String> {
        tabby_core::GM_PROGRAMS
            .iter()
            .enumerate()
            .map(|(i, n)| format!("{} {n}", i + 1))
            .collect()
    }

    pub fn tunings(&self) -> Vec<String> {
        tabby_core::TUNINGS
            .iter()
            .map(|t| t.0.to_string())
            .collect()
    }

    pub fn signatures(&self) -> Vec<String> {
        tabby_core::actions::SIGNATURES
            .iter()
            .map(|s| format!("{}/{}", s.0, s.1))
            .collect()
    }

    pub fn keys(&self) -> Vec<String> {
        tabby_core::view::key_names()
    }

    pub fn speeds(&self) -> Vec<String> {
        tabby_core::session::SPEEDS
            .iter()
            .map(|s| format!("{}%", (s * 100.0).round()))
            .collect()
    }

    /// Saves the settings and stops playing (the app is going away).
    pub fn pause(&self) {
        let g = self.lock();
        g.s.player.pause();
        g.s.settings.save();
    }
}

fn init_logging() {
    #[cfg(target_os = "android")]
    {
        android_logger::init_once(
            android_logger::Config::default()
                .with_max_level(log::LevelFilter::Info)
                .with_tag("tabby"),
        );
        std::panic::set_hook(Box::new(|info| {
            log::error!("panic: {info}");
        }));
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = env_logger::try_init();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_a_session() {
        let dir = tempfile::tempdir().unwrap();
        let e = Engine::new(dir.path().to_string_lossy().into_owned());
        e.act("digit".into(), 5, String::new());
        let t = e.tab(800.0);
        assert!(!t.rows.is_empty());
        assert!(t.rows[0]
            .labels
            .iter()
            .any(|l| l.kind == 0 && l.text == "5"));
        let v = e.view();
        assert!(v.has_note);
        assert!(v.dirty);
        let bytes = e.document_bytes("x.gp5".into()).unwrap();
        let p = dir.path().join("x.gp5");
        std::fs::write(&p, bytes).unwrap();
        e.open_file(p.to_string_lossy().into_owned()).unwrap();
        assert_eq!(e.view().title, "Untitled — x.gp5");
        assert_eq!(e.kind_of("a.mid".into()), 2);
        let f = e.frame();
        assert_eq!(f.state, 0);
    }
}
