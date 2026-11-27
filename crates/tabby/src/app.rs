//! The desktop app: the window's callbacks wired to `tabby-core`'s session,
//! and what the window shows kept in step with it.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration as StdDuration, Instant};

use slint::platform::Key;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tabby_core::files::{self, Kind, Tune};
use tabby_core::layout::{self, Layout, Style};
use tabby_core::settings::Settings;
use tabby_core::tablature::doc::{self as tdoc, Duration, Track, DYNAMICS};
use tabby_core::{Editor, Effect, Session, GM_PROGRAMS, TUNINGS};

use crate::{
    Edit, EffectItem, EffectRow, Files, MainWindow, Prefs, RowItem, Theme, TrackItem, Tracks,
    Transport,
};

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

/// The time signatures offered.
const SIGNATURES: [(u8, u8); 15] = [
    (2, 4),
    (3, 4),
    (4, 4),
    (5, 4),
    (6, 4),
    (7, 4),
    (2, 2),
    (3, 2),
    (3, 8),
    (5, 8),
    (6, 8),
    (7, 8),
    (9, 8),
    (12, 8),
    (1, 4),
];

const ZOOMS: [f32; 10] = [0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.4, 1.5, 1.75, 2.0];
const TAB_SIZES: [f32; 7] = [0.8, 0.9, 1.0, 1.15, 1.3, 1.5, 1.75];

/// The effects in the panel: the note's, then the beat's, with short
/// labels.
const NOTE_EFFECTS: [(Effect, &str); 27] = [
    (Effect::Hammer, "H/P"),
    (Effect::Slide, "Slide"),
    (Effect::ShiftSlide, "Shift sl."),
    (Effect::Bend, "Bend"),
    (Effect::BendHalf, "Bend ½"),
    (Effect::BendRelease, "Bend rel."),
    (Effect::PreBend, "Pre-bend"),
    (Effect::Vibrato, "Vibrato"),
    (Effect::Tie, "Tie"),
    (Effect::PalmMute, "P.M."),
    (Effect::LetRing, "Let ring"),
    (Effect::Dead, "Dead ×"),
    (Effect::Ghost, "Ghost ( )"),
    (Effect::Accent, "Accent >"),
    (Effect::HeavyAccent, "Heavy ^"),
    (Effect::Staccato, "Staccato"),
    (Effect::Harmonic, "Harm."),
    (Effect::ArtificialHarmonic, "A.H."),
    (Effect::PinchHarmonic, "P.H."),
    (Effect::TappedHarmonic, "T.H."),
    (Effect::Tremolo, "Trem. pick"),
    (Effect::Trill, "Trill"),
    (Effect::Grace, "Grace"),
    (Effect::SlideInBelow, "Slide in ↗"),
    (Effect::SlideInAbove, "Slide in ↘"),
    (Effect::SlideOutDown, "Slide out ↘"),
    (Effect::SlideOutUp, "Slide out ↗"),
];

const BEAT_EFFECTS: [(Effect, &str); 9] = [
    (Effect::StrokeDown, "Strum ↓"),
    (Effect::StrokeUp, "Strum ↑"),
    (Effect::FadeIn, "Fade in"),
    (Effect::PickDown, "Pick ⊓"),
    (Effect::PickUp, "Pick V"),
    (Effect::Dip, "W/bar dip"),
    (Effect::Tap, "Tap"),
    (Effect::Slap, "Slap"),
    (Effect::Pop, "Pop"),
];

thread_local! {
    /// The app, for work finished on other threads.
    static APP: RefCell<Weak<RefCell<App>>> = const { RefCell::new(Weak::new()) };
}

pub struct App {
    ui: slint::Weak<MainWindow>,
    s: Session,
    width: f32,
    layout: Layout,
    /// What the layout was made for: (generation, width, track, selection, scale).
    laid: (u64, i32, usize, Option<(usize, usize)>, i32),
    rows: Rc<VecModel<RowItem>>,
    pending_tunes: Option<(PathBuf, Vec<Tune>)>,
    toast_until: Option<Instant>,
    timer: slint::Timer,
    busy: bool,
    reveal: i32,
    last_cursor: (usize, usize, usize, usize),
    fullscreen: bool,
}

impl App {
    pub fn start(
        ui: &MainWindow,
        settings: Settings,
        opts: crate::StartOptions,
    ) -> anyhow::Result<Rc<RefCell<App>>> {
        let fullscreen = opts.fullscreen.unwrap_or(settings.fullscreen);
        let app = Rc::new(RefCell::new(App {
            ui: ui.as_weak(),
            s: Session::new(settings),
            width: 900.0,
            layout: Layout::default(),
            laid: (0, 0, 0, None, 0),
            rows: Rc::new(VecModel::default()),
            pending_tunes: None,
            toast_until: None,
            timer: slint::Timer::default(),
            busy: false,
            reveal: 0,
            last_cursor: (usize::MAX, 0, 0, 0),
            fullscreen,
        }));
        APP.with(|a| *a.borrow_mut() = Rc::downgrade(&app));
        Self::wire(&app, ui);
        {
            let mut a = app.borrow_mut();
            a.init_ui();
            if let Some(p) = opts.open {
                a.open_path(&p);
            }
            if let Some(e) = a.s.player.error.clone() {
                a.toast(&e, true);
            }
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
        // Closing the window asks about unsaved changes.
        let weak = Rc::downgrade(&app);
        ui.window().on_close_requested(move || {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut a) = app.try_borrow_mut() {
                    if !a.confirm_discard() {
                        return slint::CloseRequestResponse::KeepWindowShown;
                    }
                }
            }
            slint::CloseRequestResponse::HideWindow
        });
        Ok(app)
    }

    fn ui(&self) -> MainWindow {
        self.ui.upgrade().expect("the window is gone")
    }

    pub fn shutdown(&mut self) {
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
            |a, x: f32, y: f32, shift: bool, _ctrl: bool| a.click(x, y, shift)
        );
        on!(app, e, on_double_click, |a, x: f32, y: f32| {
            a.click(x, y, false);
            a.s.seek_to_cursor();
        });
        on!(app, e, on_set_base, |a, b: i32| a
            .s
            .editor
            .set_duration(b as u8));
        on!(app, e, on_toggle_dot, |a, d: i32| if d == 2 {
            a.s.editor.toggle_double_dot()
        } else {
            a.s.editor.toggle_dot()
        });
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
        on!(app, e, on_set_text, |a, t: SharedString| a
            .s
            .editor
            .set_text(&t));
        on!(app, e, on_set_voice, |a, v: i32| a
            .s
            .editor
            .set_voice(v as usize));
        on!(app, e, on_transpose, |a, d: i32| {
            a.s.editor.transpose(d);
            a.s.audition();
        });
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
        on!(app, e, on_paste, |a| a.s.editor.paste());
        on!(app, e, on_delete_beat, |a| a.s.editor.delete_beat());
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
            let t = t
                .trim()
                .trim_start_matches('♩')
                .trim_start_matches('=')
                .trim();
            if t.is_empty() {
                a.s.editor.set_tempo(None);
            } else if let Ok(b) = t.parse::<f64>() {
                a.s.editor.set_tempo(Some(b));
            } else {
                a.toast("A tempo is a number of beats a minute", true);
            }
        });
        on!(app, e, on_toggle_repeat_open, |a| a
            .s
            .editor
            .toggle_repeat_open());
        on!(app, e, on_set_repeat_times, |a, n: i32| a
            .s
            .editor
            .set_repeat_close(n.clamp(0, 32) as u8));
        on!(app, e, on_set_endings, |a, t: SharedString| {
            let mut bits = 0u32;
            for p in t.split([',', ' ']).filter(|p| !p.is_empty()) {
                if let Ok(n) = p.trim().trim_end_matches('.').parse::<u32>() {
                    if (1..=32).contains(&n) {
                        bits |= 1 << (n - 1);
                    }
                }
            }
            a.s.editor.with_measures(move |m| m.endings = bits);
        });
        on!(app, e, on_set_marker, |a, t: SharedString| a
            .s
            .editor
            .set_marker(&t));
        on!(app, e, on_set_key, |a, i: i32| a
            .s
            .editor
            .set_key((i - 7) as i8, false));
        on!(app, e, on_toggle_swing, |a| a.s.editor.toggle_swing());
        on!(app, e, on_insert_bar, |a| a.s.editor.insert_bar());
        on!(app, e, on_append_bar, |a| a.s.editor.append_bar());
        on!(app, e, on_delete_bars, |a| a.s.editor.delete_bars());
        on!(app, e, on_clear_bars, |a| a.s.editor.clear_bars());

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
            let track = match kind {
                1 => Track::bass(format!("Bass {n}")),
                2 => Track::drums("Drums"),
                3 => Track {
                    strings: vec![35, 40, 45, 50, 55, 59, 64],
                    ..Track::guitar(format!("7-string {n}"))
                },
                _ => Track::guitar(format!("Guitar {n}")),
            };
            a.s.editor.add_track(track);
        });
        on!(app, t, on_remove, |a, i: i32| a
            .s
            .editor
            .remove_track(i as usize));
        on!(app, t, on_move, |a, i: i32, up: bool| a
            .s
            .editor
            .move_track(i as usize, up));
        on!(app, t, on_rename, |a, name: SharedString| {
            let i = a.s.editor.cursor.track;
            let name = name.trim().to_string();
            if !name.is_empty() && name != a.s.editor.doc.tracks[i].name {
                a.s.editor.with_track(i, |t| t.name = name);
            }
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
        on!(app, t, on_string_step, |a, s: i32, d: i32| {
            let i = a.s.editor.cursor.track;
            let mut strings = a.s.editor.doc.tracks[i].strings.clone();
            if let Some(k) = strings.get_mut(s as usize) {
                *k = (*k as i32 + d).clamp(10, 100) as u8;
                a.s.editor.set_tuning(i, strings, false);
            }
        });
        on!(app, t, on_capo_step, |a, d: i32| {
            let i = a.s.editor.cursor.track;
            let c = (a.s.editor.doc.tracks[i].capo as i32 + d).clamp(0, 24) as u8;
            a.s.editor.with_track(i, |t| t.capo = c);
        });
        on!(app, t, on_add_string, |a, high: bool| {
            let i = a.s.editor.cursor.track;
            let old = a.s.editor.doc.tracks[i].strings.clone();
            let mut strings = old.clone();
            if high {
                strings.push(old.last().map_or(64, |&k| (k + 5).min(100)));
                a.s.editor.set_tuning(i, strings, false);
            } else {
                // A string below: the others' notes move up one.
                strings.insert(0, old.first().map_or(35, |&k| k.saturating_sub(5).max(10)));
                a.s.editor.edit(|e| {
                    let t = &mut e.doc.tracks[i];
                    for b in t
                        .bars
                        .iter_mut()
                        .flat_map(|b| b.voices.iter_mut().flatten())
                    {
                        for n in &mut b.notes {
                            n.string += 1;
                        }
                    }
                    t.strings = strings;
                    e.cursor.string += 1;
                });
            }
        });
        on!(app, t, on_remove_string, |a, high: bool| {
            let i = a.s.editor.cursor.track;
            let mut strings = a.s.editor.doc.tracks[i].strings.clone();
            if strings.len() <= 1 {
                return;
            }
            if high {
                strings.pop();
                a.s.editor.set_tuning(i, strings, false);
            } else {
                strings.remove(0);
                a.s.editor.edit(|e| {
                    let t = &mut e.doc.tracks[i];
                    for b in t
                        .bars
                        .iter_mut()
                        .flat_map(|b| b.voices.iter_mut().flatten())
                    {
                        b.notes.retain(|n| n.string > 0);
                        for n in &mut b.notes {
                            n.string -= 1;
                        }
                    }
                    t.strings = strings;
                });
            }
        });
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
        on!(app, p, on_cycle_soundfont, |a, d: i32| {
            a.s.cycle_soundfont(d);
            if !a.s.player.has_soundfont() {
                a.toast(
                    "No SoundFonts found: choose a folder of SF2 files in Settings",
                    true,
                );
            }
        });
        on!(app, p, on_set_volume, |a, v: f32| a.s.set_volume(v));
        on!(app, p, on_seek, |a, f: f32| {
            a.s.refresh();
            let ms = f as f64 * a.s.perf.end_ms;
            a.s.player.seek(ms);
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
        on!(app, f, on_open_recent, |a, i: i32| {
            if let Some(p) = a.s.settings.recent.get(i as usize).cloned() {
                if a.confirm_discard() {
                    a.open_path(&p);
                }
            }
        });
        on!(app, f, on_pick_tune, |a, i: i32| {
            a.ui().global::<Files>().set_tunes_shown(false);
            if let Some((p, tunes)) = a.pending_tunes.take() {
                if let Some(t) = tunes.get(i as usize) {
                    a.import(p, t.sub);
                }
            }
        });
        on!(
            app,
            f,
            on_set_info,
            |a, field: SharedString, value: SharedString| {
                let v = value.to_string();
                let i = &mut a.s.editor.doc.info;
                let slot = match field.as_str() {
                    "title" => &mut i.title,
                    "subtitle" => &mut i.subtitle,
                    "artist" => &mut i.artist,
                    "album" => &mut i.album,
                    "music" => &mut i.music,
                    "words" => &mut i.words,
                    "tab-by" => &mut i.tab_by,
                    _ => &mut i.copyright,
                };
                if *slot != v {
                    *slot = v;
                    a.s.editor.dirty = true;
                }
            }
        );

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
        on!(app, pr, on_choose_soundfont_dir, |a| {
            let mut d = rfd::FileDialog::new().set_title("A folder of SoundFonts (SF2)");
            if let Some(cur) = &a.s.settings.soundfont_dir {
                d = d.set_directory(cur);
            }
            if let Some(dir) = d.pick_folder() {
                a.s.settings.soundfont_dir = Some(dir);
                a.s.settings.soundfont = None;
                a.s.settings.save();
                a.s.load_soundfont();
            }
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
        on!(app, pr, on_toggle_audition, |a| {
            a.s.settings.audition = !a.s.settings.audition;
            a.s.settings.save();
        });
        on!(app, pr, on_tab_size_step, |a, d: i32| {
            let i = TAB_SIZES
                .iter()
                .position(|&z| (z - a.s.settings.tab_scale).abs() < 0.01)
                .unwrap_or(2) as i32;
            a.s.settings.tab_scale =
                TAB_SIZES[(i + d).clamp(0, TAB_SIZES.len() as i32 - 1) as usize];
            a.s.settings.save();
        });
        on!(app, pr, on_zoom_step, |a, d: i32| a.zoom_by(d));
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
        ui.global::<Edit>().set_keys(strings_model(
            (-7..=7)
                .map(|k: i32| {
                    const MAJ: [&str; 15] = [
                        "Cb", "Gb", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B",
                        "F#", "C#",
                    ];
                    const MIN: [&str; 15] = [
                        "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#", "G#",
                        "D#", "A#",
                    ];
                    let i = (k + 7) as usize;
                    let acc = match k {
                        0 => "no sharps or flats".to_string(),
                        k if k > 0 => format!("{k} sharp{}", if k > 1 { "s" } else { "" }),
                        k => format!("{} flat{}", -k, if k < -1 { "s" } else { "" }),
                    };
                    format!("{} major / {} minor ({acc})", MAJ[i], MIN[i])
                })
                .collect(),
        ));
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
        self.apply_zoom();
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
        self.s
            .settings
            .last_dir
            .clone()
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
    }

    fn open_dialog(&mut self, import: bool) {
        if !self.confirm_discard() {
            return;
        }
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
                .add_filter("Tab files (Guitar Pro, MusicXML)", &upper(&tab))
                .add_filter("Everything Tabby reads", &upper(&all))
        };
        if let Some(p) = d.pick_file() {
            self.open_path(&p);
        }
    }

    fn open_path(&mut self, p: &Path) {
        match files::kind(p) {
            Kind::Import => match files::tunes(p) {
                Ok(tunes) if tunes.len() > 1 => {
                    let ui = self.ui();
                    let f = ui.global::<Files>();
                    f.set_tunes(strings_model(
                        tunes
                            .iter()
                            .enumerate()
                            .map(|(i, t)| {
                                let len = t
                                    .length_ms
                                    .map(|ms| format!("  ({}:{:02})", ms / 60_000, ms / 1000 % 60))
                                    .unwrap_or_default();
                                format!("{}. {}{len}", i + 1, t.title)
                            })
                            .collect(),
                    ));
                    f.set_tunes_file(ss(p
                        .file_name()
                        .map(|n| n.to_string_lossy())
                        .unwrap_or_default()));
                    f.set_tunes_shown(true);
                    self.pending_tunes = Some((p.to_path_buf(), tunes));
                }
                Ok(tunes) => self.import(p.to_path_buf(), tunes.first().and_then(|t| t.sub)),
                Err(e) => self.toast(&e.to_string(), true),
            },
            _ => match self.s.open(p) {
                Ok(()) => {
                    self.s.editor.cursor = tabby_core::Cursor::default();
                    if self.s.path.is_none() {
                        self.toast(
                            "Guitar Pro 3, 4 and 6–8 files are saved as Guitar Pro 5",
                            false,
                        );
                    }
                }
                Err(e) => self.toast(&e.to_string(), true),
            },
        }
    }

    /// Imports in the background (a chiptune is played through to find
    /// its notes, which takes a moment).
    fn import(&mut self, p: PathBuf, sub: Option<u32>) {
        if self.busy {
            return;
        }
        self.busy = true;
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
        std::thread::spawn(move || {
            let result = files::import(&p, sub).map_err(|e| e.to_string());
            let _ = slint::invoke_from_event_loop(move || {
                let app = APP.with(|a| a.borrow().upgrade());
                let Some(app) = app else { return };
                let Ok(mut a) = app.try_borrow_mut() else {
                    return;
                };
                a.busy = false;
                match result {
                    Ok(doc) => {
                        a.s.editor.load(doc);
                        a.s.path = None;
                        a.s.imported_from = Some(p.clone());
                        a.s.editor.dirty = true;
                        a.s.settings.add_recent(&p);
                        a.s.settings.save();
                        a.s.stop();
                        a.s.refresh();
                        let n = a.s.editor.doc.tracks.len();
                        a.toast(
                            &format!("Imported {n} track{} as tab", if n == 1 { "" } else { "s" }),
                            false,
                        );
                    }
                    Err(e) => a.toast(&e, true),
                }
                a.sync();
            });
        });
    }

    fn save(&mut self) {
        match self.s.save() {
            Ok(()) => self.toast("Saved", false),
            Err(_) => self.save_as(),
        }
    }

    fn save_as(&mut self) {
        let mut d = rfd::FileDialog::new()
            .set_title("Save as")
            .set_file_name(self.s.suggested_name("gp5"))
            .add_filter("Guitar Pro 5", &["gp5"])
            .add_filter("MusicXML", &["musicxml"])
            .add_filter("Compressed MusicXML", &["mxl"])
            .add_filter("MIDI file", &["mid"])
            .add_filter("Text tab", &["txt"]);
        if let Some(dir) = self.start_dir() {
            d = d.set_directory(dir);
        }
        if let Some(p) = d.save_file() {
            match self.s.save_as(&p) {
                Ok(()) => {
                    let kind = files::kind(&p);
                    if kind == Kind::Tab {
                        self.toast("Saved", false);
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

    // ------------------------------------------------------------ editing

    fn click(&mut self, x: f32, y: f32, shift: bool) {
        let voice = self.s.editor.cursor.voice;
        if let Some((m, v, b, s)) = layout::hit(&self.layout, x, y, voice) {
            if shift {
                self.s.editor.select_to(m);
            } else {
                self.s.editor.selection = None;
                self.s.editor.go(m, v, b, s);
            }
            if !self.s.player.status().playing {
                self.s.seek_to_cursor();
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

    /// A key on the tab; whether it was taken.
    fn key(&mut self, text: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(c) = text.chars().next() else {
            return false;
        };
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
                e.transpose(1);
                typed = true;
            } else {
                e.up();
            }
        } else if is(Key::DownArrow) {
            if ctrl {
                e.move_string(false);
            } else if alt {
                e.transpose(-1);
                typed = true;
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
            e.delete_note();
        } else if is(Key::Delete) {
            if ctrl {
                e.delete_bars();
            } else {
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
            if e.selection.is_some() {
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
                'v' => e.paste(),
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

    /// Lays the tab out again if anything it depends on changed.
    fn relayout(&mut self) {
        let e = &self.s.editor;
        let scale = self.s.settings.tab_scale.clamp(0.6, 2.0);
        let key = (
            e.generation,
            self.width.round() as i32,
            e.cursor.track,
            e.selection.map(|(a, b)| (a.min(b), a.max(b))),
            (scale * 100.0) as i32,
        );
        if key == self.laid {
            return;
        }
        self.laid = key;
        let style = Style {
            gap: 15.0 * scale,
            unit: 15.0 * scale,
            above: 76.0,
            below: 42.0,
            label: 24.0,
            digit: 8.0,
        };
        self.layout = layout::layout(&e.doc, e.cursor.track, self.width, style, e.selection);
        let rows = crate::draw::rows(&self.layout);
        self.rows.set_vec(rows);
        let ui = self.ui();
        let g = ui.global::<Edit>();
        g.set_string_names(strings_model(self.layout.string_names.clone()));
        g.set_gap(self.layout.style.gap);
        g.set_above(self.layout.style.above);
        g.set_label(self.layout.style.label);
        g.set_content_height(self.layout.height);
        g.set_row_height(self.layout.rows.first().map_or(120.0, |r| r.height));
    }

    /// Puts everything the window shows in step with the session.
    fn sync(&mut self) {
        self.s.refresh();
        self.relayout();
        let ui = self.ui();
        ui.set_subtitle(ss(self.s.title()));
        self.sync_cursor();
        self.sync_panel();
        self.sync_tracks();
        self.sync_files();
        self.sync_transport();
        self.sync_prefs();
    }

    fn sync_cursor(&mut self) {
        let c = self.s.editor.cursor;
        let ui = self.ui();
        let g = ui.global::<Edit>();
        if let Some((row, x, w)) = layout::find_beat(&self.layout, c.measure, c.voice, c.beat) {
            g.set_cursor_row(row as i32);
            g.set_cursor_x(x);
            g.set_cursor_w(w.max(18.0));
        }
        g.set_cursor_string(c.string as i32);
        let now = (c.track, c.measure, c.beat, c.voice);
        if now != self.last_cursor {
            self.last_cursor = now;
            self.reveal += 1;
            g.set_reveal(self.reveal);
        }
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
        g.set_where(ss(format!(
            "Bar {} · beat {} · {} · {}",
            c.measure + 1,
            beat_no,
            sname,
            d.name()
        )));
        let note = e.note();
        g.set_has_note(note.is_some());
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
        g.set_tempo(ss(match (a, head.tempo) {
            (0, _) => format!("{}", e.doc.tempo.round()),
            (_, Some(t)) => format!("{}", t.round()),
            _ => String::new(),
        }));
        g.set_repeat_open(head.repeat_open);
        g.set_repeat_times(e.doc.measures[b].repeat_close as i32 + 1);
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
                .map(|p| p.to_string_lossy().into_owned())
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
        p.set_has_soundfont(self.s.player.has_soundfont());
        p.set_soundfont(ss(&self.s.soundfont_name));
        p.set_volume(self.s.settings.volume);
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
            .map(|d| d.to_string_lossy().into_owned())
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
        p.set_tab_size(ss(format!(
            "{}%",
            (self.s.settings.tab_scale * 100.0).round()
        )));
        p.set_zoom(ss(format!("{}%", (self.zoom() * 100.0).round())));
        p.set_native_wayland(self.s.settings.native_wayland);
    }

    /// Every 30 ms: the playhead, the time, and the toast's end.
    fn tick(&mut self) {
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
                    g.set_play_x(x + w * f);
                }
            }
            None => g.set_play_row(-1),
        }
        if self.s.editor.cursor != before {
            self.sync_cursor();
            self.sync_panel();
        }
    }
}

fn track_detail(t: &Track) -> String {
    if t.drums {
        return "Drum kit".into();
    }
    let program = GM_PROGRAMS.get(t.program as usize).copied().unwrap_or("");
    let mut s = format!("{program} · {}", tabby_core::tuning_text(&t.strings));
    if t.capo > 0 {
        s.push_str(&format!(" · capo {}", t.capo));
    }
    s
}

/// General MIDI drum names.
fn drum_name(key: u8) -> &'static str {
    match key {
        35 => "Acoustic bass drum",
        36 => "Bass drum",
        37 => "Side stick",
        38 => "Snare",
        39 => "Hand clap",
        40 => "Electric snare",
        41 => "Low floor tom",
        42 => "Closed hi-hat",
        43 => "High floor tom",
        44 => "Pedal hi-hat",
        45 => "Low tom",
        46 => "Open hi-hat",
        47 => "Low-mid tom",
        48 => "Hi-mid tom",
        49 => "Crash cymbal",
        50 => "High tom",
        51 => "Ride cymbal",
        52 => "Chinese cymbal",
        53 => "Ride bell",
        54 => "Tambourine",
        55 => "Splash cymbal",
        56 => "Cowbell",
        57 => "Crash cymbal 2",
        59 => "Ride cymbal 2",
        _ => "percussion",
    }
}
