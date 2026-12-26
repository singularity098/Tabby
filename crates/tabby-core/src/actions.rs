//! Every change an interface can ask of the session by name, with a number
//! and a text: the Android app sends these (one call over the language
//! boundary instead of a hundred), and they say what each control does.

use tablature::doc::{Track, DYNAMICS};

use crate::editor::Effect;
use crate::session::{Session, SPEEDS};

/// The time signatures offered.
pub const SIGNATURES: [(u8, u8); 15] = [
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

/// Said when notes can't be raised or lowered.
pub const OFF_THE_NECK: &str = "Some of the notes would go off the neck";

/// A new track of a kind: 0 guitar, 1 bass, 2 drums, 3 seven-string.
pub fn new_track(kind: i32, n: usize) -> Track {
    match kind {
        1 => Track::bass(format!("Bass {n}")),
        2 => Track::drums("Drums"),
        3 => Track {
            strings: vec![35, 40, 45, 50, 55, 59, 64],
            ..Track::guitar(format!("7-string {n}"))
        },
        _ => Track::guitar(format!("Guitar {n}")),
    }
}

/// Endings typed as "1, 2" as bits.
pub fn parse_endings(t: &str) -> u32 {
    let mut bits = 0u32;
    for p in t.split([',', ' ']).filter(|p| !p.is_empty()) {
        if let Ok(n) = p.trim().trim_end_matches('.').parse::<u32>() {
            if (1..=32).contains(&n) {
                bits |= 1 << (n - 1);
            }
        }
    }
    bits
}

impl Session {
    /// Does what `name` says, with `arg` and `text`; a message to show, if
    /// there is one.
    pub fn act(&mut self, name: &str, arg: i32, text: &str) -> Option<String> {
        let e = &mut self.editor;
        let mut audition = false;
        match name {
            // Moving.
            "left" => e.left(),
            "right" => e.right(),
            "up" => e.up(),
            "down" => e.down(),
            "prev-bar" => e.prev_bar(),
            "next-bar" => e.next_bar(),
            "home" => e.home(),
            "end" => e.end(),
            "string" => {
                e.cursor.string = arg.max(0) as u8;
                e.clamp();
            }
            "select-to" => e.select_to(arg.max(0) as usize),
            "select-all" => e.selection = Some((0, e.doc.measures.len() - 1)),
            "clear-selection" => e.selection = None,
            // Notes.
            "digit" => {
                e.digit(arg.clamp(0, 9) as u8);
                audition = true;
            }
            "fret" => {
                e.set_fret(arg.clamp(0, 127) as u8);
                audition = true;
            }
            "delete-note" => {
                if !e.delete_picked() {
                    e.delete_note()
                }
            }
            "delete-beat" => {
                if !e.delete_picked() {
                    e.delete_beat()
                }
            }
            "clear-picks" => e.picked.clear(),
            "insert-beat" => e.insert_beat(),
            "rest" => e.make_rest(),
            "base" => e.set_duration(arg.clamp(1, 64) as u8),
            "longer" => e.longer(),
            "shorter" => e.shorter(),
            "dot" => {
                if arg == 2 {
                    e.toggle_double_dot()
                } else {
                    e.toggle_dot()
                }
            }
            "dots" => e.set_dots(arg.clamp(0, 2) as u8),
            "tuplet" => e.set_tuplet(arg.clamp(1, 13) as u8),
            "dynamic" => e.set_velocity(DYNAMICS[arg.clamp(0, 7) as usize].1),
            "effect" => {
                if let Some(fx) = Effect::from_id(text) {
                    e.toggle(fx)
                }
            }
            // A box of text gone into (named as its action is).
            "typing" => self.start_typing(text),
            "text" => {
                self.typed(name, |s| s.editor.set_text(text));
            }
            "voice" => e.set_voice(arg.max(0) as usize),
            "transpose" => {
                if !e.transpose(arg) {
                    return Some(OFF_THE_NECK.into());
                }
                audition = true;
            }
            "move-string" => e.move_string(arg > 0),
            "undo" => e.undo(),
            "redo" => e.redo(),
            "copy" => {
                e.copy();
                return Some("Copied".into());
            }
            "cut" => e.cut(),
            "paste" => return e.paste().err(),
            // Bars.
            "signature" => {
                if let Some(sig) = SIGNATURES.get(arg.max(0) as usize) {
                    e.set_signature(*sig);
                }
            }
            "tempo" => {
                let typed = self.typed(name, |s| s.editor.type_tempo(text));
                return typed.and_then(|r| r.err());
            }
            "repeat-open" => e.toggle_repeat_open(),
            // Round the selected bars (or picked notes' bars), else the
            // end of a repeat at the cursor's bar.
            "repeat-times" => e.set_repeat(arg.clamp(0, 32) as u8),
            "endings" => {
                let bits = parse_endings(text);
                self.typed(name, |s| s.editor.with_measures(move |m| m.endings = bits));
            }
            "marker" => {
                self.typed(name, |s| s.editor.set_marker(text));
            }
            "key" => e.set_key((arg - 7).clamp(-7, 7) as i8, false),
            "swing" => e.toggle_swing(),
            "insert-bar" => e.insert_bar(),
            "append-bar" => e.append_bar(),
            "delete-bars" => e.delete_bars(),
            "clear-bars" => e.clear_bars(),
            // Tracks.
            "track" => e.set_track(arg.max(0) as usize),
            "mute" => {
                e.toggle_mute(arg.max(0) as usize);
                self.update_audible();
            }
            "solo" => {
                e.toggle_solo(arg.max(0) as usize);
                self.update_audible();
            }
            "add-track" => {
                let n = e.doc.tracks.len() + 1;
                e.add_track(new_track(arg, n));
            }
            "remove-track" => e.remove_track(arg.max(0) as usize),
            // The cursor's track merged with track `arg`.
            "merge-track" => {
                let name = e
                    .doc
                    .tracks
                    .get(arg.max(0) as usize)
                    .map(|t| t.name.clone())
                    .unwrap_or_default();
                return Some(match e.merge_with(arg.max(0) as usize) {
                    Ok(()) => {
                        self.update_audible();
                        format!("Merged {name} into this track (undo takes it apart)")
                    }
                    Err(why) => why,
                });
            }
            "move-track" => e.move_track(e.cursor.track, arg < 0),
            "rename" => {
                let i = e.cursor.track;
                let name = text.trim().to_string();
                if !name.is_empty() && name != e.doc.tracks[i].name {
                    e.with_track(i, |t| t.name = name);
                }
            }
            "program" => {
                let i = e.cursor.track;
                e.with_track(i, |t| t.program = arg.clamp(0, 127) as u8);
            }
            "tuning" => {
                if let Some((_, strings)) = crate::TUNINGS.get(arg.max(0) as usize) {
                    let i = e.cursor.track;
                    e.set_tuning(i, strings.to_vec(), true);
                }
            }
            "tune-string" => {
                let s = e.cursor.string as usize;
                e.tune_string(s, arg);
            }
            "add-string" => e.add_string(arg > 0),
            "remove-string" => e.remove_string(arg > 0),
            "capo" => {
                let i = e.cursor.track;
                let c = (e.doc.tracks[i].capo as i32 + arg).clamp(0, 24) as u8;
                e.with_track(i, |t| t.capo = c);
            }
            "volume" => {
                let i = e.cursor.track;
                e.with_track(i, |t| t.volume = arg.clamp(0, 127) as u8);
            }
            "pan" => {
                let i = e.cursor.track;
                e.with_track(i, |t| t.pan = arg.clamp(0, 127) as u8);
            }
            "info" => {
                if let Some((field, value)) = text.split_once('=') {
                    e.set_info(field, value);
                }
            }
            // Playing.
            "play-pause" => {
                let st = self.player.status();
                if !st.playing && !st.counting_in {
                    self.refresh();
                    let c = self.editor.cursor;
                    let here = self
                        .perf
                        .beat_at(c.track, st.pos_ms)
                        .map(|b| (b.measure, b.beat));
                    if here != Some((c.measure, c.beat)) {
                        self.seek_to_cursor();
                    }
                    self.update_loop();
                }
                self.play_pause();
            }
            "stop" => self.stop(),
            "seek-cursor" => self.seek_to_cursor(),
            "seek" => self.seek_ms(arg.max(0) as f64),
            "sound" => self.set_sound(arg.clamp(0, 2) as u8),
            "dark-pages" => {
                self.settings.dark_pages = arg != 0;
                self.settings.save();
            }
            "speed" => self.set_speed(SPEEDS[arg.clamp(0, SPEEDS.len() as i32 - 1) as usize]),
            "speed-step" => self.step_speed(arg > 0),
            "speed-reset" => self.set_speed(1.0),
            "view-mode" => {
                self.settings.pages = arg == 1;
                self.settings.save();
            }
            "notation" => {
                let (staff, tab) = match arg {
                    1 => (false, true),
                    2 => (true, false),
                    _ => (true, true),
                };
                self.settings.show_staff = staff;
                self.settings.show_tab = tab;
                self.settings.save();
            }
            "paper" => {
                self.settings.paper = if arg == 1 { "Letter" } else { "A4" }.into();
                self.settings.save();
            }
            "pick-fx" => {
                if let Some(g) = crate::view::FxGroup::by_id(text) {
                    g.pick(&mut self.editor, arg.max(0) as usize);
                }
            }
            "loop" => {
                let on = !self.looping;
                self.set_looping(on);
            }
            "metronome" => {
                let on = !self.settings.metronome;
                self.set_metronome(on);
            }
            "count-in" => {
                let on = !self.settings.count_in;
                self.set_count_in(on);
            }
            "follow" => self.follow = !self.follow,
            "volume-all" => self.set_volume(arg as f32 / 100.0),
            "soundfont-step" => self.cycle_soundfont(arg),
            "audition" => {
                self.settings.audition = !self.settings.audition;
                self.settings.save();
            }
            "reopen-last" => {
                self.settings.reopen_last = !self.settings.reopen_last;
                self.settings.save();
            }
            "theme" => {
                self.settings.theme = text.to_string();
                self.settings.save();
            }
            // The file browser's width (dp or pixels), and the edit or
            // track panel shown.
            "browser-width" => {
                self.settings.browser_width = (arg as f32).clamp(180.0, 4000.0);
                self.settings.save();
            }
            "side-open" => {
                self.settings.side_open = arg != 0;
                self.settings.save();
            }
            "tab-scale" => {
                self.settings.tab_scale = (arg as f32 / 100.0).clamp(0.5, 2.5);
                self.settings.save();
            }
            "new" => self.new_document(),
            _ => return Some(format!("Unknown action {name}")),
        }
        if audition {
            self.audition();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn acts() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TABBY_HOME", dir.path());
        let mut s = Session::new(Settings::default());
        assert!(s.act("digit", 5, "").is_none());
        s.act("effect", 0, "hammer");
        assert!(s.editor.is_on(Effect::Hammer));
        s.act("signature", 1, "");
        assert_eq!(s.editor.doc.measures[0].sig, (3, 4));
        s.act("add-track", 1, "");
        assert_eq!(s.editor.doc.tracks.len(), 2);
        s.act("info", 0, "title=Hello");
        assert_eq!(s.editor.doc.info.title, "Hello");
        assert_eq!(parse_endings("1, 3"), 0b101);
        assert!(s.act("nonsense", 0, "").is_some());
    }

    #[test]
    fn repeats_the_selected_bars() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TABBY_HOME", dir.path());
        let mut s = Session::new(Settings::default());
        for _ in 0..3 {
            s.act("append-bar", 0, "");
        }
        // Nothing selected: the end of a repeat at the cursor's bar.
        s.act("repeat-times", 2, "");
        let m = &s.editor.doc.measures;
        assert!(!m[3].repeat_open && m[3].repeat_close == 1);
        s.act("undo", 0, "");
        // Bars 2 to 3 selected: one repeat round them.
        s.editor.cursor.measure = 1;
        s.act("select-to", 2, "");
        assert_eq!(s.view().repeat_bars, 2);
        s.act("repeat-times", 3, "");
        let m = &s.editor.doc.measures;
        assert!(m[1].repeat_open && m[1].repeat_close == 0);
        assert!(!m[2].repeat_open && m[2].repeat_close == 2);
        assert!(!m[0].repeat_open && !m[3].repeat_open && m[3].repeat_close == 0);
        assert_eq!(s.view().repeat_times, 3);
        assert!(s.view().repeat_open);
        // And off again.
        s.act("repeat-times", 1, "");
        assert!(s
            .editor
            .doc
            .measures
            .iter()
            .all(|h| !h.repeat_open && h.repeat_close == 0));
        // Notes picked out across bars 1 to 4 count as those bars.
        s.act("clear-selection", 0, "");
        s.editor.picked = vec![
            crate::NoteRef {
                measure: 0,
                voice: 0,
                beat: 0,
                string: 0,
            },
            crate::NoteRef {
                measure: 3,
                voice: 0,
                beat: 0,
                string: 0,
            },
        ];
        for m in [0, 3] {
            s.editor.cursor = crate::Cursor {
                measure: m,
                ..Default::default()
            };
            s.editor.digit(5);
        }
        assert_eq!(s.editor.repeat_range(), Some((0, 3)));
        s.act("repeat-times", 2, "");
        assert!(s.editor.doc.measures[0].repeat_open);
        assert_eq!(s.editor.doc.measures[3].repeat_close, 1);
    }

    #[test]
    fn merges_tracks_and_imports_clean() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TABBY_HOME", dir.path());
        let mut s = Session::new(Settings::default());
        s.act("digit", 3, "");
        s.act("add-track", 0, "");
        s.act("right", 0, "");
        s.act("digit", 5, "");
        assert_eq!(s.view().merge_choices, vec![(0, "Guitar".to_string())]);
        let msg = s.act("merge-track", 0, "").unwrap();
        assert!(msg.starts_with("Merged"), "{msg}");
        assert_eq!(s.editor.doc.tracks.len(), 1);
        assert_eq!(s.editor.doc.tracks[0].name, "Guitar 2 + Guitar");
        let notes = s.editor.doc.tracks[0]
            .bars
            .iter()
            .flat_map(|b| b.voices.iter().flatten())
            .filter(|b| !b.is_rest())
            .count();
        assert_eq!(notes, 2);
        s.act("undo", 0, "");
        assert_eq!(s.editor.doc.tracks.len(), 2);
        // Muting is listening, not editing.
        s.editor.dirty = false;
        s.act("mute", 0, "");
        assert!(!s.editor.dirty);
    }
}
