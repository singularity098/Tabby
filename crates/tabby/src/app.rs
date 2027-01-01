//! The desktop app: the window's callbacks wired to `tabby-core`'s session,
//! and what the window shows kept in step with it.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration as StdDuration, Instant};

use slint::platform::Key;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tabby_core::files::{self, Kind};
use tabby_core::layout::{self, Layout, Style};
use tabby_core::original::Original;
use tabby_core::settings::{LastSong, Settings};
use tabby_core::tablature::doc::{self as tdoc, Duration, DYNAMICS};
use tabby_core::{Editor, Effect, NoteRef, Session, GM_PROGRAMS, TUNINGS};

use crate::{
    About, Browser, Crumb, Edit, EffectItem, EffectRow, FileItem, Files, Fret, FretDot,
    FxGroupItem, LibDir, MainWindow, Prefs, RowItem, Theme, TrackItem, Tracks, Transport,
};

use crate::pills::Pills;
use crate::update;

/// Opens a page in the browser.
/// The update check (see `update.rs`), for as long as the window lives.
fn start_update_check(ui: &MainWindow) {
    let Some(dir) = tabby_core::settings::config_dir() else {
        return;
    };
    let watch = Rc::new(RefCell::new(update::Watch::new(
        dir.join("update.json"),
        "singularity098/tabby",
        "Tabby",
        env!("CARGO_PKG_VERSION"),
    )));
    let show = {
        let ui = ui.as_weak();
        let watch = watch.clone();
        Rc::new(move || {
            let Some(ui) = ui.upgrade() else { return };
            let about = ui.global::<About>();
            let shown = watch.borrow_mut().shown();
            about.set_update_check(shown.check);
            about.set_update_status(shown.status.clone().into());
            about.set_update_newer(shown.newer);
            about.set_update_dev(shown.dev);
            about.set_update_notice(shown.notice.into());
        })
    };
    let about = ui.global::<About>();
    about.on_set_update_check({
        let (watch, show) = (watch.clone(), show.clone());
        move |on| {
            watch.borrow_mut().set_enabled(on);
            show();
        }
    });
    about.on_set_update_dev({
        let (watch, show) = (watch.clone(), show.clone());
        move |dev| {
            watch.borrow_mut().set_dev(dev);
            show();
        }
    });
    about.on_check_update_now({
        let (watch, show) = (watch.clone(), show.clone());
        move || {
            watch.borrow_mut().check_now();
            show();
        }
    });
    about.on_open_update({
        let watch = watch.clone();
        move || open_page(&watch.borrow().page_url())
    });
    about.on_dismiss_update({
        let (watch, show) = (watch.clone(), show.clone());
        move || {
            watch.borrow_mut().dismiss();
            show();
        }
    });
    show();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(500),
        move || {
            if watch.borrow_mut().tick() {
                show();
            }
        },
    );
    std::mem::forget(timer);
}

fn open_page(url: &str) {
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(url).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = r {
        log::warn!("could not open {url}: {e}");
    }
}

/// How long before a spinner shows on what is waited on: anything quicker
/// needs none.
const SPIN_AFTER: StdDuration = StdDuration::from_millis(300);

/// What a spinner shows on while a network share is waited on (always in
/// the path bar too).
#[derive(Debug, Clone, PartialEq)]
enum WaitOn {
    Bar,
    /// A folder's pill.
    Pill(usize),
    /// A row of the listing.
    Row(PathBuf),
}

/// Something on a network share being waited on (see [`App::when_ready`]).
struct Waiting {
    gen: u64,
    since: Instant,
    on: WaitOn,
    then: Box<dyn FnOnce(&mut App)>,
    shown: bool,
}

/// Reads what is at `p` once, so it is there to read again at once: a
/// share mounted, a folder listed, a file read through (or the archive a
/// path inside one is in). What goes wrong is found again by the reading
/// that follows.
fn warm_up(p: &Path) {
    let p = files::local(p).unwrap_or_else(|_| p.to_path_buf());
    let mut q = Some(p.as_path());
    while let Some(d) = q {
        if d.is_dir() {
            if let Ok(r) = std::fs::read_dir(d) {
                let _ = r.count();
            }
            return;
        }
        if d.is_file() {
            if let Ok(mut f) = std::fs::File::open(d) {
                let _ = std::io::copy(&mut f, &mut std::io::sink());
            }
            return;
        }
        q = d.parent();
    }
}

fn ss(s: impl AsRef<str>) -> SharedString {
    SharedString::from(s.as_ref())
}

fn strings_model(v: Vec<String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        v.into_iter().map(SharedString::from).collect::<Vec<_>>(),
    ))
}

macro_rules! on {
    ($app:expr, $target:expr, $method:ident, |$a:ident $(, $arg:ident : $t:ty)*| $body:expr) => {{
        let weak = Rc::downgrade(&$app);
        $target.$method(move |$($arg: $t),*| {
            if let Some(app) = weak.upgrade() {
                match app.try_borrow_mut() {
                    Ok(mut guard) => {
                        let $a: &mut App = &mut guard;
                        $body;
                        $a.sync();
                    }
                    Err(_) => log::warn!("ignored a re-entrant call to {}", stringify!($method)),
                }
            }
        });
    }};
}

use tabby_core::actions::SIGNATURES;

const ZOOMS: [f32; 10] = [0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.4, 1.5, 1.75, 2.0];
const TAB_SIZES: [f32; 13] = [
    0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.25, 1.4, 1.6, 1.8, 2.0, 2.5,
];

use tabby_core::view::{
    drum_name, track_detail, FxGroup, BEAT_EFFECTS, BEAT_TOGGLES, FX_GROUPS, FX_TOGGLES,
    NOTE_EFFECTS,
};

thread_local! {
    /// The app, for work finished on other threads.
    static APP: RefCell<Weak<RefCell<App>>> = const { RefCell::new(Weak::new()) };
    /// Files dropped on the window (or handed over by a later start), to
    /// open on the next tick.
    static DROPPED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// Opens files from outside once the app is free (it may be busy now, with
/// a dialog open).
pub(crate) fn open_soon(paths: Vec<PathBuf>) {
    DROPPED.with(|d| d.borrow_mut().extend(paths));
}

/// A press anywhere leaves the box being typed in (one in the box itself
/// goes back into it), so what was typed is there for the button pressed:
/// Save, say.
fn leave_typing(ui: &MainWindow) {
    if !ui.global::<Edit>().get_typing_in().is_empty() {
        ui.invoke_focus_tab();
    }
}

/// A file to import: which tune of it, and (reopening the last song) where
/// the cursor goes.
type ImportJob = (PathBuf, Option<u32>, Option<LastSong>);

/// An import finished, on its own thread.
struct Imported {
    job: ImportJob,
    result: Result<(tdoc::Document, Option<Original>), String>,
}

/// What a layout was made for (see [`App::relayout`]).
type LaidFor = (
    u64,
    i32,
    usize,
    Option<(usize, usize)>,
    i32,
    u8,
    Vec<NoteRef>,
);

pub struct App {
    ui: slint::Weak<MainWindow>,
    s: Session,
    width: f32,
    layout: Layout,
    /// What the layout was made for: (generation, width, track, selection,
    /// scale, view, notes picked).
    laid: LaidFor,
    /// The row the cursor was last seen in (the view scrolls when it
    /// changes).
    last_row: usize,
    /// The file browser: the folder shown and what's in it.
    browser_dir: Option<PathBuf>,
    /// The folders shown, in order, and the one of them shown now (Back and
    /// Forward go through them).
    history: Vec<PathBuf>,
    history_pos: usize,
    /// The scale the tab is drawn at (the zoom, and pages fitted to the
    /// view's width).
    scale: f32,
    entries: Vec<files::Entry>,
    shown: Vec<usize>,
    rows: Rc<VecModel<RowItem>>,
    /// The fretboard as last handed over (None: to hand over again).
    fret: Option<tabby_core::fretboard::Board>,
    toast_until: Option<Instant>,
    timer: slint::Timer,
    reveal: i32,
    last_cursor: (usize, usize, usize, usize),
    fullscreen: bool,
    /// The window's place was kept for next time (on closing).
    window_kept: bool,
    /// The search below the browser's folder: its words, when it is due
    /// to start, whether it is still looking, whether the list shows its
    /// results. Each search has a number; results of older ones are
    /// dropped.
    search: String,
    search_due: Option<Instant>,
    /// The folder searched, which results are shown relative to.
    search_top: PathBuf,
    searching: bool,
    /// The file last opened from the search results: the browser goes to its
    /// folder once the search is cleared.
    found_open: Option<PathBuf>,
    in_results: bool,
    search_gen: std::sync::Arc<std::sync::atomic::AtomicU64>,
    search_tx: std::sync::mpsc::Sender<(u64, Option<Vec<files::Entry>>)>,
    search_rx: std::sync::mpsc::Receiver<(u64, Option<Vec<files::Entry>>)>,
    /// The folders' pills (laid out apart from the App).
    pills: Rc<RefCell<Pills>>,
    /// A network share waited on: what to do once it has answered.
    waiting: Option<Waiting>,
    wait_gen: u64,
    wait_tx: std::sync::mpsc::Sender<u64>,
    wait_rx: std::sync::mpsc::Receiver<u64>,
    /// The file importing in the background (its row shows a spinner), and
    /// the song open when that began, with its changes.
    importing: Option<PathBuf>,
    import_over: (u64, u64),
    /// One chosen since: imported next, in its place.
    import_next: Option<ImportJob>,
    import_tx: std::sync::mpsc::Sender<Imported>,
    import_rx: std::sync::mpsc::Receiver<Imported>,
}

/// The window's size last time, if it's a size to open at.
fn settings_window(app: &Rc<RefCell<App>>) -> Option<tabby_core::settings::WindowPlace> {
    app.borrow()
        .s
        .settings
        .window
        .filter(|p| p.width >= 400 && p.height >= 300 && p.width < 20000 && p.height < 20000)
}

/// The most search results listed.
const SEARCH_LIMIT: usize = 2000;

/// A browser folder as it is named on its pill.
fn folder_label(d: &Path) -> String {
    d.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| d.to_string_lossy().into_owned())
}

impl App {
    pub fn start(
        ui: &MainWindow,
        settings: Settings,
        opts: crate::StartOptions,
    ) -> anyhow::Result<Rc<RefCell<App>>> {
        let fullscreen = opts.fullscreen.unwrap_or(settings.fullscreen);
        let (search_tx, search_rx) = std::sync::mpsc::channel();
        let (wait_tx, wait_rx) = std::sync::mpsc::channel();
        let (import_tx, import_rx) = std::sync::mpsc::channel();
        let app = Rc::new(RefCell::new(App {
            ui: ui.as_weak(),
            s: Session::new(settings),
            width: 900.0,
            layout: Layout::default(),
            laid: (0, 0, 0, None, 0, 0, Vec::new()),
            last_row: usize::MAX,
            browser_dir: None,
            history: Vec::new(),
            history_pos: 0,
            scale: 1.0,
            entries: Vec::new(),
            shown: Vec::new(),
            rows: Rc::new(VecModel::default()),
            fret: None,
            toast_until: None,
            timer: slint::Timer::default(),
            reveal: 0,
            last_cursor: (usize::MAX, 0, 0, 0),
            fullscreen,
            window_kept: false,
            search: String::new(),
            search_due: None,
            search_top: PathBuf::new(),
            searching: false,
            found_open: None,
            in_results: false,
            search_gen: Default::default(),
            search_tx,
            search_rx,
            pills: Pills::new(ui),
            waiting: None,
            wait_gen: 0,
            wait_tx,
            wait_rx,
            importing: None,
            import_over: (0, 0),
            import_next: None,
            import_tx,
            import_rx,
        }));
        APP.with(|a| *a.borrow_mut() = Rc::downgrade(&app));
        Self::wire(&app, ui);
        {
            let mut a = app.borrow_mut();
            a.init_ui();
            // Changes a Tabby before this one ended without saving come
            // first; a file to open then asks about them, as ever.
            let kept = tabby_core::settings::config_dir().map(|d| d.join("recovery"));
            let told = kept.and_then(|d| a.s.recover(&d));
            if let Some(told) = &told {
                a.toast(told, false);
                open_soon(opts.open.into_iter().collect());
            } else if let Some(p) = opts.open {
                a.open_external(&p);
            } else if let Some(last) = a.s.song_to_reopen() {
                a.reopen(last);
            }
            if let Some(e) = a.s.player.error.clone() {
                // (With what was brought back, not over it.)
                let told = told.map_or(String::new(), |t| format!("{t}. "));
                a.toast(&format!("{told}{e}"), true);
            }
            // (Marking the song brought back or reopened.)
            a.filter_browser();
            a.sync();
        }
        let weak = Rc::downgrade(&app);
        app.borrow().timer.start(
            slint::TimerMode::Repeated,
            StdDuration::from_millis(30),
            move || {
                if let Some(app) = weak.upgrade() {
                    if let Ok(mut a) = app.try_borrow_mut() {
                        a.tick();
                    }
                }
            },
        );
        if fullscreen {
            ui.window().set_fullscreen(true);
            ui.set_fullscreen(true);
        }
        // As big as it was last time, and maximised if it was.
        if let Some(p) = settings_window(&app) {
            ui.set_start_width(p.width as f32);
            ui.set_start_height(p.height as f32);
        }
        if app.borrow().s.settings.maximized && !fullscreen {
            ui.window().set_maximized(true);
            ui.set_window_maximized(true);
        }
        // Once the window is up: maximised as it opened (for the title
        // bar's button and the frame), and back on a screen if the one it
        // was on last time is gone.
        let weak = Rc::downgrade(&app);
        slint::Timer::single_shot(StdDuration::ZERO, move || {
            if let Some(app) = weak.upgrade() {
                if let Ok(a) = app.try_borrow() {
                    a.settle_window();
                }
            }
        });
        // Files dropped on the window open as if opened from outside (on
        // the next tick: the app may be busy as the event comes).
        {
            use slint::winit_030::winit::event::{
                ElementState, MouseButton, TouchPhase, WindowEvent,
            };
            use slint::winit_030::{EventResult, WinitWindowAccessor};
            let weak = ui.as_weak();
            ui.window().on_winit_window_event(move |w, e| {
                match e {
                    // A touch screen comes as touches, not mouse presses
                    // (winit drops the mouse presses the system makes of
                    // them): the file browser then opens with a tap, as
                    // on a phone, and with a double-click again once the
                    // mouse is back. Set before Slint sees the touch.
                    WindowEvent::Touch(t) => {
                        if let Some(ui) = weak.upgrade() {
                            ui.global::<Theme>().set_finger(true);
                            if t.phase == TouchPhase::Started {
                                leave_typing(&ui);
                            }
                        }
                    }
                    WindowEvent::MouseInput {
                        state: ElementState::Pressed,
                        button,
                        ..
                    } => {
                        if let Some(ui) = weak.upgrade() {
                            ui.global::<Theme>().set_finger(false);
                            leave_typing(&ui);
                            // The mouse's side buttons: Back and Forward in
                            // the file browser, wherever the pointer is.
                            let b = ui.global::<Browser>();
                            match button {
                                MouseButton::Back if b.get_open() => b.invoke_back(),
                                MouseButton::Forward if b.get_open() => b.invoke_forward(),
                                _ => {}
                            }
                        }
                    }
                    WindowEvent::MouseWheel { .. } => {
                        if let Some(ui) = weak.upgrade() {
                            ui.global::<Theme>().set_finger(false);
                        }
                    }
                    WindowEvent::DroppedFile(p) => open_soon(vec![p.clone()]),
                    // Maximised or restored however it happened (the window
                    // manager too: dragging a maximised window's title bar
                    // restores it), so the restore button and the resize
                    // edges follow.
                    WindowEvent::Resized(_) => {
                        let mut maximized = None;
                        w.with_winit_window(|w| {
                            if w.is_minimized() != Some(true) && w.fullscreen().is_none() {
                                maximized = Some(w.is_maximized());
                            }
                        });
                        if let (Some(m), Some(ui)) = (maximized, weak.upgrade()) {
                            if ui.get_window_maximized() != m {
                                ui.set_window_maximized(m);
                            }
                        }
                    }
                    _ => {}
                }
                EventResult::Propagate
            });
        }
        // Closing the window asks about unsaved changes.
        let weak = Rc::downgrade(&app);
        ui.window().on_close_requested(move || {
            if let Some(app) = weak.upgrade() {
                // (Busy: a dialog is open, to be answered first.)
                let Ok(mut a) = app.try_borrow_mut() else {
                    return slint::CloseRequestResponse::KeepWindowShown;
                };
                if !a.confirm_discard() {
                    a.sync();
                    return slint::CloseRequestResponse::KeepWindowShown;
                }
                a.s.forget_unsaved();
                a.remember_window();
            }
            slint::CloseRequestResponse::HideWindow
        });
        Ok(app)
    }

    /// The window as it opened: its maximised state shown, and moved onto
    /// a screen when none holds its corner (a screen unplugged since).
    fn settle_window(&self) {
        let ui = self.ui();
        if self.s.settings.maximized && !self.fullscreen {
            // Again once it has settled: sizing it to fit its contents as it
            // opens can take the maximising off.
            let weak = self.ui.clone();
            slint::Timer::single_shot(StdDuration::from_millis(250), move || {
                let Some(ui) = weak.upgrade() else { return };
                use slint::winit_030::WinitWindowAccessor;
                ui.window().with_winit_window(|w| w.set_maximized(true));
                ui.window().set_maximized(true);
                ui.set_window_maximized(true);
            });
        }
        ui.set_window_maximized(ui.window().is_maximized() || self.s.settings.maximized);
        self.with_winit(|w| {
            let Ok(at) = w.outer_position() else { return };
            let on_screen = w.available_monitors().any(|m| {
                let (p, s) = (m.position(), m.size());
                // Its top left corner, or a bit right of it (where the
                // title bar can be grabbed), on this screen.
                let (x, y) = (at.x + 60, at.y + 20);
                x >= p.x && y >= p.y && x < p.x + s.width as i32 && y < p.y + s.height as i32
            });
            if !on_screen {
                if let Some(m) = w
                    .primary_monitor()
                    .or_else(|| w.available_monitors().next())
                {
                    let p = m.position();
                    w.set_outer_position(slint::winit_030::winit::dpi::PhysicalPosition::new(
                        p.x + 40,
                        p.y + 40,
                    ));
                }
            }
        });
    }

    /// Keeps where the window is, how big, and whether it is maximised,
    /// for next time (its size and place when maximised are those it
    /// goes back to).
    fn remember_window(&mut self) {
        // Once, while the window is still up (closing hides it first).
        if self.fullscreen || std::mem::replace(&mut self.window_kept, true) {
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };
        let maximized = ui.window().is_maximized();
        let mut place = None;
        self.with_winit(|w| {
            if maximized || w.is_minimized() == Some(true) {
                return;
            }
            let size = w.inner_size();
            let at = w.outer_position().ok();
            let k = ui.window().scale_factor().max(0.1);
            place = Some(tabby_core::settings::WindowPlace {
                x: at.map(|p| p.x),
                y: at.map(|p| p.y),
                width: (size.width as f32 / k).round() as u32,
                height: (size.height as f32 / k).round() as u32,
            });
        });
        self.s.settings.maximized = maximized;
        if place.is_some() {
            self.s.settings.window = place;
        }
    }

    fn ui(&self) -> MainWindow {
        self.ui.upgrade().expect("the window is gone")
    }

    pub fn shutdown(&mut self) {
        self.remember_window();
        // (Ended some other way than by closing the window: not asked about.)
        self.s.keep_unsaved_now();
        self.s.remember_song(true);
        self.s.player.pause();
        self.s.settings.save();
    }

    fn wire(app: &Rc<RefCell<App>>, ui: &MainWindow) {
        let e = ui.global::<Edit>();
        on!(app, e, on_set_width, |a, w: f32| a.width = w);
        {
            let weak = Rc::downgrade(app);
            e.on_handle_key(
                move |text: SharedString, ctrl: bool, shift: bool, alt: bool| {
                    let Some(app) = weak.upgrade() else {
                        return false;
                    };
                    let Ok(mut a) = app.try_borrow_mut() else {
                        return false;
                    };
                    let handled = a.key(&text, ctrl, shift, alt);
                    if handled {
                        a.sync();
                    }
                    handled
                },
            );
        }
        on!(
            app,
            e,
            on_click,
            |a, x: f32, y: f32, shift: bool, ctrl: bool| a.click(x, y, shift, ctrl)
        );
        on!(
            app,
            e,
            on_drag_select,
            |a, x0: f32, y0: f32, x1: f32, y1: f32, add: bool| a.drag_select(x0, y0, x1, y1, add)
        );
        on!(app, e, on_set_dark_pages, |a, on: bool| {
            a.s.settings.dark_pages = on;
            a.s.settings.save();
        });
        on!(app, e, on_double_click, |a, x: f32, y: f32| {
            a.click(x, y, false, false);
            a.s.seek_to_cursor();
        });
        on!(app, e, on_set_base, |a, b: i32| a
            .s
            .editor
            .set_duration(b as u8));
        on!(app, e, on_set_dots, |a, d: i32| a
            .s
            .editor
            .set_dots(d.clamp(0, 2) as u8));
        {
            let ui = ui.as_weak();
            e.on_leave_field(move || {
                if let Some(ui) = ui.upgrade() {
                    ui.invoke_focus_tab();
                }
            });
        }
        on!(app, e, on_typing, |a, field: SharedString| a
            .s
            .start_typing(&field));
        on!(app, e, on_left_typing, |a, field: SharedString| a
            .s
            .stop_typing(&field));
        on!(app, e, on_set_tuplet, |a, n: i32| a
            .s
            .editor
            .set_tuplet(n as u8));
        on!(app, e, on_make_rest, |a| a.s.editor.make_rest());
        on!(app, e, on_set_dynamic, |a, i: i32| a
            .s
            .editor
            .set_velocity(DYNAMICS[i.clamp(0, 7) as usize].1));
        on!(
            app,
            e,
            on_effect,
            |a, id: SharedString| if let Some(fx) = Effect::from_id(&id) {
                a.s.editor.toggle(fx)
            }
        );
        on!(app, e, on_set_text, |a, t: SharedString| {
            a.s.typed("text", |s| s.editor.set_text(&t));
        });
        on!(app, e, on_set_voice, |a, v: i32| a
            .s
            .editor
            .set_voice(v as usize));
        on!(app, e, on_transpose, |a, d: i32| a.transpose(d));
        on!(app, e, on_move_string, |a, up: bool| a
            .s
            .editor
            .move_string(up));
        on!(app, e, on_undo, |a| a.s.editor.undo());
        on!(app, e, on_redo, |a| a.s.editor.redo());
        on!(app, e, on_copy, |a| {
            a.s.editor.copy();
            a.toast("Copied", false);
        });
        on!(app, e, on_cut, |a| a.s.editor.cut());
        on!(app, e, on_paste, |a| a.paste());
        on!(app, e, on_delete_beat, |a| if !a.s.editor.delete_picked() {
            a.s.editor.delete_beat()
        });
        on!(app, e, on_insert_beat, |a| a.s.editor.insert_beat());
        on!(app, e, on_set_signature, |a, i: i32| {
            let sig = a
                .signature_list()
                .get(i as usize)
                .copied()
                .unwrap_or((4, 4));
            a.s.editor.set_signature(sig);
        });
        on!(app, e, on_set_tempo, |a, t: SharedString| {
            if let Some(Err(e)) = a.s.typed("tempo", |s| s.editor.type_tempo(&t)) {
                a.toast(&e, true);
            }
        });
        on!(app, e, on_toggle_repeat_open, |a| a
            .s
            .editor
            .toggle_repeat_open());
        on!(app, e, on_set_repeat_times, |a, n: i32| a
            .s
            .editor
            .set_repeat(n.clamp(0, 32) as u8));
        on!(app, e, on_set_endings, |a, t: SharedString| {
            let bits = tabby_core::actions::parse_endings(&t);
            a.s.typed("endings", |s| {
                s.editor.with_measures(move |m| m.endings = bits)
            });
        });
        on!(app, e, on_set_marker, |a, t: SharedString| {
            a.s.typed("marker", |s| s.editor.set_marker(&t));
        });
        on!(app, e, on_set_key, |a, i: i32| a
            .s
            .editor
            .set_key((i - 7) as i8, false));
        on!(app, e, on_toggle_swing, |a| a.s.editor.toggle_swing());
        on!(app, e, on_insert_bar, |a| a.s.editor.insert_bar());
        on!(app, e, on_append_bar, |a| a.s.editor.append_bar());
        on!(app, e, on_delete_bars, |a| a.s.editor.delete_bars());
        on!(app, e, on_clear_bars, |a| a.s.editor.clear_bars());
        on!(app, e, on_pick_fx, |a, id: SharedString, i: i32| {
            if let Some(g) = FxGroup::by_id(&id) {
                g.pick(&mut a.s.editor, i.max(0) as usize);
            }
        });
        on!(app, e, on_set_view_mode, |a, i: i32| {
            a.s.settings.pages = i == 1;
            a.s.settings.save();
        });
        on!(app, e, on_set_notation, |a, i: i32| {
            let (staff, tab) = match i {
                1 => (false, true),
                2 => (true, false),
                _ => (true, true),
            };
            a.s.settings.show_staff = staff;
            a.s.settings.show_tab = tab;
            a.s.settings.save();
        });
        on!(app, e, on_zoom_tab, |a, d: i32| a.zoom_tab(d));

        let t = ui.global::<Tracks>();
        on!(app, t, on_select, |a, i: i32| a
            .s
            .editor
            .set_track(i as usize));
        on!(app, t, on_toggle_mute, |a, i: i32| {
            a.s.editor.toggle_mute(i as usize);
            a.s.update_audible();
        });
        on!(app, t, on_toggle_solo, |a, i: i32| {
            a.s.editor.toggle_solo(i as usize);
            a.s.update_audible();
        });
        on!(app, t, on_add, |a, kind: i32| {
            let n = a.s.editor.doc.tracks.len() + 1;
            a.s.editor
                .add_track(tabby_core::actions::new_track(kind, n));
        });
        on!(app, t, on_remove, |a, i: i32| a
            .s
            .editor
            .remove_track(i as usize));
        on!(app, t, on_merge, |a, i: i32| {
            let choices = a.s.editor.merge_choices();
            if let Some((other, name)) = choices.get(i.max(0) as usize).cloned() {
                match a.s.editor.merge_with(other) {
                    Ok(()) => {
                        a.s.update_audible();
                        a.toast(
                            &format!("Merged {name} into this track (Ctrl+Z takes it apart)"),
                            false,
                        );
                    }
                    Err(why) => a.toast(&why, true),
                }
            }
        });
        on!(app, t, on_set_panel_open, |a, open: bool| {
            a.s.settings.side_open = open;
            a.s.settings.save();
            a.ui().global::<Tracks>().set_panel_open(open);
        });
        on!(app, t, on_move, |a, i: i32, up: bool| a
            .s
            .editor
            .move_track(i as usize, up));
        on!(app, t, on_rename, |a, name: SharedString| {
            a.s.typed("rename", |s| s.act("rename", 0, &name));
        });
        on!(app, t, on_set_program, |a, p: i32| {
            let i = a.s.editor.cursor.track;
            a.s.editor
                .with_track(i, |t| t.program = p.clamp(0, 127) as u8);
        });
        on!(app, t, on_set_tuning, |a, k: i32, keep: bool| {
            if let Some((_, strings)) = TUNINGS.get(k as usize) {
                let i = a.s.editor.cursor.track;
                a.s.editor.set_tuning(i, strings.to_vec(), keep);
            }
        });
        on!(app, t, on_string_step, |a, s: i32, d: i32| a
            .s
            .editor
            .tune_string(s.max(0) as usize, d));
        on!(app, t, on_capo_step, |a, d: i32| {
            let i = a.s.editor.cursor.track;
            let c = (a.s.editor.doc.tracks[i].capo as i32 + d).clamp(0, 24) as u8;
            a.s.editor.with_track(i, |t| t.capo = c);
        });
        on!(app, t, on_add_string, |a, high: bool| a
            .s
            .editor
            .add_string(high));
        on!(app, t, on_remove_string, |a, high: bool| a
            .s
            .editor
            .remove_string(high));
        on!(app, t, on_set_volume, |a, v: f32| {
            let i = a.s.editor.cursor.track;
            a.s.editor
                .with_track(i, |t| t.volume = (v * 127.0).round() as u8);
        });
        on!(app, t, on_set_pan, |a, v: f32| {
            let i = a.s.editor.cursor.track;
            a.s.editor
                .with_track(i, |t| t.pan = (v * 127.0).round() as u8);
        });

        let p = ui.global::<Transport>();
        on!(app, p, on_play_pause, |a| a.play_pause());
        on!(app, p, on_stop, |a| a.s.stop());
        on!(app, p, on_prev_bar, |a| {
            a.s.editor.prev_bar();
            a.s.seek_to_cursor();
        });
        on!(app, p, on_next_bar, |a| {
            a.s.editor.next_bar();
            a.s.seek_to_cursor();
        });
        on!(app, p, on_set_speed, |a, i: i32| a.s.set_speed(
            tabby_core::session::SPEEDS[i.clamp(0, 10) as usize]
        ));
        on!(app, p, on_step_speed, |a, d: i32| a.s.step_speed(d > 0));
        on!(app, p, on_reset_speed, |a| a.s.set_speed(1.0));
        on!(app, p, on_pick_soundfont, |a, i: i32| {
            if let Some(p) = a.s.settings.soundfonts().get(i as usize).cloned() {
                a.s.choose_soundfont(&p);
            }
        });
        on!(app, p, on_choose_soundfont_dir, |a| a
            .choose_soundfont_dir());
        on!(app, p, on_toggle_loop, |a| {
            let on = !a.s.looping;
            a.s.set_looping(on);
        });
        on!(app, p, on_toggle_metronome, |a| {
            let on = !a.s.settings.metronome;
            a.s.set_metronome(on);
        });
        on!(app, p, on_toggle_count_in, |a| {
            let on = !a.s.settings.count_in;
            a.s.set_count_in(on);
        });
        on!(app, p, on_toggle_follow, |a| a.s.follow = !a.s.follow);
        let fr = ui.global::<Fret>();
        on!(app, fr, on_toggle, |a| {
            let ui = a.ui();
            let f = ui.global::<Fret>();
            f.set_shown(!f.get_shown());
            a.fret = None;
        });
        on!(app, p, on_cycle_soundfont, |a, d: i32| {
            a.s.cycle_soundfont(d);
            if a.s.settings.soundfonts().len() <= 1 {
                a.toast(
                    "Only the built-in sound: choose a folder of SF2 files in Settings",
                    false,
                );
            }
        });
        on!(app, p, on_set_volume, |a, v: f32| a.s.set_volume(v));
        on!(app, p, on_seek, |a, f: f32| {
            a.s.refresh();
            let ms = f as f64 * a.s.perf.end_ms;
            // The cursor goes there too.
            a.s.seek_ms(ms);
        });
        on!(app, p, on_set_sound, |a, i: i32| {
            a.s.set_sound(i.clamp(0, 2) as u8);
            if let Some(e) = a.s.player.original_error().filter(|_| i != 0) {
                a.toast(&format!("The original music can't be played: {e}"), true);
            }
        });

        let f = ui.global::<Files>();
        on!(app, f, on_new, |a| {
            if a.confirm_discard() {
                a.s.new_document();
            }
        });
        on!(app, f, on_open, |a| a.open_dialog(false));
        on!(app, f, on_import, |a| a.open_dialog(true));
        on!(app, f, on_save, |a| a.save());
        on!(app, f, on_save_as, |a| a.save_as());
        on!(app, f, on_export_text, |a| a.save_as());
        on!(app, f, on_print, |a| a.print());
        on!(app, f, on_open_recent, |a, i: i32| {
            if let Some(p) = a.s.settings.recent.get(i as usize).cloned() {
                a.open_external(&p);
            }
        });
        on!(
            app,
            f,
            on_set_info,
            |a, field: SharedString, value: SharedString| {
                a.s.typed(&field, |s| s.editor.set_info(&field, &value));
            }
        );

        let about = ui.global::<About>();
        about.set_version(
            update::version_line(
                env!("CARGO_PKG_VERSION"),
                update::build(),
                update::channel(),
            )
            .into(),
        );
        start_update_check(ui);
        about.on_open_page(|| open_page(env!("CARGO_PKG_REPOSITORY")));

        let pr = ui.global::<Prefs>();
        on!(app, pr, on_set_theme, |a, i: i32| {
            let names: Vec<String> = a
                .ui()
                .global::<Theme>()
                .get_names()
                .iter()
                .map(|s| s.to_string())
                .collect();
            if let Some(n) = names.get(i as usize) {
                a.s.settings.theme = n.clone();
                a.ui().global::<Theme>().set_index(i);
                a.s.settings.save();
            }
        });
        on!(app, pr, on_choose_soundfont_dir, |a| a
            .choose_soundfont_dir());
        on!(app, pr, on_set_paper, |a, i: i32| {
            a.s.settings.paper = if i == 1 { "Letter" } else { "A4" }.into();
            a.s.settings.save();
        });
        on!(app, pr, on_choose_soundfont_file, |a| {
            if let Some(p) = rfd::FileDialog::new()
                .set_title("A SoundFont")
                .add_filter("SoundFonts", &["sf2", "SF2"])
                .pick_file()
            {
                a.s.choose_soundfont(&p);
            }
        });
        on!(app, pr, on_pick_soundfont, |a, i: i32| {
            if let Some(p) = a.s.settings.soundfonts().get(i as usize).cloned() {
                a.s.choose_soundfont(&p);
            }
        });
        on!(app, pr, on_toggle_dark_pages, |a| {
            a.s.settings.dark_pages = !a.s.settings.dark_pages;
            a.s.settings.save();
        });
        on!(app, pr, on_toggle_audition, |a| {
            a.s.settings.audition = !a.s.settings.audition;
            a.s.settings.save();
        });
        on!(app, pr, on_toggle_reopen_last, |a| {
            a.s.settings.reopen_last = !a.s.settings.reopen_last;
            a.s.settings.save();
        });
        on!(app, pr, on_tab_size_step, |a, d: i32| a.zoom_tab(d));
        on!(app, pr, on_zoom_step, |a, d: i32| a.zoom_by(d));
        on!(app, pr, on_toggle_single_instance, |a| {
            a.s.settings.single_instance = !a.s.settings.single_instance;
            a.s.settings.save();
        });
        on!(app, pr, on_toggle_single_click, |a| {
            a.s.settings.single_click = !a.s.settings.single_click;
            a.s.settings.save();
        });
        on!(app, pr, on_toggle_native_wayland, |a| {
            a.s.settings.native_wayland = !a.s.settings.native_wayland;
            a.s.settings.save();
        });

        on!(app, ui, on_start_drag, |a| {
            a.with_winit(|w| {
                let _ = w.drag_window();
            });
            a.release_pointer();
        });
        on!(app, ui, on_start_resize, |a, dir: SharedString| {
            use slint::winit_030::winit::window::ResizeDirection as D;
            let d = match dir.as_str() {
                "n" => D::North,
                "s" => D::South,
                "e" => D::East,
                "w" => D::West,
                "ne" => D::NorthEast,
                "nw" => D::NorthWest,
                "se" => D::SouthEast,
                _ => D::SouthWest,
            };
            a.with_winit(|w| {
                let _ = w.drag_resize_window(d);
            });
            a.release_pointer();
        });
        on!(app, ui, on_minimize_window, |a| a
            .ui()
            .window()
            .set_minimized(true));
        on!(app, ui, on_toggle_maximize, |a| {
            let ui = a.ui();
            let m = !ui.window().is_maximized();
            ui.window().set_maximized(m);
            ui.set_window_maximized(m);
        });
        on!(app, ui, on_close_window, |a| {
            if a.confirm_discard() {
                a.s.forget_unsaved();
                a.shutdown();
                let _ = slint::quit_event_loop();
            }
        });
        on!(app, ui, on_toggle_fullscreen, |a| {
            a.fullscreen = !a.fullscreen;
            let ui = a.ui();
            ui.window().set_fullscreen(a.fullscreen);
            ui.set_fullscreen(a.fullscreen);
            a.s.settings.fullscreen = a.fullscreen;
            a.s.settings.save();
        });
        on!(app, ui, on_zoom_by, |a, d: i32| a.zoom_by(d));

        let b = ui.global::<Browser>();
        on!(app, b, on_activate, |a, i: i32| a.browser_activate(i));
        on!(app, b, on_back, |a| a.browser_history(-1));
        on!(app, b, on_forward, |a| a.browser_history(1));
        on!(app, b, on_up, |a| {
            if let Some(p) = a
                .browser_dir
                .as_ref()
                .and_then(|d| d.parent())
                .map(Path::to_path_buf)
            {
                a.browser_go_when_ready(p, WaitOn::Bar);
            }
        });
        on!(app, b, on_refresh, |a| {
            if let Some(d) = a.browser_dir.clone() {
                a.browser_go_when_ready(d, WaitOn::Bar);
            }
        });
        on!(app, b, on_go, |a, p: SharedString| a.browser_go_when_ready(
            files::untilde(p.as_str()),
            WaitOn::Bar
        ));
        on!(app, b, on_go_dir, |a, i: i32| {
            if let Some(d) = a.s.settings.library.get(i as usize).cloned() {
                a.browser_go_when_ready(d, WaitOn::Pill(i as usize));
            }
        });
        on!(app, b, on_find, |a| a.find());
        on!(app, b, on_home, |a| {
            match a.home_dir() {
                Some(d) => a.browser_go_when_ready(d, WaitOn::Bar),
                None => a.browser_go(None),
            }
        });
        on!(app, b, on_set_search, |a, t: SharedString| a.set_search(&t));
        on!(app, b, on_run_search, |a| {
            if a.search_due.is_some() {
                a.start_search();
            }
        });
        on!(app, pr, on_add_lib_dir, |a, t: SharedString| {
            let t = t.trim();
            let p = files::untilde(t);
            if files::is_remote(&p) {
                // A network share: mounted to check it.
                match files::local(&p) {
                    Ok(l) if l.is_dir() => a.add_lib_dir(p),
                    Ok(_) => a.toast(&format!("{t} isn't a folder"), true),
                    Err(e) => a.toast(&format!("{e:#}"), true),
                }
            } else if p.is_dir() {
                a.add_lib_dir(p);
            } else if !t.is_empty() {
                a.toast(&format!("{t} isn't a folder"), true);
            }
        });
        on!(app, pr, on_choose_lib_dir, |a| {
            let mut d =
                rfd::FileDialog::new().set_title("A folder of tab files, MIDI files or chiptunes");
            if let Some(dir) = a.browser_dir.clone().or_else(|| a.start_dir()) {
                d = d.set_directory(dir);
            }
            if let Some(dir) = d.pick_folder() {
                a.add_lib_dir(dir);
            }
        });
        on!(app, pr, on_use_browser_dir, |a| {
            if let Some(d) = a.browser_dir.clone() {
                a.add_lib_dir(d);
            }
        });
        on!(app, pr, on_remove_lib_dir, |a, i: i32| {
            let lib = &mut a.s.settings.library;
            if (i as usize) < lib.len() {
                let gone = lib.remove(i as usize);
                if a.s.settings.browser_home.as_ref() == Some(&gone) {
                    a.s.settings.browser_home = None;
                }
                a.s.settings.save();
                a.sync_browser();
            }
        });
        on!(app, pr, on_move_lib_dir, |a, i: i32, d: i32| {
            let lib = &mut a.s.settings.library;
            let j = i + d;
            if i >= 0 && j >= 0 && (i as usize) < lib.len() && (j as usize) < lib.len() {
                lib.swap(i as usize, j as usize);
                a.s.settings.save();
                a.sync_browser();
            }
        });
        on!(app, pr, on_set_home_dir, |a, i: i32| {
            if let Some(d) = a.s.settings.library.get(i as usize).cloned() {
                a.s.settings.browser_home = Some(d);
                a.s.settings.save();
                a.sync_browser();
            }
        });
        on!(app, b, on_set_filter, |a, _t: SharedString| a
            .filter_browser());
        on!(app, b, on_set_width, |a, w: f32| {
            a.s.settings.browser_width = w.clamp(120.0, 4000.0);
            a.s.settings.save();
        });
        on!(app, b, on_set_open, |a, open: bool| {
            a.s.settings.browser_open = open;
            a.s.settings.save();
            a.ui().global::<Browser>().set_open(open);
        });
    }

    fn with_winit(&self, f: impl FnOnce(&slint::winit_030::winit::window::Window)) {
        use slint::winit_030::WinitWindowAccessor;
        self.ui().window().with_winit_window(f);
    }

    /// Once the window manager has taken a move or resize over, the
    /// button's release goes to it: the element pressed is let go of here.
    fn release_pointer(&self) {
        let weak = self.ui.clone();
        slint::Timer::single_shot(StdDuration::ZERO, move || {
            let Some(ui) = weak.upgrade() else { return };
            let w = ui.window();
            w.dispatch_event(slint::platform::WindowEvent::PointerReleased {
                position: slint::LogicalPosition::new(-1.0, -1.0),
                button: slint::platform::PointerEventButton::Left,
            });
            w.dispatch_event(slint::platform::WindowEvent::PointerExited);
        });
    }

    fn zoom(&self) -> f32 {
        let z = self.s.settings.zoom;
        if z.is_finite() {
            z.clamp(ZOOMS[0], ZOOMS[ZOOMS.len() - 1])
        } else {
            1.0
        }
    }

    fn apply_zoom(&self) {
        let ui = self.ui();
        let w = ui.window();
        let mut system = 1.0;
        self.with_winit(|win| system = win.scale_factor() as f32);
        let sf = system * self.zoom();
        ui.set_zoom(self.zoom());
        if (w.scale_factor() - sf).abs() < 1e-4 {
            return;
        }
        let size = w.size();
        w.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: sf });
        w.dispatch_event(slint::platform::WindowEvent::Resized {
            size: size.to_logical(sf),
        });
    }

    fn zoom_by(&mut self, d: i32) {
        let z = self.zoom();
        let nearest = ZOOMS
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - z).abs().total_cmp(&(b.1 - z).abs()))
            .map_or(2, |(i, _)| i);
        let next = match d {
            0 => 1.0,
            _ => ZOOMS[(nearest as i32 + d.signum()).clamp(0, ZOOMS.len() as i32 - 1) as usize],
        };
        self.s.settings.zoom = next;
        self.s.settings.save();
        self.apply_zoom();
        self.toast(&format!("Zoom {}%", (next * 100.0).round()), false);
    }

    fn toast(&mut self, msg: &str, error: bool) {
        let ui = self.ui();
        ui.set_toast(ss(msg));
        ui.set_toast_error(error);
        self.toast_until =
            Some(Instant::now() + StdDuration::from_millis(if error { 5000 } else { 2200 }));
    }

    /// A toast that isn't an error but takes reading: left up longer.
    fn warn(&mut self, msg: &str) {
        self.toast(msg, false);
        self.toast_until = Some(Instant::now() + StdDuration::from_millis(8000));
    }

    fn init_ui(&mut self) {
        let ui = self.ui();
        let names: Vec<String> = ui
            .global::<Theme>()
            .get_names()
            .iter()
            .map(|s| s.to_string())
            .collect();
        if let Some(i) = names.iter().position(|n| *n == self.s.settings.theme) {
            ui.global::<Theme>().set_index(i as i32);
        }
        ui.global::<Edit>()
            .set_rows(ModelRc::from(self.rows.clone()));
        ui.global::<Edit>()
            .set_keys(strings_model(tabby_core::view::key_names()));
        let t = ui.global::<Tracks>();
        t.set_programs(strings_model(
            GM_PROGRAMS
                .iter()
                .enumerate()
                .map(|(i, n)| format!("{} {n}", i + 1))
                .collect(),
        ));
        t.set_tunings(strings_model(
            TUNINGS.iter().map(|t| t.0.to_string()).collect(),
        ));
        let p = ui.global::<Transport>();
        p.set_speeds(strings_model(
            tabby_core::session::SPEEDS
                .iter()
                .map(|s| format!("{}%", (s * 100.0).round()))
                .collect(),
        ));
        ui.global::<Prefs>()
            .set_themes(ui.global::<Theme>().get_names());
        ui.global::<Browser>()
            .set_open(self.s.settings.browser_open);
        let bw = self.s.settings.browser_width;
        ui.global::<Browser>().set_width(if bw.is_finite() {
            bw.clamp(180.0, 4000.0)
        } else {
            280.0
        });
        ui.global::<Tracks>()
            .set_panel_open(self.s.settings.side_open);
        self.apply_zoom();
        // Not back in a network share: starting Tabby shouldn't spin up its
        // disks (home instead, unless home is one).
        let dir = self
            .s
            .settings
            .browser_dir
            .clone()
            .filter(|d| !files::is_remote(d));
        self.browser_go(dir);
    }

    // ------------------------------------------------------------- files

    /// Asks whether to save unsaved changes; false to stay.
    fn confirm_discard(&mut self) -> bool {
        if !self.s.editor.dirty {
            return true;
        }
        let r = rfd::MessageDialog::new()
            .set_title("Tabby")
            .set_description(format!("Save the changes to {}?", self.doc_name()))
            .set_buttons(rfd::MessageButtons::YesNoCancel)
            .show();
        match r {
            rfd::MessageDialogResult::Yes => {
                self.save();
                !self.s.editor.dirty
            }
            rfd::MessageDialogResult::No => true,
            _ => false,
        }
    }

    fn doc_name(&self) -> String {
        let t = self.s.editor.doc.info.title.trim();
        if t.is_empty() {
            "the song".into()
        } else {
            format!("“{t}”")
        }
    }

    fn start_dir(&self) -> Option<PathBuf> {
        let last = self.s.settings.last_dir.clone();
        last.filter(|d| d.is_dir()).or_else(files::home)
    }

    fn open_dialog(&mut self, import: bool) {
        let mut d = rfd::FileDialog::new();
        if let Some(dir) = self.start_dir() {
            d = d.set_directory(dir);
        }
        let tab = files::open_extensions();
        let imp = files::import_extensions();
        let upper = |v: &[&str]| -> Vec<String> {
            v.iter()
                .flat_map(|e| [e.to_string(), e.to_uppercase()])
                .collect()
        };
        d = if import {
            d.set_title("Import a MIDI file or chiptune as tab")
                .add_filter("MIDI files and chiptunes", &upper(&imp))
                .add_filter("MIDI files", &upper(&["mid", "midi", "kar", "rmi"]))
        } else {
            let all: Vec<&str> = tab.iter().chain(imp.iter()).copied().collect();
            d.set_title("Open tab")
                .add_filter(
                    "Tab files (Guitar Pro, Power Tab, TablEdit, MusicXML)",
                    &upper(&tab),
                )
                .add_filter("Everything Tabby reads", &upper(&all))
        };
        if let Some(p) = d.pick_file() {
            self.open_external(&p);
        }
    }

    /// Opens a file chosen outside the file browser (the command line, the
    /// Open dialog, a drop, the recent files), the browser going to its
    /// folder with it selected, to show the files beside it.
    pub(crate) fn open_external(&mut self, p: &Path) {
        let p = files::absolute(p);
        self.reveal_in_browser(&p);
        self.open_path(&p);
        // (Marking the file now open.)
        self.filter_browser();
    }

    /// The file browser showing the folder `p` is in, `p` selected and
    /// scrolled to.
    fn reveal_in_browser(&mut self, p: &Path) {
        let Some(dir) = p.parent().filter(|d| files::is_folder(d)) else {
            return;
        };
        if self.in_results || self.browser_dir.as_deref() != Some(dir) {
            self.browser_go(Some(dir.to_path_buf()));
        }
        let ui = self.ui();
        let b = ui.global::<Browser>();
        if let Some(i) = self.shown.iter().position(|&k| self.entries[k].path == p) {
            b.set_selected(i as i32);
            b.set_reveal(b.get_reveal() + 1);
            // Again once the list is laid out (at start-up it isn't yet).
            let weak = self.ui.clone();
            slint::Timer::single_shot(StdDuration::from_millis(200), move || {
                if let Some(ui) = weak.upgrade() {
                    let b = ui.global::<Browser>();
                    b.set_reveal(b.get_reveal() + 1);
                }
            });
        }
    }

    /// Opens a tab file or imports anything else, asking first about the
    /// song's changes; a file holding several tunes is gone into in the
    /// browser instead, to pick one.
    fn open_path(&mut self, p: &Path) {
        match files::kind(p) {
            Kind::Import => match files::tunes(p) {
                // Several tunes: the browser goes into the file, listing
                // them, to import one (and switch between them).
                Ok(tunes) if tunes.len() > 1 => {
                    self.ui().global::<Browser>().set_open(true);
                    self.s.settings.browser_open = true;
                    self.browser_go(Some(p.to_path_buf()));
                    self.toast(
                        &format!(
                            "{} holds {} tunes: {} one in the file browser to import it",
                            p.file_name()
                                .map(|n| n.to_string_lossy())
                                .unwrap_or_default(),
                            tunes.len(),
                            if self.s.settings.single_click {
                                "click"
                            } else {
                                "double-click"
                            }
                        ),
                        false,
                    );
                }
                Ok(tunes) => {
                    if self.confirm_discard() {
                        let sub = tunes.first().and_then(|t| t.sub);
                        self.import((p.to_path_buf(), sub, None));
                    }
                }
                Err(e) => self.toast(&e.to_string(), true),
            },
            _ if !self.confirm_discard() => {}
            _ => match self.s.open(p) {
                Ok(()) => {
                    self.s.editor.cursor = tabby_core::Cursor::default();
                    if let Some(w) = self.s.warning.take() {
                        self.warn(&w);
                    } else if self.s.path.is_none() {
                        self.toast(
                            "This file will be saved as Guitar Pro 5 (Tabby can't write this format back)",
                            false,
                        );
                    }
                }
                Err(e) => self.toast(&e.to_string(), true),
            },
        }
    }

    /// Brings back the song open last time (at start-up): a tab file
    /// opened, the cursor on its bar, or a chiptune imported again (in the
    /// background).
    fn reopen(&mut self, last: LastSong) {
        if files::kind(&last.path) == Kind::Import {
            self.import((last.path.clone(), last.sub, Some(last)));
            return;
        }
        match self.s.open(&last.path) {
            Ok(()) => {
                self.s.restore_place(&last);
                if let Some(w) = self.s.warning.take() {
                    self.warn(&w);
                }
            }
            Err(e) => log::warn!("couldn't reopen {}: {e}", last.path.display()),
        }
    }

    /// Imports in the background (a chiptune is played through to find
    /// its notes, which takes a moment). While another is importing, this
    /// one waits for it and takes its place.
    fn import(&mut self, job: ImportJob) {
        let p = job.0.clone();
        self.toast(
            &format!(
                "Importing {}…",
                p.file_name()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default()
            ),
            false,
        );
        self.toast_until = None;
        self.import_over = (self.s.song, self.s.editor.generation);
        if self.importing.replace(p).is_some() {
            self.import_next = Some(job);
            self.filter_browser();
            return;
        }
        self.filter_browser();
        let tx = self.import_tx.clone();
        std::thread::spawn(move || {
            let result = files::import_with_original(&job.0, job.1).map_err(|e| e.to_string());
            let _ = tx.send(Imported { job, result });
        });
    }

    /// An import finished in the background: its song opened (on a tick),
    /// unless something else was opened since.
    fn take_import(&mut self) {
        let Ok(Imported { job, result }) = self.import_rx.try_recv() else {
            return;
        };
        self.importing = None;
        let (song, generation) = self.import_over;
        let wanted = song == self.s.song;
        if let Some(next) = self.import_next.take().filter(|_| wanted) {
            self.import(next);
            self.import_over = (song, generation);
            return;
        }
        if self.ui().get_toast().starts_with("Importing ") {
            self.ui().set_toast(SharedString::new());
        }
        let (p, sub, last) = job;
        // (Changed since it was asked about: asked again.)
        let changed = generation != self.s.editor.generation;
        if wanted && (result.is_err() || !changed || self.confirm_discard()) {
            match result {
                Ok((doc, original)) => {
                    // Unchanged, it's not worth asking to save.
                    self.s.imported(doc, original, &p, sub);
                    self.s.editor.cursor = tabby_core::Cursor::default();
                    if let Some(last) = last {
                        self.s.restore_place(&last);
                    }
                    self.s.settings.add_recent(&p);
                    self.s.settings.save();
                    self.s.stop();
                    self.s.refresh();
                    let n = self.s.editor.doc.tracks.len();
                    self.toast(
                        &format!("Imported {n} track{} as tab", if n == 1 { "" } else { "s" }),
                        false,
                    );
                }
                Err(e) => self.toast(&e, true),
            }
        }
        // The tune imported marked in the browser.
        self.filter_browser();
        self.sync();
    }

    fn save(&mut self) {
        // (Nowhere to save to yet, or a format Tabby can't write.)
        if self.s.path.is_none() {
            self.save_as();
            return;
        }
        match self.s.save() {
            Ok(()) => self.toast("Saved", false),
            Err(e) => self.toast(&e.to_string(), true),
        }
    }

    /// Whether to write over a file the Save dialog didn't ask about (the
    /// extension was added after it).
    fn confirm_replace(&self, p: &Path) -> bool {
        let name = p.file_name().map(|n| n.to_string_lossy());
        let r = rfd::MessageDialog::new()
            .set_title("Tabby")
            .set_description(format!(
                "{} is already there. Replace it?",
                name.unwrap_or_default()
            ))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        r == rfd::MessageDialogResult::Yes
    }

    fn save_as(&mut self) {
        let mut d = rfd::FileDialog::new()
            .set_title("Save as")
            .set_file_name(self.s.suggested_name("gp5"))
            .add_filter("Guitar Pro 5", &["gp5"])
            .add_filter("MusicXML", &["musicxml"])
            .add_filter("Compressed MusicXML", &["mxl"])
            .add_filter("MIDI file", &["mid"])
            .add_filter("Text tab", &["txt"])
            .add_filter("PDF (the pages, to print)", &["pdf"]);
        if let Some(dir) = self.start_dir() {
            d = d.set_directory(dir);
        }
        if let Some(p) = d.save_file() {
            if tabby_core::tablature::doc::extension(&p.to_string_lossy()) == "pdf" {
                match self.write_pdf(&p) {
                    Ok(()) => self.toast(
                        &format!(
                            "Exported {}",
                            p.file_name()
                                .map(|n| n.to_string_lossy())
                                .unwrap_or_default()
                        ),
                        false,
                    ),
                    Err(e) => self.toast(&e.to_string(), true),
                }
                return;
            }
            let chosen = p;
            let p = files::with_extension(&chosen);
            if p != chosen && p.exists() && !self.confirm_replace(&p) {
                return;
            }
            match self.s.save_as(&p) {
                Ok(()) => {
                    let kind = files::kind(&p);
                    if kind == Kind::Tab {
                        let msg = match (&self.s.original, files::keeps_original(&p)) {
                            (Some(_), true) => "Saved, with the original game music in it",
                            (Some(_), false) => "Saved (the original game music is kept only in GP5 and compressed MusicXML)",
                            _ => "Saved",
                        };
                        self.toast(msg, false);
                    } else {
                        self.toast(
                            &format!(
                                "Exported {}",
                                p.file_name()
                                    .map(|n| n.to_string_lossy())
                                    .unwrap_or_default()
                            ),
                            false,
                        );
                    }
                }
                Err(e) => self.toast(&e.to_string(), true),
            }
        }
    }

    /// The cursor's track on pages, as a PDF.
    fn write_pdf(&self, p: &Path) -> anyhow::Result<()> {
        let st = &self.s.settings;
        let e = &self.s.editor;
        let sheets = tabby_core::print::sheets(
            &e.doc,
            e.cursor.track,
            st.page(),
            st.show_staff,
            st.show_tab || !st.show_staff,
        );
        let bytes = tabby_core::print::pdf(&sheets, &e.doc.info.title);
        files::write_whole(p, &bytes)
            .map_err(|err| anyhow::anyhow!("can't write {}: {err}", p.display()))
    }

    /// Prints: the pages as a PDF, opened in the system's viewer to print.
    fn print(&mut self) {
        let dir = std::env::temp_dir().join("tabby-print");
        let _ = std::fs::create_dir_all(&dir);
        // (Only plain characters: Windows' shell, which opens it, takes
        // some of the others for its own.)
        let name: String = self
            .s
            .suggested_name("pdf")
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || " -_.".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let p = dir.join(name);
        if let Err(e) = self.write_pdf(&p) {
            self.toast(&e.to_string(), true);
            return;
        }
        #[cfg(target_os = "windows")]
        let r = std::process::Command::new("cmd")
            .arg("/C")
            .arg("start")
            .arg("")
            .arg(&p)
            .spawn();
        #[cfg(target_os = "macos")]
        let r = std::process::Command::new("open").arg(&p).spawn();
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let r = std::process::Command::new("xdg-open").arg(&p).spawn();
        match r {
            Ok(_) => self.toast("Opened the pages to print", false),
            Err(_) => self.toast(&format!("The pages are in {}", p.display()), false),
        }
    }

    fn choose_soundfont_dir(&mut self) {
        let mut d = rfd::FileDialog::new().set_title("A folder of SoundFonts (SF2)");
        if let Some(cur) = &self.s.settings.soundfont_dir {
            d = d.set_directory(cur);
        }
        if let Some(dir) = d.pick_folder() {
            self.s.settings.soundfont_dir = Some(dir);
            self.s.settings.soundfont = None;
            self.s.settings.save();
            self.s.load_soundfont();
        }
    }

    // ------------------------------------------------------- file browser

    /// Shows a folder in the file browser (none: the first added, or home).
    fn browser_go(&mut self, dir: Option<PathBuf>) {
        // A network share (an smb:// URL, or a path in a mount that moved)
        // is mounted first.
        let mounted = |d: PathBuf| -> anyhow::Result<PathBuf> {
            if files::is_remote(&d) && !d.exists() {
                files::local(&d)
            } else {
                Ok(d)
            }
        };
        let dir = match dir.map(mounted).transpose() {
            Ok(d) => d,
            Err(e) => {
                self.toast(&format!("{e:#}"), true);
                return;
            }
        };
        // A folder, or an archive (or a folder in one), gone into.
        let dir = match dir.filter(|d| files::is_folder(d)) {
            Some(d) => Some(d),
            None => match self.home_dir().map(mounted).transpose() {
                Ok(d) => d,
                Err(e) => {
                    self.toast(&format!("{e:#}"), true);
                    files::home()
                }
            },
        };
        let Some(dir) = dir else { return };
        let ui = self.ui();
        let b = ui.global::<Browser>();
        match files::list_dir(&dir) {
            Ok(v) => {
                self.entries = v;
                b.set_status(SharedString::new());
            }
            Err(e) => {
                self.entries.clear();
                b.set_status(ss(e.to_string()));
            }
        }
        if self.browser_dir.as_ref() != Some(&dir) {
            b.set_serial(b.get_serial() + 1);
            b.set_selected(-1);
            b.set_filter(SharedString::new());
        }
        // A folder shown ends the search.
        self.found_open = None;
        self.end_search();
        self.search.clear();
        b.set_search(SharedString::new());
        if self.history.get(self.history_pos) != Some(&dir) {
            self.history.truncate(self.history_pos + 1);
            self.history.push(dir.clone());
            self.history_pos = self.history.len() - 1;
        }
        self.s.settings.browser_dir = Some(dir.clone());
        self.browser_dir = Some(dir);
        self.filter_browser();
        self.sync_browser();
    }

    /// Back (-1) or Forward (1) through the folders shown.
    fn browser_history(&mut self, step: isize) {
        let Some(pos) = self.history_pos.checked_add_signed(step) else {
            return;
        };
        let Some(dir) = self.history.get(pos).cloned() else {
            return;
        };
        // One deleted since is dropped from the history.
        if !files::is_remote(&dir) && !files::is_folder(&dir) {
            self.history.remove(pos);
            if step < 0 {
                self.history_pos -= 1;
            }
            self.toast(&format!("{} is gone", files::tilde(&dir)), true);
            self.sync_browser();
            return;
        }
        let d = dir.clone();
        self.when_ready(&dir, WaitOn::Bar, move |a| {
            a.history_pos = pos;
            a.browser_go(Some(d));
        });
    }

    /// The entries the filter lets through.
    fn filter_browser(&mut self) {
        let ui = self.ui();
        let b = ui.global::<Browser>();
        let f = b.get_filter().to_lowercase();
        self.shown = (0..self.entries.len())
            .filter(|&i| f.is_empty() || files::matches(&self.entries[i].name, &f))
            .collect();
        let root = self.search_top.clone();
        let in_results = self.in_results;
        let open = self.s.path.as_ref().or(self.s.imported_from.as_ref());
        let items: Vec<FileItem> = self
            .shown
            .iter()
            .map(|&i| {
                let e = &self.entries[i];
                FileItem {
                    name: ss(&e.name),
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
                    current: match e.tune {
                        Some(sub) => self.s.is_tune(&e.path, sub),
                        None => open == Some(&e.path),
                    },
                    detail: if in_results {
                        let parent = e.path.parent().unwrap_or(&root);
                        ss(parent
                            .strip_prefix(&root)
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_else(|_| parent.to_string_lossy().into_owned()))
                    } else {
                        SharedString::new()
                    },
                    waiting: self.waiting_row() == Some(e.path.as_path())
                        || (e.tune.is_none() && self.importing.as_ref() == Some(&e.path)),
                }
            })
            .collect();
        if b.get_selected() >= items.len() as i32 {
            b.set_selected(-1);
        }
        if self.in_results {
            let n = self.entries.len();
            b.set_status(ss(format!(
                "{}{n} found for “{}”{}",
                if self.searching { "Searching… " } else { "" },
                self.search.trim(),
                if n >= SEARCH_LIMIT {
                    " (the first ones)"
                } else {
                    ""
                }
            )));
        } else if b.get_status().is_empty() || !self.entries.is_empty() {
            b.set_status(ss(files::listing_status(&self.entries)));
        }
        b.set_items(ModelRc::new(VecModel::from(items)));
    }

    /// The name of what a search looks through: the archive one is inside
    /// of, else the browser's folder that the one shown is in ("": it is in
    /// none, so only below it).
    fn search_place(&self) -> String {
        let dir = self.browser_dir.as_deref();
        if let Some((archive, _)) = dir.and_then(files::in_archive) {
            return folder_label(&archive);
        }
        dir.and_then(|d| files::search_root(d, &self.s.settings.library))
            .map(|(folder, _)| folder_label(folder))
            .unwrap_or_default()
    }

    /// The browser's folders and path.
    fn sync_browser(&mut self) {
        let ui = self.ui();
        let b = ui.global::<Browser>();
        b.set_search_place(ss(self.search_place()));
        b.set_can_back(self.history_pos > 0);
        b.set_can_forward(self.history_pos + 1 < self.history.len());
        let cur = self.browser_dir.clone().unwrap_or_default();
        // Shares compare by URL: their local folder may move.
        let key = |p: &Path| {
            files::share_url(p)
                .map(PathBuf::from)
                .unwrap_or_else(|| p.to_path_buf())
        };
        let cur_key = key(&cur);
        let dirs: Vec<LibDir> = self
            .s
            .settings
            .library
            .iter()
            .map(|d| LibDir {
                label: ss(folder_label(d)),
                path: ss(files::tilde(d)),
                current: cur_key.starts_with(key(d)),
                remote: files::is_remote(d),
                home: self.s.settings.browser_home.as_ref() == Some(d),
                waiting: false,
                x: 0.0,
                line: 0,
            })
            .collect();
        {
            let pill = self.waiting_pill();
            let mut shown = dirs.clone();
            for (i, d) in shown.iter_mut().enumerate() {
                d.waiting = pill == Some(i);
            }
            self.pills.borrow_mut().set(shown);
        }
        let pr = ui.global::<Prefs>();
        pr.set_lib_dirs(ModelRc::new(VecModel::from(dirs)));
        pr.set_browser_dir(ss(files::tilde(&cur)));
        let home = files::home();
        let mut crumbs = Vec::new();
        // In a network share, its smb://host/share is the top level.
        let share = files::share_url(&cur);
        let share_depth = share.as_deref().map(|u| {
            u.trim_start_matches("smb://")
                .split('/')
                .filter(|s| !s.is_empty())
                .count()
                .saturating_sub(2)
        });
        let mut p = Some(cur.as_path());
        let mut level = 0;
        while let Some(d) = p {
            if share_depth == Some(level) {
                crumbs.push(Crumb {
                    label: ss(files::share_url(d).unwrap_or_default()),
                    path: ss(d.to_string_lossy()),
                });
                break;
            }
            level += 1;
            let label = if Some(d) == home.as_deref() {
                "~".to_string()
            } else {
                d.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| d.to_string_lossy().into_owned())
            };
            crumbs.push(Crumb {
                label: ss(label),
                path: ss(d.to_string_lossy()),
            });
            if Some(d) == home.as_deref() {
                break;
            }
            p = d.parent();
        }
        crumbs.reverse();
        b.set_crumbs(ModelRc::new(VecModel::from(crumbs)));
        b.set_path(ss(cur.to_string_lossy()));
        b.set_remote(share.is_some());
        b.set_can_up(cur.parent().is_some());
    }

    /// Where the browser starts: the home folder chosen in Settings, else
    /// the first of the folders, else the user's home.
    fn home_dir(&self) -> Option<PathBuf> {
        let st = &self.s.settings;
        let usable = |d: &PathBuf| files::is_share_url(d) || d.is_dir();
        st.browser_home
            .clone()
            .filter(usable)
            .or_else(|| st.library.iter().find(|d| usable(d)).cloned())
            .or_else(files::home)
    }

    fn add_lib_dir(&mut self, dir: PathBuf) {
        // A network share is kept as its smb:// URL (also one picked or
        // browsed to in its mount).
        let dir = if files::is_share_url(&dir) {
            dir
        } else {
            files::share_url(&dir).map(PathBuf::from).unwrap_or(dir)
        };
        if !self.s.settings.library.contains(&dir) {
            self.s.settings.library.push(dir.clone());
        }
        self.s.settings.save();
        self.browser_go(Some(dir));
    }

    // ------------------------------------------- network shares waited on

    /// Shows a folder once it is ready (see [`App::when_ready`]).
    fn browser_go_when_ready(&mut self, dir: PathBuf, on: WaitOn) {
        let d = dir.clone();
        self.when_ready(&dir, on, move |a| a.browser_go(Some(d)));
    }

    /// Does `then` once `path` is ready to read: at once, unless it is on a
    /// network share, which may take seconds to answer (its disks spinning
    /// up). Then it is read once in the background, with a spinner on what
    /// was clicked (and in the path bar), and `then` runs when it is done,
    /// reading it again quickly. Anything else asked of the browser
    /// meanwhile drops the wait.
    fn when_ready(&mut self, path: &Path, on: WaitOn, then: impl FnOnce(&mut App) + 'static) {
        self.end_wait();
        if !files::is_remote(path) {
            then(self);
            return;
        }
        self.wait_gen += 1;
        let gen = self.wait_gen;
        self.waiting = Some(Waiting {
            gen,
            since: Instant::now(),
            on,
            then: Box::new(then),
            shown: false,
        });
        let (tx, p) = (self.wait_tx.clone(), path.to_path_buf());
        std::thread::Builder::new()
            .name("share".into())
            .spawn(move || {
                warm_up(&p);
                let _ = tx.send(gen);
            })
            .ok();
    }

    /// Stops waiting (the share's answer, when it comes, is dropped).
    fn end_wait(&mut self) {
        if let Some(w) = self.waiting.take() {
            if w.shown {
                self.show_wait();
            }
        }
    }

    /// The spinners as `waiting` has them.
    fn show_wait(&mut self) {
        let shown = self.waiting.as_ref().is_some_and(|w| w.shown);
        self.ui().global::<Browser>().set_waiting(shown);
        let pill = self.waiting_pill();
        self.pills.borrow_mut().set_waiting(pill);
        self.filter_browser();
    }

    fn waiting_row(&self) -> Option<&Path> {
        match &self.waiting {
            Some(Waiting {
                on: WaitOn::Row(p),
                shown: true,
                ..
            }) => Some(p),
            _ => None,
        }
    }

    fn waiting_pill(&self) -> Option<usize> {
        match &self.waiting {
            Some(Waiting {
                on: WaitOn::Pill(i),
                shown: true,
                ..
            }) => Some(*i),
            _ => None,
        }
    }

    /// On each tick: the spinner once waiting takes a while, and what was
    /// waited for done once the share answers.
    fn wait_tick(&mut self) {
        while let Ok(gen) = self.wait_rx.try_recv() {
            if self.waiting.as_ref().map(|w| w.gen) != Some(gen) {
                continue;
            }
            let w = self.waiting.take().unwrap();
            if w.shown {
                self.show_wait();
            }
            (w.then)(self);
            self.sync();
        }
        if let Some(w) = self.waiting.as_mut() {
            if !w.shown && w.since.elapsed() >= SPIN_AFTER {
                w.shown = true;
                self.show_wait();
            }
        }
    }

    // ------------------------------------------------------------ search

    /// Ctrl+F: to the browser's search box, at its home folder, opening the
    /// browser if need be.
    fn find(&mut self) {
        let ui = self.ui();
        let b = ui.global::<Browser>();
        if !self.s.settings.browser_open {
            self.s.settings.browser_open = true;
            self.s.settings.save();
            b.set_open(true);
        }
        b.set_find_wanted(true);
        self.found_open = None;
        b.set_search(SharedString::new());
        self.set_search("");
        match self.home_dir() {
            Some(d) => self.when_ready(&d.clone(), WaitOn::Bar, move |a| {
                // (What was typed while a share answered stays.)
                let typed = a.ui().global::<Browser>().get_search();
                a.browser_go(Some(d));
                if !typed.is_empty() {
                    a.ui().global::<Browser>().set_search(typed.clone());
                    a.set_search(&typed);
                }
            }),
            None => self.browser_go(None),
        }
    }

    fn set_search(&mut self, text: &str) {
        self.search = text.to_string();
        if text.trim().is_empty() {
            let was = self.in_results;
            self.end_search();
            if was {
                // Back to the folder, keeping the filter.
                if let Some(d) = &self.browser_dir {
                    self.entries = files::list_dir(d).unwrap_or_default();
                }
                self.filter_browser();
            }
            if let Some(p) = self.found_open.take() {
                self.reveal_in_browser(&p);
            }
        } else {
            self.search_due = Some(Instant::now() + StdDuration::from_millis(300));
        }
    }

    /// Stops any search; the list is left as it is.
    fn end_search(&mut self) {
        use std::sync::atomic::Ordering;
        self.search_gen.fetch_add(1, Ordering::SeqCst);
        self.search_due = None;
        self.searching = false;
        self.in_results = false;
        let ui = self.ui();
        let b = ui.global::<Browser>();
        b.set_searching(false);
        b.set_in_results(false);
    }

    fn start_search(&mut self) {
        use std::sync::atomic::Ordering;
        self.search_due = None;
        let Some(dir) = self.browser_dir.clone() else {
            return;
        };
        let query = self.search.trim().to_string();
        if query.is_empty() {
            return;
        }
        let root = files::search_top(&dir, &self.s.settings.library);
        self.search_top = root.clone();
        let gen = self.search_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.in_results = true;
        self.searching = true;
        self.entries.clear();
        {
            let ui = self.ui();
            let b = ui.global::<Browser>();
            b.set_in_results(true);
            b.set_searching(true);
            b.set_serial(b.get_serial() + 1);
            b.set_selected(-1);
        }
        self.filter_browser();
        let (tx, current) = (self.search_tx.clone(), self.search_gen.clone());
        std::thread::spawn(move || {
            let mut count = 0;
            files::search(&root, &query, &mut |hits| {
                if current.load(Ordering::SeqCst) != gen {
                    return false;
                }
                count += hits.len();
                let _ = tx.send((gen, Some(hits)));
                count < SEARCH_LIMIT
            });
            let _ = tx.send((gen, None));
        });
    }

    /// Takes in what the search found since the last tick (and starts one
    /// that is due).
    fn take_search_results(&mut self) {
        use std::sync::atomic::Ordering;
        if self.search_due.is_some_and(|t| Instant::now() >= t) {
            self.start_search();
        }
        let gen = self.search_gen.load(Ordering::SeqCst);
        let mut changed = false;
        while let Ok((g, hits)) = self.search_rx.try_recv() {
            if g != gen || !self.in_results {
                continue;
            }
            changed = true;
            match hits {
                Some(h) => {
                    let room = SEARCH_LIMIT.saturating_sub(self.entries.len());
                    self.entries.extend(h.into_iter().take(room));
                }
                None => {
                    self.searching = false;
                    self.ui().global::<Browser>().set_searching(false);
                }
            }
        }
        if changed {
            self.filter_browser();
        }
    }

    /// A double-click in the browser: into a folder, open a tab file,
    /// import anything else.
    fn browser_activate(&mut self, i: i32) {
        let Some(e) = self
            .shown
            .get(i as usize)
            .and_then(|&k| self.entries.get(k))
            .cloned()
        else {
            return;
        };
        if self.in_results && !e.dir {
            self.found_open = Some(e.path.clone());
        }
        if e.dir {
            let p = e.path.clone();
            self.when_ready(&e.path, WaitOn::Row(e.path.clone()), move |a| {
                a.browser_go(Some(p))
            });
        } else if files::is_remote(&e.path) && e.tune.is_none() {
            // A file on a share: read through in the background first.
            let p = e.path.clone();
            self.when_ready(&e.path, WaitOn::Row(e.path.clone()), move |a| {
                if a.shown.iter().any(|&k| a.entries[k].path == p) {
                    a.open_path(&p);
                    a.filter_browser();
                }
            });
        } else if let Some(sub) = e.tune {
            // One of a file's tunes: imported, unless it is the one open
            // (unchanged). Unchanged, the song open isn't asked about.
            if (self.s.editor.dirty || !self.s.is_tune(&e.path, sub)) && self.confirm_discard() {
                self.import((e.path, sub, None));
            }
        } else {
            // (Which asks about changes, unless it only goes into a file
            // of tunes.)
            self.open_path(&e.path);
            self.filter_browser();
        }
    }

    // ------------------------------------------------------------ editing

    fn click(&mut self, x: f32, y: f32, shift: bool, ctrl: bool) {
        let voice = self.s.editor.cursor.voice;
        let k = self.scale;
        if let Some((m, v, b, s)) = layout::hit(&self.layout, x / k, y / k, voice) {
            if shift {
                self.s.editor.select_to(m);
            } else if ctrl {
                // A note added to (or taken from) those picked out.
                if let Some(s) = s {
                    self.s.editor.toggle_pick(NoteRef {
                        measure: m,
                        voice: v,
                        beat: b,
                        string: s,
                    });
                    self.s.editor.go(m, v, b, s);
                }
            } else {
                self.s.editor.selection = None;
                self.s.editor.picked.clear();
                let s = s.unwrap_or(self.s.editor.cursor.string);
                self.s.editor.go(m, v, b, s);
            }
            // The playing goes on from there (a plain click while it plays;
            // selecting while it plays leaves it be).
            let st = self.s.player.status();
            if !(st.playing || st.counting_in) || !(shift || ctrl) {
                self.s.seek_to_cursor();
            }
        }
    }

    /// A box dragged over the tab (in the sheet's pixels): the notes in
    /// it picked out (added to those picked, with Ctrl).
    fn drag_select(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, add: bool) {
        let k = self.scale;
        let (xa, xb) = (x0.min(x1) / k, x0.max(x1) / k);
        let (ya, yb) = (y0.min(y1) / k, y0.max(y1) / k);
        let l = &self.layout;
        let mut found = Vec::new();
        for r in &l.rows {
            for n in &r.notes {
                let y = r.y + tabby_core::paint::string_y(l, n.string as f32);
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
        self.s.editor.selection = None;
        self.s.editor.pick(found, add);
        if let Some(first) = self.s.editor.picked.first().copied() {
            if !add {
                self.s
                    .editor
                    .go(first.measure, first.voice, first.beat, first.string);
            }
        }
    }

    fn play_pause(&mut self) {
        let st = self.s.player.status();
        if !st.playing && !st.counting_in {
            // From the cursor, unless paused right there.
            self.s.refresh();
            let c = self.s.editor.cursor;
            let here = self
                .s
                .perf
                .beat_at(c.track, st.pos_ms)
                .map(|b| (b.measure, b.beat));
            if here != Some((c.measure, c.beat)) {
                self.s.seek_to_cursor();
            }
            self.s.update_loop();
        }
        self.s.play_pause();
    }

    /// Raises or lowers the notes, heard (or says why it can't).
    fn transpose(&mut self, d: i32) {
        if self.s.editor.transpose(d) {
            self.s.audition();
        } else {
            self.toast(tabby_core::actions::OFF_THE_NECK, true);
        }
    }

    fn paste(&mut self) {
        if let Err(e) = self.s.editor.paste() {
            self.toast(&e, true);
        }
    }

    /// A key on the tab; whether it was taken.
    fn key(&mut self, text: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(c) = text.chars().next() else {
            return false;
        };
        if ctrl && !alt && (c == 'f' || c == 'F') {
            self.find();
            return true;
        }
        let e = &mut self.s.editor;
        let is = |k: Key| c == char::from(k);
        let mut typed = false;
        if is(Key::LeftArrow) {
            if shift {
                let m = e
                    .selection
                    .map_or(e.cursor.measure, |s| s.1)
                    .saturating_sub(1);
                e.select_to(m);
            } else {
                e.selection = None;
                e.left();
            }
        } else if is(Key::RightArrow) {
            if shift {
                let m = e.selection.map_or(e.cursor.measure, |s| s.1) + 1;
                e.select_to(m);
            } else {
                e.selection = None;
                e.right();
            }
        } else if is(Key::UpArrow) {
            if ctrl {
                e.move_string(true);
            } else if alt {
                self.transpose(1);
            } else {
                e.up();
            }
        } else if is(Key::DownArrow) {
            if ctrl {
                e.move_string(false);
            } else if alt {
                self.transpose(-1);
            } else {
                e.down();
            }
        } else if is(Key::Home) {
            e.home();
        } else if is(Key::End) {
            e.end();
        } else if is(Key::PageUp) {
            e.prev_bar();
        } else if is(Key::PageDown) {
            e.next_bar();
        } else if is(Key::Backspace) {
            if !e.delete_picked() {
                e.delete_note();
            }
        } else if is(Key::Delete) {
            if ctrl {
                e.delete_bars();
            } else if !e.delete_picked() {
                e.delete_beat();
            }
        } else if is(Key::Insert) {
            if ctrl {
                e.insert_bar();
            } else {
                e.insert_beat();
            }
        } else if is(Key::Return) && ctrl {
            e.append_bar();
        } else if is(Key::Escape) {
            if !e.picked.is_empty() {
                e.picked.clear();
            } else if e.selection.is_some() {
                e.selection = None;
            } else {
                return false;
            }
        } else if is(Key::F11) {
            return false;
        } else if ctrl {
            match c.to_ascii_lowercase() {
                'z' if shift => e.redo(),
                'z' => e.undo(),
                'y' => e.redo(),
                'c' => e.copy(),
                'x' => e.cut(),
                'v' => self.paste(),
                'a' => {
                    let last = e.doc.measures.len() - 1;
                    e.selection = Some((0, last));
                }
                's' if shift => self.save_as(),
                's' => self.save(),
                'o' => self.open_dialog(false),
                'i' => self.open_dialog(true),
                'n' => {
                    if self.confirm_discard() {
                        self.s.new_document();
                    }
                }
                'l' => {
                    let on = !self.s.looping;
                    self.s.set_looping(on);
                }
                '=' | '+' => self.zoom_by(1),
                '-' => self.zoom_by(-1),
                '0' => self.zoom_by(0),
                d @ '1'..='7' => e.set_duration(1 << (d as u8 - b'1')),
                _ => return false,
            }
        } else if c.is_ascii_digit() {
            e.digit(c as u8 - b'0');
            typed = true;
        } else {
            match c {
                ' ' => self.play_pause(),
                '.' => e.toggle_dot(),
                '+' | '=' => e.longer(),
                '-' | '_' => e.shorter(),
                '<' => self.s.step_speed(false),
                '>' => self.s.step_speed(true),
                '[' => self.s.cycle_soundfont(-1),
                ']' => self.s.cycle_soundfont(1),
                'r' | 'R' => e.make_rest(),
                't' | 'T' => {
                    let n = if e.beat().is_some_and(|b| b.dur.tuplet == (3, 2)) {
                        1
                    } else {
                        3
                    };
                    e.set_tuplet(n);
                }
                'm' | 'M' => {
                    let on = !self.s.settings.metronome;
                    self.s.set_metronome(on);
                }
                'h' | 'H' => e.toggle(Effect::Hammer),
                's' | 'S' => e.toggle(Effect::Slide),
                'b' | 'B' => e.toggle(Effect::Bend),
                'v' | 'V' => e.toggle(Effect::Vibrato),
                'p' | 'P' => e.toggle(Effect::PalmMute),
                'i' | 'I' => e.toggle(Effect::LetRing),
                'x' | 'X' => e.toggle(Effect::Dead),
                'g' | 'G' => e.toggle(Effect::Ghost),
                'a' | 'A' => e.toggle(Effect::Accent),
                'n' | 'N' => e.toggle(Effect::Harmonic),
                'l' | 'L' => e.toggle(Effect::Tie),
                _ => return false,
            }
        }
        if typed {
            self.s.audition();
        }
        true
    }

    // ------------------------------------------------------------- syncing

    /// The tab's zoom.
    fn tab_scale(&self) -> f32 {
        let z = self.s.settings.tab_scale;
        if z.is_finite() {
            z.clamp(TAB_SIZES[0], TAB_SIZES[TAB_SIZES.len() - 1])
        } else {
            1.0
        }
    }

    fn zoom_tab(&mut self, d: i32) {
        let z = self.tab_scale();
        let i = TAB_SIZES
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - z).abs().total_cmp(&(b.1 - z).abs()))
            .map_or(5, |(i, _)| i) as i32;
        let next = TAB_SIZES[(i + d.signum()).clamp(0, TAB_SIZES.len() as i32 - 1) as usize];
        if next != z {
            self.s.settings.tab_scale = next;
            self.s.settings.save();
            self.toast(&format!("Tab zoom {}%", (next * 100.0).round()), false);
        }
    }

    /// Lays the tab out again if anything it depends on changed.
    fn relayout(&mut self) {
        let e = &self.s.editor;
        let st = &self.s.settings;
        let scale = self.tab_scale();
        let view = st.pages as u8
            | (st.show_staff as u8) << 1
            | (st.show_tab as u8) << 2
            | ((st.page() == layout::Page::LETTER) as u8) << 3;
        let key = (
            e.generation,
            self.width.round() as i32,
            e.cursor.track,
            e.selection.map(|(a, b)| (a.min(b), a.max(b))),
            (scale * 100.0) as i32,
            view,
            e.picks(),
        );
        if key == self.laid {
            return;
        }
        self.laid = key;
        let page = st.pages.then(|| st.page());
        // Pages are fitted to the view's width at 100%.
        let fit = page.map_or(1.0, |p| ((self.width - 24.0) / p.w).clamp(0.3, 1.0));
        let scale = scale * fit;
        self.scale = scale;
        let style = Style {
            gap: 15.0,
            unit: 15.0,
            above: 76.0,
            below: 42.0,
            label: 24.0,
            digit: 8.0,
            staff: st.show_staff,
            tab: st.show_tab || !st.show_staff,
            sp: 8.0,
            page,
        };
        self.layout = layout::layout(
            &e.doc,
            e.cursor.track,
            self.width / scale,
            style,
            e.selection,
        );
        let rows = crate::draw::rows(&self.layout, scale, &self.laid.6);
        self.rows.set_vec(rows);
        let l = &self.layout;
        let ui = self.ui();
        let g = ui.global::<Edit>();
        g.set_scale(scale);
        g.set_page_mode(page.is_some());
        g.set_page_width(page.map_or(0.0, |p| p.w * scale));
        g.set_show_staff(l.style.staff);
        g.set_show_tab(l.style.tab);
        g.set_view_top(l.style.top * scale);
        g.set_view_bottom(l.style.bottom * scale);
        g.set_left(l.style.left * scale);
        g.set_sp(l.style.sp * scale);
        g.set_view_mode(if st.pages { 1 } else { 0 });
        g.set_notation(match (st.show_staff, st.show_tab) {
            (true, true) => 0,
            (false, _) => 1,
            (true, false) => 2,
        });
        g.set_string_names(strings_model(l.string_names.clone()));
        g.set_gap(l.style.gap * scale);
        g.set_above(l.style.above * scale);
        g.set_label(l.style.label * scale);
        g.set_content_height(l.height * scale);
        g.set_row_height(l.rows.first().map_or(120.0, |r| r.height) * scale);
    }

    /// Puts everything the window shows in step with the session.
    fn sync(&mut self) {
        self.s.refresh();
        self.relayout();
        let ui = self.ui();
        ui.set_subtitle(ss(self.s.title()));
        self.sync_cursor(false);
        self.sync_panel();
        self.sync_tracks();
        self.sync_files();
        self.sync_transport();
        self.sync_prefs();
        self.sync_fretboard();
    }

    /// The fretboard: whether the cursor's track can be shown on it, and
    /// (shown) the notes of the bar playing, when they changed.
    fn sync_fretboard(&mut self) {
        let ui = self.ui();
        let f = ui.global::<Fret>();
        let track = self.s.editor.track();
        f.set_available(!track.drums && !track.strings.is_empty());
        if !f.get_shown() {
            self.fret = None;
            return;
        }
        let board = self.s.fretboard().unwrap_or_default();
        if self.fret.as_ref() == Some(&board) {
            return;
        }
        let same_neck = self
            .fret
            .as_ref()
            .is_some_and(|b| b.strings == board.strings && b.frets == board.frets);
        if !same_neck {
            f.set_strings(strings_model(board.strings.clone()));
            f.set_frets(board.frets as i32);
        }
        let dots: Vec<FretDot> = board
            .dots
            .iter()
            .map(|d| FretDot {
                string: d.string as i32,
                fret: d.fret as i32,
                name: ss(&d.name),
                now: d.now,
            })
            .collect();
        f.set_dots(ModelRc::new(VecModel::from(dots)));
        self.fret = Some(board);
    }

    fn sync_cursor(&mut self, following: bool) {
        let c = self.s.editor.cursor;
        let ui = self.ui();
        let g = ui.global::<Edit>();
        let k = self.scale;
        let mut row_now = usize::MAX;
        if let Some((row, x, w)) = layout::find_beat(&self.layout, c.measure, c.voice, c.beat) {
            row_now = row;
            g.set_cursor_row(row as i32);
            g.set_cursor_x(x * k);
            g.set_cursor_w(w.max(18.0) * k);
            // Where its notes are drawn (as the layout places them).
            g.set_cursor_mid((x + 12.0_f32.min(w / 2.0)) * k);
            let r = &self.layout.rows[row];
            g.set_cursor_row_y(r.y * k);
            g.set_cursor_row_h(r.height * k);
        }
        g.set_cursor_string(c.string as i32);
        let now = (c.track, c.measure, c.beat, c.voice);
        // Moved by hand: the view checks its row is in sight. Moved by the
        // playing: only when it goes on to another row, so scrolling away
        // while it plays is left alone until then.
        let by_hand = now != self.last_cursor && !following;
        if by_hand || row_now != self.last_row {
            self.reveal += 1;
            g.set_reveal(self.reveal);
        }
        self.last_cursor = now;
        self.last_row = row_now;
    }

    fn sync_panel(&mut self) {
        let ui = self.ui();
        let g = ui.global::<Edit>();
        let e: &Editor = &self.s.editor;
        let c = e.cursor;
        let t = e.track();
        let beat = e.beat();
        let d: Duration = beat.map_or(e.duration, |b| b.dur);
        g.set_base(d.base as i32);
        g.set_dots(d.dots as i32);
        g.set_tuplet(if d.is_tuplet() { d.tuplet.0 as i32 } else { 1 });
        g.set_rest(beat.is_none_or(|b| b.is_rest()));
        g.set_voice(c.voice as i32);
        let sname = if t.drums {
            format!("line {}", c.string + 1)
        } else {
            let n = t.strings.len() as u8;
            format!(
                "string {} ({})",
                n - c.string,
                tabby_core::tuning_text(&t.strings[c.string as usize..=c.string as usize])
            )
        };
        let beat_no = c.beat + 1;
        let picks = e.picks().len();
        g.set_notes_selected(picks as i32);
        g.set_where(ss(if picks > 1 {
            format!(
                "{picks} notes selected · Delete takes them off, Alt+Up/Down transposes, Ctrl+Up/Down moves strings, Esc lets go"
            )
        } else {
            format!(
                "Bar {} · beat {} · {} · {}",
                c.measure + 1,
                beat_no,
                sname,
                d.name()
            )
        }));
        let note = e.note();
        g.set_has_note(note.is_some() || picks > 0);
        g.set_note_info(ss(match note {
            Some(n) if t.drums => format!("Drum {} ({})", n.fret, drum_name(n.fret)),
            Some(n) => {
                let k = t.key_of(n);
                format!(
                    "Fret {} · {} · {}",
                    n.fret,
                    tabby_core::key_name(k),
                    tdoc::dynamic_name(n.velocity)
                )
            }
            None => String::new(),
        }));
        g.set_dynamic(match beat.and_then(|b| b.notes.first()) {
            Some(n) => DYNAMICS
                .iter()
                .position(|x| x.1 == tdoc::dynamic_vel(n.velocity))
                .map_or(-1, |i| i as i32),
            None => -1,
        });
        let rows = |list: &[(Effect, &str)]| -> ModelRc<EffectRow> {
            let items: Vec<EffectItem> = list
                .iter()
                .map(|(fx, short)| EffectItem {
                    id: ss(fx.id()),
                    label: ss(*short),
                    name: ss({
                        let (name, key) = fx.label();
                        if key.is_empty() {
                            name.to_string()
                        } else {
                            format!("{name} ({key})")
                        }
                    }),
                    on: e.is_on(*fx),
                })
                .collect();
            ModelRc::new(VecModel::from(
                items
                    .chunks(3)
                    .map(|ch| EffectRow {
                        items: ModelRc::new(VecModel::from(ch.to_vec())),
                    })
                    .collect::<Vec<_>>(),
            ))
        };
        g.set_note_effects(rows(&NOTE_EFFECTS));
        g.set_beat_effects(rows(&BEAT_EFFECTS));
        let toggles = |list: &[(Effect, &str)]| -> ModelRc<EffectItem> {
            let items: Vec<EffectItem> = list
                .iter()
                .map(|(fx, short)| {
                    let (name, key) = fx.label();
                    EffectItem {
                        id: ss(fx.id()),
                        label: ss(*short),
                        name: ss(if key.is_empty() {
                            name.to_string()
                        } else {
                            format!("{name} ({key})")
                        }),
                        on: e.is_on(*fx),
                    }
                })
                .collect();
            ModelRc::new(VecModel::from(items))
        };
        g.set_fx_toggles(toggles(&FX_TOGGLES));
        g.set_beat_toggles(toggles(&BEAT_TOGGLES));
        let groups: Vec<FxGroupItem> = FX_GROUPS
            .iter()
            .map(|fg| FxGroupItem {
                id: ss(fg.id),
                label: ss(fg.label),
                items: strings_model(fg.names()),
                current: fg.current(e) as i32,
                beat: fg.beat,
            })
            .collect();
        g.set_fx_groups(ModelRc::new(VecModel::from(groups)));
        g.set_beat_text(ss(beat.and_then(|b| b.text.clone()).unwrap_or_default()));
        g.set_can_undo(e.can_undo());
        g.set_can_redo(e.can_redo());
        g.set_has_clip(e.clip.is_some());
        g.set_has_selection(e.selection.is_some());

        let (a, b) = e.selected();
        let head = &e.doc.measures[a];
        let sigs = self.signature_list();
        g.set_signatures(strings_model(
            sigs.iter().map(|s| format!("{}/{}", s.0, s.1)).collect(),
        ));
        g.set_signature(
            sigs.iter()
                .position(|s| *s == head.sig)
                .map_or(-1, |i| i as i32),
        );
        g.set_tempo(ss(e.tempo_text(a).unwrap_or_default()));
        let (ra, rb) = e.repeat_range().unwrap_or((a, b));
        g.set_repeat_open(e.doc.measures[ra].repeat_open);
        g.set_repeat_times(e.doc.measures[rb].repeat_close as i32 + 1);
        g.set_repeat_bars(e.repeat_range().map_or(0, |(x, y)| (y - x + 1) as i32));
        g.set_endings(ss((0..32)
            .filter(|k| head.endings & (1 << k) != 0)
            .map(|k| (k + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ")));
        g.set_marker(ss(head.marker.clone().unwrap_or_default()));
        g.set_key(head.key as i32 + 7);
        g.set_swing(head.swing);
        g.set_bar_info(ss(if a == b {
            format!(
                "Bar {} of {} · ♩ = {}",
                a + 1,
                e.doc.measures.len(),
                e.doc.tempo_at(a).round()
            )
        } else {
            format!("Bars {}–{} selected", a + 1, b + 1)
        }));
    }

    fn signature_list(&self) -> Vec<(u8, u8)> {
        let mut v = SIGNATURES.to_vec();
        let cur = self.s.editor.doc.measures[self.s.editor.selected().0].sig;
        if !v.contains(&cur) {
            v.push(cur);
        }
        v
    }

    fn sync_tracks(&mut self) {
        let ui = self.ui();
        let g = ui.global::<Tracks>();
        let e = &self.s.editor;
        let any_solo = e.doc.tracks.iter().any(|t| t.solo);
        let items: Vec<TrackItem> = e
            .doc
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| TrackItem {
                name: ss(&t.name),
                detail: ss(track_detail(t)),
                drums: t.drums,
                bass: !t.drums && t.strings.iter().copied().max().unwrap_or(64) <= 50,
                muted: t.mute,
                soloed: t.solo,
                audible: if any_solo { t.solo } else { !t.mute },
                current: i == e.cursor.track,
            })
            .collect();
        let same = g.get_items().row_count() == items.len()
            && g.get_items().iter().zip(&items).all(|(a, b)| a == *b);
        if !same {
            g.set_items(ModelRc::new(VecModel::from(items)));
        }
        let t = e.track();
        g.set_current(e.cursor.track as i32);
        g.set_name(ss(&t.name));
        g.set_program(t.program as i32);
        g.set_drums(t.drums);
        g.set_tuning(tabby_core::tuning_index(&t.strings).map_or(-1, |i| i as i32));
        g.set_tuning_text(ss(tabby_core::tuning_text(&t.strings)));
        g.set_capo(t.capo as i32);
        g.set_strings(t.strings.len() as i32);
        g.set_volume(t.volume as f32 / 127.0);
        g.set_pan(t.pan as f32 / 127.0);
        g.set_merge_names(strings_model(
            e.merge_choices().into_iter().map(|(_, n)| n).collect(),
        ));
    }

    fn sync_files(&mut self) {
        let ui = self.ui();
        let f = ui.global::<Files>();
        let i = &self.s.editor.doc.info;
        f.set_title(ss(&i.title));
        f.set_subtitle(ss(&i.subtitle));
        f.set_artist(ss(&i.artist));
        f.set_album(ss(&i.album));
        f.set_music(ss(&i.music));
        f.set_words(ss(&i.words));
        f.set_tab_by(ss(&i.tab_by));
        f.set_copyright(ss(&i.copyright));
        f.set_format(ss(&self.s.editor.doc.format));
        f.set_recent(strings_model(
            self.s
                .settings
                .recent
                .iter()
                .map(|p| files::tilde(p))
                .collect(),
        ));
    }

    fn sync_transport(&mut self) {
        let ui = self.ui();
        let p = ui.global::<Transport>();
        let speeds = tabby_core::session::SPEEDS;
        p.set_speed(
            speeds
                .iter()
                .position(|&s| (s - self.s.speed).abs() < 1e-6)
                .map_or(-1, |i| i as i32),
        );
        p.set_speed_text(ss(format!("{}%", (self.s.speed * 100.0).round())));
        p.set_looping(self.s.looping);
        p.set_metronome(self.s.settings.metronome);
        p.set_count_in(self.s.settings.count_in);
        p.set_follow(self.s.follow);
        p.set_has_original(self.s.original.is_some());
        p.set_original_name(ss(self
            .s
            .original
            .as_ref()
            .map(|o| o.name().to_string())
            .unwrap_or_default()));
        p.set_sound(self.s.settings.sound as i32);
        p.set_has_soundfont(self.s.player.has_soundfont());
        p.set_soundfont(ss(&self.s.soundfont_name));
        p.set_volume(self.s.settings.volume);
        let fonts = self.s.settings.soundfonts();
        let cur = self.s.settings.soundfont_path();
        p.set_soundfonts(strings_model(
            fonts.iter().map(|f| files::stem(f)).collect(),
        ));
        p.set_soundfont_index(
            cur.and_then(|c| fonts.iter().position(|f| *f == c))
                .map_or(-1, |i| i as i32),
        );
    }

    fn sync_prefs(&mut self) {
        let ui = self.ui();
        let p = ui.global::<Prefs>();
        let names: Vec<String> = ui
            .global::<Theme>()
            .get_names()
            .iter()
            .map(|s| s.to_string())
            .collect();
        p.set_theme(
            names
                .iter()
                .position(|n| *n == self.s.settings.theme)
                .map_or(0, |i| i as i32),
        );
        p.set_soundfont_dir(ss(self
            .s
            .settings
            .soundfont_dir
            .as_ref()
            .map(|d| files::tilde(d))
            .unwrap_or_default()));
        let fonts = self.s.settings.soundfonts();
        let cur = self.s.settings.soundfont_path();
        p.set_soundfonts(strings_model(
            fonts.iter().map(|f| files::stem(f)).collect(),
        ));
        p.set_soundfont(
            cur.and_then(|c| fonts.iter().position(|f| *f == c))
                .map_or(-1, |i| i as i32),
        );
        p.set_audition(self.s.settings.audition);
        p.set_reopen_last(self.s.settings.reopen_last);
        p.set_tab_size(ss(format!(
            "{}%",
            (self.s.settings.tab_scale * 100.0).round()
        )));
        p.set_zoom(ss(format!("{}%", (self.zoom() * 100.0).round())));
        p.set_native_wayland(self.s.settings.native_wayland);
        p.set_single_instance(self.s.settings.single_instance);
        p.set_single_click(self.s.settings.single_click);
        ui.global::<Browser>()
            .set_single_click(self.s.settings.single_click);
        p.set_dark_pages(self.s.settings.dark_pages);
        ui.global::<Edit>()
            .set_dark_pages(self.s.settings.dark_pages);
        p.set_paper(if self.s.settings.page() == layout::Page::LETTER {
            1
        } else {
            0
        });
    }

    /// Every 30 ms: the playhead, the time, the toast's end, and the
    /// browser's search.
    fn tick(&mut self) {
        self.take_search_results();
        self.wait_tick();
        self.take_import();
        let dropped: Vec<PathBuf> = DROPPED.with(|d| d.borrow_mut().drain(..).collect());
        // (Several at once: the first; one song is open at a time.)
        if let Some(p) = dropped.first() {
            self.open_external(p);
            self.sync();
        }
        if let Some(t) = self.toast_until {
            if Instant::now() >= t {
                self.toast_until = None;
                self.ui().set_toast(SharedString::new());
            }
        }
        let st = self.s.player.status();
        let before = self.s.editor.cursor;
        let (pos, _) = self.s.tick();
        let ui = self.ui();
        let p = ui.global::<Transport>();
        p.set_state(if st.counting_in {
            2
        } else if st.playing {
            1
        } else {
            0
        });
        let perf = &self.s.perf;
        let end = perf.end_ms.max(1.0);
        p.set_progress((pos / end).clamp(0.0, 1.0) as f32);
        let bar = perf.bar_at(pos).map(|i| perf.bars[i].measure);
        let total = self.s.editor.doc.measures.len();
        p.set_position(ss(match bar {
            Some(m) => format!(
                "Bar {} of {} · ♩ = {}",
                m + 1,
                total,
                self.s.editor.doc.tempo_at(m).round()
            ),
            None => format!("{total} bars"),
        }));
        let fmt = |ms: f64| {
            format!(
                "{}:{:02}",
                (ms / 60_000.0) as u64,
                (ms / 1000.0) as u64 % 60
            )
        };
        let speed = if (self.s.speed - 1.0).abs() > 1e-6 {
            format!(" at {}%", (self.s.speed * 100.0).round())
        } else {
            String::new()
        };
        p.set_time(ss(format!("{} / {}{speed}", fmt(pos), fmt(end))));
        // The playhead, in the cursor's track.
        let track = self.s.editor.cursor.track;
        let g = ui.global::<Edit>();
        let shown = st.playing || st.counting_in || pos > 0.5;
        match perf.beat_at(track, pos).filter(|_| shown) {
            Some(b) => {
                if let Some((row, x, w)) = layout::find_beat(&self.layout, b.measure, 0, b.beat) {
                    let f = ((pos - b.start_ms) / (b.end_ms - b.start_ms).max(1.0)).clamp(0.0, 1.0)
                        as f32;
                    g.set_play_row(row as i32);
                    g.set_play_x((x + w * f) * self.scale);
                }
            }
            None => g.set_play_row(-1),
        }
        if self.s.editor.cursor != before {
            self.sync_cursor(true);
            self.sync_panel();
        }
        self.sync_fretboard();
    }
}
