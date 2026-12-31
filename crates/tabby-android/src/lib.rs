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

use std::sync::atomic::{AtomicU64, Ordering};
use tabby_core::files::{self, Kind};
use tabby_core::layout::{self, Layout, Style};
use tabby_core::original::Original;
use tabby_core::paint::{self, TextKind};
use tabby_core::settings::Settings;
use tabby_core::tablature::doc::{extension, Document, WRITES};
use tabby_core::{NoteRef, Session};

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
    /// Picked from one of the `fx_groups` lists rather than toggled.
    pub grouped: bool,
}

/// Effects that exclude each other, picked from a list (`items`, none
/// first); `current` 0 for none.
#[derive(uniffi::Record)]
pub struct FxGroupState {
    pub id: String,
    pub label: String,
    pub items: Vec<String>,
    pub current: i32,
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
    pub reopen_last: bool,
    pub theme: String,
    pub tab_scale: i32,
    /// 0 screen, 1 pages.
    pub view_mode: i32,
    /// 0 staff and tab, 1 tab only, 2 staff only.
    pub notation: i32,
    /// 0 A4, 1 Letter.
    pub paper: i32,
    pub fx_groups: Vec<FxGroupState>,
    /// The cursor: its row, beat (x, w) and string's y in the row.
    pub cursor_row: i32,
    pub cursor_x: f32,
    pub cursor_w: f32,
    pub cursor_y: f32,
    /// Bumped on every change to the song.
    pub generation: u64,
    /// Where the cursor's notes are drawn across (its string's box), and
    /// its row's top and height down the sheet (to scroll to it).
    pub cursor_mid: f32,
    pub cursor_row_y: f32,
    pub cursor_row_h: f32,
    /// Notes picked out (to delete, transpose or move together).
    pub picked: i32,
    /// The original game music: whether the song has it, its file, and
    /// what plays (0 the SoundFont, 1 the original, 2 both).
    pub has_original: bool,
    pub original_name: String,
    pub sound: i32,
    /// Pages drawn dark (white when false; never when printed).
    pub dark_pages: bool,
    /// The bars a repeat set now goes round (0: the cursor's bar only).
    pub repeat_bars: i32,
    /// The tracks the cursor's can be merged with, by name (an index into
    /// this list is what `merge_track` takes).
    pub merge_names: Vec<String>,
    /// The file browser's width (dp), and the edit panel shown.
    pub browser_width: f32,
    pub side_open: bool,
    /// The file the song was imported from (full path; "" none), and
    /// which of its tunes (-1 the file's own), to mark it in the browser.
    pub imported: String,
    pub imported_sub: i64,
    /// The file the song is in, or was imported from ("" none), to mark it
    /// in the browser.
    pub opened: String,
}

/// The fretboard (as Chippy has): the cursor's track on a guitar's neck,
/// the notes of the bar playing, the ones sounding lit.
#[derive(uniffi::Record, Clone, PartialEq)]
pub struct FretBoard {
    /// String names, lowest first.
    pub strings: Vec<String>,
    /// How many frets to draw.
    pub frets: u8,
    pub dots: Vec<FretDotState>,
}

/// A note on the fretboard: sounding now, or (dimmed) elsewhere in the bar.
#[derive(uniffi::Record, Clone, PartialEq)]
pub struct FretDotState {
    /// 0 is the lowest string.
    pub string: u8,
    pub fret: u8,
    /// "Bb".
    pub name: String,
    pub now: bool,
}

/// A note picked out, where it is drawn: its row, and its middle in the
/// row (dp).
#[derive(uniffi::Record)]
pub struct PickDraw {
    pub row: i32,
    pub x: f32,
    pub y: f32,
}

/// A file or folder in the file browser. `kind`: 0 folder, 1 tab file
/// (opened), 2 MIDI file or chiptune (imported), 3 archive (zip, 7z, RAR:
/// gone into as a folder), 4 one of the tunes of a file holding several
/// (`path` the file, `sub` which: imported with [`Engine::import_file`]).
#[derive(uniffi::Record)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub kind: u8,
    /// Which tune (kind 4); -1 the file's own.
    pub sub: i64,
    /// In search results: the folder it is in, below the one searched.
    pub detail: String,
}

/// A folder of the file browser shown: its levels (label, path), what's
/// in it, and a line about it (or why it can't be read).
#[derive(uniffi::Record)]
pub struct FolderList {
    pub path: String,
    pub crumbs: Vec<Crumb>,
    pub entries: Vec<FileEntry>,
    pub can_up: bool,
    pub status: String,
    /// The name of the archive the folder is inside of, which a search
    /// then looks through ("": it is in none).
    pub archive: String,
}

#[derive(uniffi::Record)]
pub struct Crumb {
    pub label: String,
    pub path: String,
}

/// A folder the browser switches between (set in Settings).
#[derive(uniffi::Record)]
pub struct LibDirState {
    pub label: String,
    pub path: String,
    /// Where the browser starts.
    pub home: bool,
}

/// A line, a quadratic curve (through cx, cy) or, when `cubic`, a cubic
/// one (through cx, cy and cx2, cy2). Layers: 0 staff, 1 heavy (repeat
/// bars), 2 curves (slurs, slides, bends), 3 rhythm, 4 notation (stems,
/// ledger lines, accidentals: thin), 5 beams (thick: `sp` * 0.42), 6 the
/// clef, 7 the thick strokes of sharps and rests.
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
    pub cubic: bool,
    pub cx2: f32,
    pub cy2: f32,
}

/// A dot, or a note head: an ellipse `r` across and `ry` down, outlined
/// when `hollow`.
#[derive(uniffi::Record)]
pub struct DotDraw {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub ry: f32,
    pub hollow: bool,
}

/// A page (in the page view).
#[derive(uniffi::Record)]
pub struct PageDraw {
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Text on a page: the title block and page numbers. `align`: 0 left (x
/// its start), 1 centred, 2 right (x its end); y its top.
#[derive(uniffi::Record)]
pub struct PageTextDraw {
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub size: f32,
    pub align: u8,
    pub bold: bool,
}

/// Text. Kinds: 0 note, 1 dim note, 2 second voice, 3 mark, 4 bar number,
/// 5 overfull bar's number, 6 time signature, 7 tempo, 8 marker, 9 ending,
/// 10 repeat count, 11 tuplet, 12 string name, 13 a time signature's
/// number on the staff (`sp` * 2.3 high). Notes and staff numbers are
/// centred on (x, y); the rest start at x with their top at y.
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

/// The tab laid out across a width, or on pages (scaled to fit it).
/// Everything is in dp, already scaled.
#[derive(uniffi::Record)]
pub struct TabDraw {
    pub rows: Vec<RowDraw>,
    pub height: f32,
    pub generation: u64,
    pub pages: Vec<PageDraw>,
    pub texts: Vec<PageTextDraw>,
    /// Between the staff's lines (for beams and staff numbers).
    pub sp: f32,
    pub scale: f32,
    /// The notes picked out.
    pub picks: Vec<PickDraw>,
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
    laid: Laid,
    /// Counts the layouts made, so the tab is handed over only when it changed.
    layouts: u64,
    /// What the layout is drawn scaled by.
    scale: f32,
    /// An import finished over a song changed meanwhile: brought in once
    /// that's been asked about.
    waiting: Option<Imported>,
    /// What to tell the user of a song brought back ([`Engine::brought_back`]).
    told: Option<String>,
}

/// A tune imported: the song, its original music, and where it's from.
type Imported = (Document, Option<Original>, PathBuf, Option<u32>);

/// What a layout was made for.
type Laid = (u64, i32, usize, Option<(usize, usize)>, i32, u8);

impl Inner {
    fn take_import(&mut self) {
        let Some((doc, original, p, sub)) = self.waiting.take() else {
            return;
        };
        // Unchanged, it's not worth asking to save.
        self.s.imported(doc, original, &p, sub);
        self.s.editor.cursor = tabby_core::Cursor::default();
        self.s.player.stop();
        self.s.refresh();
    }

    fn relayout(&mut self) {
        let e = &self.s.editor;
        let st = &self.s.settings;
        let zoom = st.tab_scale.clamp(0.5, 2.5);
        let view = st.pages as u8
            | (st.show_staff as u8) << 1
            | (st.show_tab as u8) << 2
            | ((st.page() == layout::Page::LETTER) as u8) << 3;
        let key = (
            e.generation,
            self.width.round() as i32,
            e.cursor.track,
            e.selection,
            (zoom * 100.0) as i32,
            view,
        );
        if key == self.laid {
            return;
        }
        self.laid = key;
        self.layouts += 1;
        let page = st.pages.then(|| st.page());
        // Pages are fitted to the width at 100%.
        let fit = page.map_or(1.0, |p| ((self.width - 16.0) / p.w).clamp(0.2, 1.0));
        self.scale = zoom * fit;
        let style = Style {
            gap: 16.0,
            unit: 15.0,
            above: 76.0,
            below: 42.0,
            label: 22.0,
            digit: 8.0,
            staff: st.show_staff,
            tab: st.show_tab || !st.show_staff,
            sp: 8.0,
            page,
        };
        self.layout = layout::layout(
            &e.doc,
            e.cursor.track,
            self.width / self.scale,
            style,
            e.selection,
        );
    }
}

#[derive(uniffi::Object)]
pub struct Engine {
    inner: Mutex<Inner>,
    /// The browser's search running: a newer one stops it.
    search_gen: AtomicU64,
}

fn entry(e: &files::Entry, root: Option<&Path>) -> FileEntry {
    FileEntry {
        name: e.name.clone(),
        path: e.path.to_string_lossy().into_owned(),
        kind: if e.dir && files::is_archive(&e.path) {
            3
        } else if e.dir {
            0
        } else if e.tune.is_some() {
            4
        } else if e.kind == Kind::Import {
            2
        } else {
            1
        },
        sub: e.tune.flatten().map_or(-1, i64::from),
        detail: match root {
            Some(r) => {
                let parent = e.path.parent().unwrap_or(r);
                parent
                    .strip_prefix(r)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| parent.to_string_lossy().into_owned())
            }
            None => String::new(),
        },
    }
}

fn label_of(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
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
        // The original game music is unpacked here for the emulators
        // (Android's own temporary folder isn't the app's to write).
        let tmp = data.join("tmp");
        let _ = std::fs::create_dir_all(&tmp);
        std::env::set_var("TMPDIR", &tmp);
        let _ = std::fs::create_dir_all(data.join("soundfonts"));
        let mut settings = Settings::load();
        if settings.soundfont_dir.is_none() {
            settings.soundfont_dir = Some(data.join("soundfonts"));
        }
        let mut s = Session::new(settings);
        // Android ends an app in the background without a word: what wasn't
        // saved then is back.
        let told = s.recover(&data.join("recovery"));
        Arc::new(Engine {
            inner: Mutex::new(Inner {
                s,
                layout: Layout::default(),
                width: 400.0,
                laid: (0, 0, 0, None, 0, 0),
                layouts: 0,
                scale: 1.0,
                waiting: None,
                told,
            }),
            search_gen: AtomicU64::new(0),
        })
    }

    /// What to tell the user of a song brought back with changes that
    /// weren't saved (once: None after that, and when there was none).
    pub fn brought_back(&self) -> Option<String> {
        self.lock().told.take()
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
        let k = g.scale;
        let cy = paint::string_y(&g.layout, c.string as f32) * k;
        let (row_y, row_h) = g
            .layout
            .rows
            .get(row)
            .map_or((0.0, 0.0), |r| (r.y * k, r.height * k));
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
                    grouped: tabby_core::view::FX_GROUPS
                        .iter()
                        .any(|g| g.items.iter().any(|(fx, _)| fx.id() == e.id)),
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
            reopen_last: v.reopen_last,
            theme: v.theme,
            tab_scale: v.tab_scale,
            view_mode: v.view_mode,
            notation: v.notation,
            paper: v.paper,
            fx_groups: v
                .fx_groups
                .into_iter()
                .map(|(id, label, items, current, beat)| FxGroupState {
                    id,
                    label,
                    items,
                    current,
                    beat,
                })
                .collect(),
            cursor_row: row as i32,
            cursor_x: x * k,
            cursor_w: w.max(18.0) * k,
            cursor_y: cy,
            generation: g.s.editor.generation,
            cursor_mid: (x + 12.0_f32.min(w / 2.0)) * k,
            cursor_row_y: row_y,
            cursor_row_h: row_h,
            picked: v.picked,
            has_original: v.has_original,
            original_name: v.original_name,
            sound: v.sound,
            dark_pages: v.dark_pages,
            repeat_bars: v.repeat_bars,
            merge_names: v.merge_choices.iter().map(|(_, n)| n.clone()).collect(),
            browser_width: v.browser_width,
            side_open: v.side_open,
            imported: match (&g.s.path, &g.s.imported_from) {
                (None, Some(p)) => p.to_string_lossy().into_owned(),
                _ => String::new(),
            },
            imported_sub: g.s.imported_sub.map_or(-1, i64::from),
            opened: (g.s.path.as_ref())
                .or(g.s.imported_from.as_ref())
                .map_or(String::new(), |p| p.to_string_lossy().into_owned()),
        }
    }

    /// The fretboard now: the bar playing (stopped, the cursor's bar),
    /// in the cursor's track. None for a drum track.
    pub fn fretboard(&self) -> Option<FretBoard> {
        let g = self.lock();
        g.s.fretboard().map(|b| FretBoard {
            strings: b.strings,
            frets: b.frets,
            dots: b
                .dots
                .into_iter()
                .map(|d| FretDotState {
                    string: d.string,
                    fret: d.fret,
                    name: d.name,
                    now: d.now,
                })
                .collect(),
        })
    }

    /// Changes whenever `tab(width)` would hand over something different
    /// (a new layout, or other notes picked), so that a tap that only moves
    /// the cursor doesn't paint and hand over the whole tab again.
    pub fn tab_stamp(&self, width: f32) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut g = self.lock();
        g.width = width.max(200.0);
        g.relayout();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        g.layouts.hash(&mut h);
        g.s.editor.picks().hash(&mut h);
        h.finish()
    }

    /// The tab laid out across `width` (dp).
    pub fn tab(&self, width: f32) -> TabDraw {
        let mut g = self.lock();
        g.width = width.max(200.0);
        g.relayout();
        let k = g.scale;
        let rows = paint::paint(&g.layout)
            .into_iter()
            .map(|mut r| {
                paint::scale(&mut r, k);
                r
            })
            .map(|r| RowDraw {
                y: r.y,
                height: r.height,
                staff_top: r.staff_top,
                staff_bottom: r.staff_bottom,
                segs: r
                    .segs
                    .iter()
                    .map(|s| SegDraw {
                        layer: s.layer.index(),
                        x0: s.x0,
                        y0: s.y0,
                        x1: s.x1,
                        y1: s.y1,
                        curved: s.curve.is_some(),
                        cx: s.curve.map_or(0.0, |c| c.0),
                        cy: s.curve.map_or(0.0, |c| c.1),
                        cubic: s.curve2.is_some(),
                        cx2: s.curve2.map_or(0.0, |c| c.0),
                        cy2: s.curve2.map_or(0.0, |c| c.1),
                    })
                    .collect(),
                dots: r
                    .dots
                    .iter()
                    .map(|d| DotDraw {
                        x: d.x,
                        y: d.y,
                        r: d.r,
                        ry: d.ry,
                        hollow: d.hollow,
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
                            TextKind::StaffSig => 13,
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
            height: g.layout.height * k,
            generation: g.s.editor.generation,
            pages: g
                .layout
                .pages
                .iter()
                .map(|p| PageDraw {
                    y: p.y * k,
                    w: p.w * k,
                    h: p.h * k,
                })
                .collect(),
            texts: g
                .layout
                .texts
                .iter()
                .map(|t| PageTextDraw {
                    x: t.x * k,
                    y: t.y * k,
                    text: t.text.clone(),
                    size: t.size * k,
                    align: t.align,
                    bold: t.bold,
                })
                .collect(),
            sp: g.layout.style.sp * k,
            scale: k,
            picks: {
                let picks = g.s.editor.picks();
                let l = &g.layout;
                let mut out = Vec::new();
                for (ri, r) in l.rows.iter().enumerate() {
                    for n in &r.notes {
                        let here = NoteRef {
                            measure: n.measure,
                            voice: n.voice,
                            beat: n.beat,
                            string: n.string,
                        };
                        if picks.contains(&here) {
                            out.push(PickDraw {
                                row: ri as i32,
                                x: n.x * k,
                                y: paint::string_y(l, n.string as f32) * k,
                            });
                        }
                    }
                }
                out
            },
        }
    }

    /// In picking mode, a tap on a note at (x, y): it joins the notes
    /// picked out, or leaves them.
    pub fn pick_note(&self, x: f32, y: f32) {
        let mut g = self.lock();
        let voice = g.s.editor.cursor.voice;
        let k = g.scale;
        if let Some((m, v, b, Some(s))) = layout::hit(&g.layout, x / k, y / k, voice) {
            g.s.editor.selection = None;
            g.s.editor.toggle_pick(NoteRef {
                measure: m,
                voice: v,
                beat: b,
                string: s,
            });
            g.s.editor.go(m, v, b, s);
        }
    }

    /// A box dragged over the tab (dp, from its top): the notes in it
    /// picked out (added to those picked, with `add`).
    pub fn drag_select(&self, x0: f32, y0: f32, x1: f32, y1: f32, add: bool) {
        let mut g = self.lock();
        let k = g.scale;
        let (xa, xb) = (x0.min(x1) / k, x0.max(x1) / k);
        let (ya, yb) = (y0.min(y1) / k, y0.max(y1) / k);
        let l = &g.layout;
        let mut found = Vec::new();
        for r in &l.rows {
            for n in &r.notes {
                let y = r.y + paint::string_y(l, n.string as f32);
                if n.x >= xa - 4.0 && n.x <= xb + 4.0 && y >= ya - 6.0 && y <= yb + 6.0 {
                    found.push(NoteRef {
                        measure: n.measure,
                        voice: n.voice,
                        beat: n.beat,
                        string: n.string,
                    });
                }
            }
        }
        g.s.editor.selection = None;
        g.s.editor.pick(found, add);
        if let Some(f) = g.s.editor.picked.first().copied() {
            g.s.editor.go(f.measure, f.voice, f.beat, f.string);
        }
    }

    /// Goes to `fraction` of the way through the song (the seek bar): the
    /// playhead and the cursor.
    pub fn seek(&self, fraction: f32) {
        let mut g = self.lock();
        g.s.refresh();
        let ms = fraction.clamp(0.0, 1.0) as f64 * g.s.perf.end_ms;
        g.s.seek_ms(ms);
    }

    /// Merges the track `index` of the panel's `merge_names` into the
    /// cursor's: what to say about it.
    pub fn merge_track(&self, index: u32) -> String {
        let mut g = self.lock();
        let Some((other, name)) = g.s.editor.merge_choices().get(index as usize).cloned() else {
            return "Choose another track to merge with".into();
        };
        match g.s.editor.merge_with(other) {
            Ok(()) => {
                g.s.update_audible();
                g.s.refresh();
                format!("Merged {name} into this track (undo takes it apart)")
            }
            Err(why) => why,
        }
    }

    /// Whether a path is inside an archive (a zip...): opened from a copy,
    /// never saved back there.
    pub fn in_archive(&self, path: String) -> bool {
        files::in_archive(Path::new(&path)).is_some()
    }

    /// Why the original music can't be played, if it can't.
    pub fn original_error(&self) -> Option<String> {
        self.lock().s.player.original_error()
    }

    // ---------------------------------------------------- file browser

    /// The folder the browser starts in: where it was, else its home
    /// folder, else the first of its folders, else `fallback` (the
    /// device's shared storage).
    pub fn browser_start(&self, fallback: String) -> String {
        let g = self.lock();
        let st = &g.s.settings;
        st.browser_dir
            .clone()
            // (A folder, or an archive or a file of tunes gone into.)
            .filter(|d| files::is_folder(d))
            .or_else(|| st.browser_home.clone().filter(|d| d.is_dir()))
            .or_else(|| st.library.iter().find(|d| d.is_dir()).cloned())
            .unwrap_or_else(|| PathBuf::from(fallback))
            .to_string_lossy()
            .into_owned()
    }

    /// The browser's home folder (its house button), or `fallback`.
    pub fn browser_home(&self, fallback: String) -> String {
        let g = self.lock();
        let st = &g.s.settings;
        st.browser_home
            .clone()
            .filter(|d| d.is_dir())
            .or_else(|| st.library.iter().find(|d| d.is_dir()).cloned())
            .unwrap_or_else(|| PathBuf::from(fallback))
            .to_string_lossy()
            .into_owned()
    }

    /// What's in a folder that Tabby reads; it's where the browser is now.
    pub fn list_folder(&self, path: String) -> FolderList {
        let dir = PathBuf::from(&path);
        self.lock().s.settings.browser_dir = Some(dir.clone());
        // (Not while it holds the engine, which the screen asks each frame:
        // a big archive or a slow card takes a moment.)
        let (entries, status) = match files::list_dir(&dir) {
            Ok(v) => (
                v.iter().map(|e| entry(e, None)).collect(),
                files::listing_status(&v),
            ),
            Err(e) => (Vec::new(), e.to_string()),
        };
        let mut crumbs = Vec::new();
        let mut p = Some(dir.as_path());
        while let Some(d) = p {
            crumbs.push(Crumb {
                label: label_of(d),
                path: d.to_string_lossy().into_owned(),
            });
            p = d.parent();
        }
        crumbs.reverse();
        let archive = files::in_archive(&dir).map_or_else(String::new, |(a, _)| label_of(&a));
        FolderList {
            archive,
            path,
            crumbs,
            entries,
            can_up: dir.parent().is_some(),
            status,
        }
    }

    /// Looks for names holding every word of `query` (at most `limit`)
    /// through the archive `dir` is inside of, else the whole of the
    /// browser's folder that `dir` is in, else below `dir`; other archives
    /// are not looked into. Slow on a big folder: call it
    /// off the main thread; a newer search (or [`Engine::stop_search`])
    /// stops it, and it returns what it found until then.
    pub fn search(&self, dir: String, query: String, limit: u32) -> Vec<FileEntry> {
        let gen = self.search_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let dir = PathBuf::from(dir);
        let library = self.lock().s.settings.library.clone();
        let root = files::search_top(&dir, &library);
        let mut out = Vec::new();
        files::search(&root, &query, &mut |hits| {
            if self.search_gen.load(Ordering::SeqCst) != gen {
                return false;
            }
            out.extend(hits.iter().map(|e| entry(e, Some(&root))));
            out.len() < limit as usize
        });
        out.truncate(limit as usize);
        out
    }

    pub fn stop_search(&self) {
        self.search_gen.fetch_add(1, Ordering::SeqCst);
    }

    /// The browser's folders, in order.
    pub fn library(&self) -> Vec<LibDirState> {
        let g = self.lock();
        let st = &g.s.settings;
        st.library
            .iter()
            .map(|d| LibDirState {
                label: label_of(d),
                path: d.to_string_lossy().into_owned(),
                home: st.browser_home.as_ref() == Some(d),
            })
            .collect()
    }

    /// Adds a folder to the browser's; false if it isn't one.
    pub fn library_add(&self, path: String) -> bool {
        let p = PathBuf::from(path.trim());
        if !p.is_dir() {
            return false;
        }
        let mut g = self.lock();
        if !g.s.settings.library.contains(&p) {
            g.s.settings.library.push(p);
        }
        g.s.settings.save();
        true
    }

    pub fn library_remove(&self, index: u32) {
        let mut g = self.lock();
        let st = &mut g.s.settings;
        if (index as usize) < st.library.len() {
            let gone = st.library.remove(index as usize);
            if st.browser_home.as_ref() == Some(&gone) {
                st.browser_home = None;
            }
            st.save();
        }
    }

    /// Moves folder `index` up (-1) or down (1) the list.
    pub fn library_move(&self, index: u32, step: i32) {
        let mut g = self.lock();
        let lib = &mut g.s.settings.library;
        let (i, j) = (index as i64, index as i64 + step as i64);
        if j >= 0 && (i as usize) < lib.len() && (j as usize) < lib.len() {
            lib.swap(i as usize, j as usize);
            g.s.settings.save();
        }
    }

    /// The browser starts in folder `index`.
    pub fn library_set_home(&self, index: u32) {
        let mut g = self.lock();
        if let Some(d) = g.s.settings.library.get(index as usize).cloned() {
            g.s.settings.browser_home = Some(d);
            g.s.settings.save();
        }
    }

    /// A tap on the tab at (x, y) (dp, from its top): the cursor goes
    /// there, or with `select` the selection reaches its bar.
    pub fn tap(&self, x: f32, y: f32, select: bool) {
        let mut g = self.lock();
        let voice = g.s.editor.cursor.voice;
        let k = g.scale;
        if let Some((m, v, b, s)) = layout::hit(&g.layout, x / k, y / k, voice) {
            if select {
                g.s.editor.select_to(m);
            } else {
                g.s.editor.selection = None;
                g.s.editor.picked.clear();
                let s = s.unwrap_or(g.s.editor.cursor.string);
                g.s.editor.go(m, v, b, s);
            }
            // The playing goes on from there (a plain tap while it plays;
            // selecting while it plays leaves it be).
            let st = g.s.player.status();
            if !(st.playing || st.counting_in) || !select {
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
                play_x = (x + w * f) * g.scale;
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
    /// Gives a warning to show if the file's extension is wrong for what
    /// it holds.
    pub fn open_file(&self, path: String) -> Result<Option<String>, TabbyError> {
        let p = PathBuf::from(&path);
        let opened = files::open_checked(&p).map_err(fail)?;
        let mut g = self.lock();
        g.s.load(opened.doc, opened.original);
        // Saving goes through the app (a document, not a path), but the
        // whole path is kept: it's what reopens the song at start-up (the
        // name alone was never found again). One in an archive, or of a
        // format Tabby can't write, keeps its place (to say so), and is
        // saved somewhere else.
        g.s.path = files::save_target(Some(&p));
        g.s.imported_from = g.s.path.is_none().then_some(p);
        g.s.imported_sub = None;
        g.s.remember_song(false);
        g.s.settings.save();
        g.s.player.stop();
        g.s.refresh();
        Ok(opened.warning)
    }

    /// The file the song is in (a copy in the cache, for a document), or
    /// empty when it is in none that Tabby can save to: a new song, one
    /// imported.
    pub fn song_path(&self) -> String {
        let g = self.lock();
        let p = g.s.path.as_ref().map(|p| p.to_string_lossy().into_owned());
        p.unwrap_or_default()
    }

    /// The tunes in a file to import (one line each).
    pub fn tunes(&self, path: String) -> Result<Vec<String>, TabbyError> {
        let list = files::tunes(Path::new(&path)).map_err(fail)?;
        Ok(list
            .iter()
            .enumerate()
            .map(|(i, t)| files::tune_label(i, t))
            .collect())
    }

    /// Imports tune `sub` (a [`FileEntry`]'s; -1 the file's own, or its
    /// first) of a MIDI file or chiptune. Slow for chiptunes: call it off
    /// the main thread. If the song isn't the one it was at `generation`
    /// (the panel's) any more, it is left as it is (false), and the import
    /// waits for [`Engine::take_import`].
    pub fn import_file(&self, path: String, sub: i64, generation: u64) -> Result<bool, TabbyError> {
        let p = PathBuf::from(&path);
        let sub = if sub >= 0 {
            u32::try_from(sub).ok()
        } else {
            files::tunes(&p)
                .ok()
                .and_then(|t| t.first().and_then(|t| t.sub))
        };
        let (doc, original) = files::import_with_original(&p, sub).map_err(fail)?;
        let mut g = self.lock();
        g.waiting = Some((doc, original, p, sub));
        let same = g.s.editor.generation == generation;
        if same {
            g.take_import();
        }
        Ok(same)
    }

    /// Brings in the import that waits.
    pub fn take_import(&self) {
        self.lock().take_import();
    }

    /// Lets go of the import that waits, if one does.
    pub fn drop_import(&self) {
        self.lock().waiting = None;
    }

    /// The song written in the format `name`'s extension says (with the
    /// original game music in a GP5 or MXL).
    pub fn document_bytes(&self, name: String) -> Result<Vec<u8>, TabbyError> {
        let g = self.lock();
        // The pages, to print.
        if extension(&name) == "pdf" {
            let (st, e) = (&g.s.settings, &g.s.editor);
            let sheets = tabby_core::print::sheets(
                &e.doc,
                e.cursor.track,
                st.page(),
                st.show_staff,
                st.show_tab || !st.show_staff,
            );
            return Ok(tabby_core::print::pdf(&sheets, &e.doc.info.title));
        }
        files::to_bytes(&g.s.editor.doc, &name, g.s.original.as_ref()).map_err(fail)
    }

    /// Whether the song has original music that a file named `name`
    /// keeps (true) or loses (false: not GP5 or MXL); None without any.
    pub fn keeps_original(&self, name: String) -> Option<bool> {
        let g = self.lock();
        g.s.original
            .as_ref()
            .map(|_| files::keeps_original(Path::new(&name)))
    }

    /// The name to save as, `name` chosen: with `ext` after it, if it ends
    /// in no format Tabby writes (the extension taken off in the picker, or
    /// something put after it there).
    pub fn name_to_save(&self, name: String, ext: String) -> String {
        let has = extension(&name);
        if matches!(has.as_str(), "pdf" | "xml" | "midi") || WRITES.contains(&has.as_str()) {
            return name;
        }
        format!("{name}.{ext}")
    }

    /// Writes a file whole, or leaves the one there as it was.
    pub fn write_file(&self, path: String, bytes: Vec<u8>) -> Result<(), TabbyError> {
        files::write_surely(Path::new(&path), &bytes).map_err(fail)
    }

    /// The song was saved (by the app) as tab: `path` is where, or the
    /// app's own copy of the document. An edit since `generation` (the
    /// panel's, when it was written) is still to save.
    pub fn saved(&self, path: String, generation: u64) {
        let mut g = self.lock();
        g.s.path = Some(PathBuf::from(path));
        g.s.imported_from = None;
        g.s.imported_sub = None;
        if g.s.editor.generation == generation {
            g.s.editor.dirty = false;
        }
        g.s.remember_song(true);
        g.s.settings.save();
    }

    /// A file name to offer for saving.
    pub fn suggested_name(&self, ext: String) -> String {
        self.lock().s.suggested_name(&ext)
    }

    /// Plays through this SoundFont (a file in the SoundFonts folder).
    pub fn set_soundfont(&self, path: String) {
        self.lock().s.choose_soundfont(Path::new(&path));
    }

    /// Takes every SoundFont in this folder as the choices. False if it
    /// isn't a folder.
    pub fn set_soundfont_dir(&self, path: String) -> bool {
        self.lock().s.set_soundfont_dir(Path::new(path.trim()))
    }

    /// The folder the SoundFonts are taken from.
    pub fn soundfont_dir(&self) -> String {
        self.lock()
            .s
            .settings
            .soundfont_dir
            .as_ref()
            .map(|d| d.to_string_lossy().into_owned())
            .unwrap_or_default()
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

    /// Saves the settings, keeps what isn't saved and stops playing (the
    /// app is going away, perhaps for good).
    pub fn pause(&self) {
        let mut g = self.lock();
        g.s.player.pause();
        g.s.keep_unsaved_now();
        // (The app may not be back: where the cursor is, for next time.)
        g.s.remember_song(true);
        g.s.settings.save();
    }

    /// Opens the song open last time, if the setting says to and it is
    /// still there (at start-up, with no file handed over): its path, or
    /// empty if nothing was opened. Slow for a chiptune: call it off the
    /// main thread.
    pub fn reopen_last(&self) -> String {
        let (last, generation) = {
            let g = self.lock();
            let Some(last) = g.s.song_to_reopen() else {
                return String::new();
            };
            (last, g.s.editor.generation)
        };
        let path = last.path.to_string_lossy().into_owned();
        let done = if files::kind(&last.path) == Kind::Import {
            self.import_file(path.clone(), last.sub.map_or(-1, i64::from), generation)
        } else {
            self.open_file(path.clone()).map(|_| true)
        };
        match done {
            Ok(true) => {
                self.lock().s.restore_place(&last);
                path
            }
            // (Something else begun meanwhile: that stays.)
            Ok(false) => {
                self.drop_import();
                String::new()
            }
            Err(e) => {
                log::warn!("couldn't reopen {path}: {e}");
                String::new()
            }
        }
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

    /// A folder for a test's engine, and its turn: an engine sets where the
    /// whole process keeps temporary files, so they take turns.
    fn turn() -> (MutexGuard<'static, ()>, tempfile::TempDir) {
        static TURN: Mutex<()> = Mutex::new(());
        static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        let turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        let root = ROOT.get_or_init(std::env::temp_dir);
        (turn, tempfile::tempdir_in(root).unwrap())
    }

    /// Android ends the app in the background: the song is back, unsaved.
    #[test]
    fn unsaved_changes_come_back() {
        let (_turn, dir) = turn();
        let start = || Engine::new(dir.path().to_string_lossy().into_owned());
        let song = dir.path().join("song.gp5").to_string_lossy().into_owned();
        {
            let e = start();
            assert_eq!(e.brought_back(), None);
            e.act("digit".into(), 5, String::new());
            let bytes = e.document_bytes("song.gp5".into()).unwrap();
            e.write_file(song.clone(), bytes).unwrap();
            e.saved(song.clone(), e.view().generation);
            e.act("digit".into(), 7, String::new());
            e.pause();
        }
        {
            let e = start();
            assert!(e.brought_back().unwrap().contains("song.gp5"));
            assert_eq!(e.brought_back(), None);
            let v = e.view();
            assert!(v.dirty && v.has_note);
            assert_eq!(e.song_path(), song);
            assert_eq!(e.view().opened, song);
            let t = e.tab(800.0);
            assert!(t.rows[0]
                .labels
                .iter()
                .any(|l| l.kind == 0 && l.text == "7"));
            // Saved, there is nothing to bring back.
            e.saved(song.clone(), v.generation);
            e.pause();
        }
        assert_eq!(start().brought_back(), None);
    }

    #[test]
    fn drives_a_session() {
        let (_turn, dir) = turn();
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

        // Notes picked out by a box round them, deleted together.
        e.act("right".into(), 0, String::new());
        e.act("digit".into(), 7, String::new());
        let t = e.tab(800.0);
        assert!(t.picks.is_empty());
        e.drag_select(0.0, 0.0, 800.0, t.height, false);
        assert_eq!(e.view().picked, 2);
        assert_eq!(e.tab(800.0).picks.len(), 2);
        e.act("delete-note".into(), 0, String::new());
        assert_eq!(e.view().picked, 0);
        assert!(!e.tab(800.0).rows[0].labels.iter().any(|l| l.kind == 0));
        e.seek(0.0);
        assert_eq!(e.view().cursor_row, 0);

        // The browser: folders, listing, search.
        let sub = dir.path().join("songs");
        std::fs::create_dir_all(sub.join("deep")).unwrap();
        std::fs::write(
            sub.join("deep/Boss.gp5"),
            e.document_bytes("x.gp5".into()).unwrap(),
        )
        .unwrap();
        assert!(e.library_add(sub.to_string_lossy().into_owned()));
        assert!(!e.library_add("/no/such/folder".into()));
        e.library_set_home(0);
        assert!(e.library()[0].home);
        let l = e.list_folder(sub.to_string_lossy().into_owned());
        assert_eq!(l.entries.len(), 1);
        assert_eq!(l.entries[0].kind, 0);
        let found = e.search(sub.to_string_lossy().into_owned(), "boss".into(), 100);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].detail, "deep");
        assert_eq!(e.browser_home("/".into()), sub.to_string_lossy());
        e.act("dark-pages".into(), 0, String::new());
        assert!(!e.view().dark_pages);
        // The fretboard: the cursor's track, its strings.
        assert!(e.fretboard().is_some_and(|b| b.strings.len() == 6));

        // The pages as a PDF.
        assert!(e
            .document_bytes("x.pdf".into())
            .unwrap()
            .starts_with(b"%PDF"));
        // Two tracks merged into one.
        e.act("add-track".into(), 0, String::new());
        e.act("digit".into(), 3, String::new());
        assert_eq!(e.view().merge_names.len(), 1);
        assert!(e.merge_track(0).starts_with("Merged"));
        assert_eq!(e.view().tracks.len(), 1);
        e.act("browser-width".into(), 420, String::new());
        assert_eq!(e.view().browser_width, 420.0);

        // The song open (and saved back) brought back at the next start, by
        // its whole path. (Here, not a test of its own: the settings'
        // folder is the process's.)
        e.open_file(p.to_string_lossy().into_owned()).unwrap();
        assert_eq!(e.song_path(), p.to_string_lossy());
        e.act("digit".into(), 9, String::new());
        let before = e.view().generation;
        e.act("right".into(), 0, String::new());
        e.act("digit".into(), 8, String::new());
        // (Edited while it was written: still to save.)
        e.saved(e.song_path(), before);
        assert!(e.view().dirty);
        e.saved(e.song_path(), e.view().generation);
        assert!(!e.view().dirty);
        // A new song is in no file, not in the last one's.
        e.act("new".into(), 0, String::new());
        assert_eq!(e.song_path(), "");
        // An import finished over a song changed meanwhile waits.
        e.act("digit".into(), 4, String::new());
        let midi = dir.path().join("tune.mid");
        std::fs::write(&midi, e.document_bytes("tune.mid".into()).unwrap()).unwrap();
        let midi = midi.to_string_lossy().into_owned();
        let was = e.view().generation;
        e.act("digit".into(), 6, String::new());
        assert!(!e.import_file(midi.clone(), -1, was).unwrap());
        assert!(e.view().dirty && e.view().imported.is_empty());
        e.take_import();
        assert_eq!(e.view().imported, midi);
        assert!(e.import_file(midi, -1, e.view().generation).unwrap());
        // Names chosen without an extension, or with one put after it.
        let name = |n: &str| e.name_to_save(n.into(), "gp5".into());
        assert_eq!(name("Mr. Brownstone"), "Mr. Brownstone.gp5");
        assert_eq!(name("a.mid (1)"), "a.mid (1).gp5");
        assert_eq!(name("a.PDF"), "a.PDF");
        assert_eq!(name("a.mxl"), "a.mxl");
        e.write_file(p.to_string_lossy().into_owned(), b"no song".to_vec())
            .unwrap();
        assert!(e.open_file(p.to_string_lossy().into_owned()).is_err());
        e.write_file(
            p.to_string_lossy().into_owned(),
            e.document_bytes("x.gp5".into()).unwrap(),
        )
        .unwrap();
        e.open_file(p.to_string_lossy().into_owned()).unwrap();
        e.pause();
        drop(e);
        let e = Engine::new(dir.path().to_string_lossy().into_owned());
        assert_eq!(e.reopen_last(), p.to_string_lossy());
    }
}
