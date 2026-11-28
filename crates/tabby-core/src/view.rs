//! What the panels show, worked out once for every interface: the cursor's
//! note value, note and effects, its bar, its track, the tracks, the song
//! and how it plays.

use tablature::doc::{dynamic_name, dynamic_vel, Duration, Track, DYNAMICS};

use crate::actions::SIGNATURES;
use crate::editor::Effect;
use crate::session::{Session, SPEEDS};
use crate::GM_PROGRAMS;

/// The note's effects in the panel, with short labels.
pub const NOTE_EFFECTS: [(Effect, &str); 27] = [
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

/// The beat's effects in the panel.
pub const BEAT_EFFECTS: [(Effect, &str); 9] = [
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

/// Effects that exclude each other, picked from one list (none first).
#[derive(Clone, Copy, Debug)]
pub struct FxGroup {
    pub id: &'static str,
    /// Shown when none is chosen.
    pub label: &'static str,
    pub none: &'static str,
    pub items: &'static [(Effect, &'static str)],
    /// Of the whole beat (else of the note).
    pub beat: bool,
}

pub const FX_GROUPS: [FxGroup; 7] = [
    FxGroup {
        id: "slide",
        label: "Slide",
        none: "No slide",
        items: &[
            (Effect::Slide, "Legato slide"),
            (Effect::ShiftSlide, "Shift slide"),
            (Effect::SlideInBelow, "Slide in from below ↗"),
            (Effect::SlideInAbove, "Slide in from above ↘"),
            (Effect::SlideOutDown, "Slide out down ↘"),
            (Effect::SlideOutUp, "Slide out up ↗"),
        ],
        beat: false,
    },
    FxGroup {
        id: "bend",
        label: "Bend",
        none: "No bend",
        items: &[
            (Effect::Bend, "Bend: full"),
            (Effect::BendHalf, "Bend: ½"),
            (Effect::BendRelease, "Bend and release"),
            (Effect::PreBend, "Pre-bend and release"),
        ],
        beat: false,
    },
    FxGroup {
        id: "harmonic",
        label: "Harmonic",
        none: "No harmonic",
        items: &[
            (Effect::Harmonic, "Natural harmonic"),
            (Effect::ArtificialHarmonic, "Artificial harmonic (A.H.)"),
            (Effect::PinchHarmonic, "Pinch harmonic (P.H.)"),
            (Effect::TappedHarmonic, "Tapped harmonic (T.H.)"),
        ],
        beat: false,
    },
    FxGroup {
        id: "accent",
        label: "Accent",
        none: "No accent",
        items: &[
            (Effect::Accent, "Accent >"),
            (Effect::HeavyAccent, "Heavy accent ^"),
        ],
        beat: false,
    },
    FxGroup {
        id: "strum",
        label: "Strum",
        none: "No strum",
        items: &[
            (Effect::StrokeDown, "Strum down ↓"),
            (Effect::StrokeUp, "Strum up ↑"),
        ],
        beat: true,
    },
    FxGroup {
        id: "pick",
        label: "Pick",
        none: "No pick stroke",
        items: &[
            (Effect::PickDown, "Downstroke ⊓"),
            (Effect::PickUp, "Upstroke V"),
        ],
        beat: true,
    },
    FxGroup {
        id: "technique",
        label: "Tap/slap",
        none: "None",
        items: &[
            (Effect::Tap, "Tap"),
            (Effect::Slap, "Slap"),
            (Effect::Pop, "Pop"),
        ],
        beat: true,
    },
];

/// The note's effects that go on and off on their own.
pub const FX_TOGGLES: [(Effect, &str); 11] = [
    (Effect::Hammer, "H/P"),
    (Effect::Vibrato, "Vibrato"),
    (Effect::Tie, "Tie"),
    (Effect::PalmMute, "P.M."),
    (Effect::LetRing, "Let ring"),
    (Effect::Dead, "Dead ×"),
    (Effect::Ghost, "Ghost ( )"),
    (Effect::Staccato, "Staccato"),
    (Effect::Tremolo, "Trem. pick"),
    (Effect::Trill, "Trill"),
    (Effect::Grace, "Grace"),
];

/// The beat's effects that go on and off on their own.
pub const BEAT_TOGGLES: [(Effect, &str); 2] =
    [(Effect::FadeIn, "Fade in"), (Effect::Dip, "W/bar dip")];

impl FxGroup {
    pub fn by_id(id: &str) -> Option<&'static FxGroup> {
        FX_GROUPS.iter().find(|g| g.id == id)
    }

    /// Which is on (1 the first item), 0 for none.
    pub fn current(&self, e: &crate::Editor) -> usize {
        self.items
            .iter()
            .position(|(fx, _)| e.is_on(*fx))
            .map_or(0, |i| i + 1)
    }

    /// The list: none, then the items.
    pub fn names(&self) -> Vec<String> {
        std::iter::once(self.none.to_string())
            .chain(self.items.iter().map(|i| i.1.to_string()))
            .collect()
    }

    /// Picks item `index` (0 none) for the cursor's note or beat.
    pub fn pick(&self, e: &mut crate::Editor, index: usize) {
        let cur = self.current(e);
        if index == cur {
            return;
        }
        if cur > 0 {
            e.toggle(self.items[cur - 1].0);
        }
        if index > 0 && index <= self.items.len() {
            e.toggle(self.items[index - 1].0);
        }
    }
}

/// The key signatures offered (index: sharps + 7).
pub fn key_names() -> Vec<String> {
    const MAJ: [&str; 15] = [
        "Cb", "Gb", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#",
    ];
    const MIN: [&str; 15] = [
        "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#", "G#", "D#", "A#",
    ];
    (-7..=7i32)
        .map(|k| {
            let i = (k + 7) as usize;
            let acc = match k {
                0 => "no sharps or flats".to_string(),
                k if k > 0 => format!("{k} sharp{}", if k > 1 { "s" } else { "" }),
                k => format!("{} flat{}", -k, if k < -1 { "s" } else { "" }),
            };
            format!("{} major / {} minor ({acc})", MAJ[i], MIN[i])
        })
        .collect()
}

/// What a track is played on, in a line: "Distortion Guitar · E A D G B E".
pub fn track_detail(t: &Track) -> String {
    if t.drums {
        return "Drum kit".into();
    }
    let program = GM_PROGRAMS.get(t.program as usize).copied().unwrap_or("");
    let mut s = format!("{program} · {}", crate::tuning_text(&t.strings));
    if t.capo > 0 {
        s.push_str(&format!(" · capo {}", t.capo));
    }
    s
}

/// General MIDI drum names.
pub fn drum_name(key: u8) -> &'static str {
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

#[derive(Clone, Debug, PartialEq)]
pub struct EffectView {
    pub id: String,
    pub label: String,
    pub name: String,
    pub on: bool,
    /// Of the whole beat (else of the note).
    pub beat: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackView {
    pub name: String,
    pub detail: String,
    pub drums: bool,
    pub bass: bool,
    pub muted: bool,
    pub soloed: bool,
    pub audible: bool,
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct PanelView {
    pub title: String,
    pub dirty: bool,
    // The note value.
    pub base: u8,
    pub dots: u8,
    pub tuplet: u8,
    pub rest: bool,
    pub voice: u8,
    pub where_: String,
    pub note_info: String,
    pub has_note: bool,
    /// 0 ppp ... 7 fff; -1 none.
    pub dynamic: i32,
    pub effects: Vec<EffectView>,
    pub beat_text: String,
    pub can_undo: bool,
    pub can_redo: bool,
    pub has_clip: bool,
    pub has_selection: bool,
    // The bar.
    pub signature: i32,
    pub signature_text: String,
    pub tempo: String,
    pub repeat_open: bool,
    pub repeat_times: i32,
    /// The bars a repeat set now goes round (0: the cursor's bar only).
    pub repeat_bars: i32,
    /// The tracks the cursor's can be merged with: (index, name).
    pub merge_choices: Vec<(i32, String)>,
    /// The file browser's width, and the edit panel shown.
    pub browser_width: f32,
    pub side_open: bool,
    pub endings: String,
    pub marker: String,
    pub key: i32,
    pub swing: bool,
    pub bar_info: String,
    // The tracks.
    pub tracks: Vec<TrackView>,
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
    // The song.
    pub song_title: String,
    pub artist: String,
    pub album: String,
    pub music: String,
    pub words: String,
    pub tab_by: String,
    pub copyright: String,
    pub format: String,
    // Playing.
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
    /// 0 staff and tab, 1 tab, 2 staff.
    pub notation: i32,
    /// 0 A4, 1 Letter.
    pub paper: i32,
    /// Effects that exclude each other: (id, label, names (none first),
    /// which is on, of the beat).
    pub fx_groups: Vec<(String, String, Vec<String>, i32, bool)>,
    /// Notes picked out (to delete, transpose or move together).
    pub picked: i32,
    /// The original game music: whether the song has it, its file, and
    /// what plays (0 the SoundFont, 1 the original, 2 both).
    pub has_original: bool,
    pub original_name: String,
    pub sound: i32,
    /// Pages drawn dark (printing stays white).
    pub dark_pages: bool,
}

impl Session {
    /// What the panels show now.
    pub fn view(&self) -> PanelView {
        let e = &self.editor;
        let c = e.cursor;
        let t = e.track();
        let beat = e.beat();
        let d: Duration = beat.map_or(e.duration, |b| b.dur);
        let sname = if t.drums {
            format!("line {}", c.string + 1)
        } else {
            let n = t.strings.len() as u8;
            format!(
                "string {} ({})",
                n - c.string,
                crate::tuning_text(&t.strings[c.string as usize..=c.string as usize])
            )
        };
        let note = e.note();
        let mut effects = Vec::new();
        for (list, is_beat) in [(&NOTE_EFFECTS[..], false), (&BEAT_EFFECTS[..], true)] {
            for (fx, short) in list {
                let (name, key) = fx.label();
                effects.push(EffectView {
                    id: fx.id().into(),
                    label: (*short).into(),
                    name: if key.is_empty() {
                        name.into()
                    } else {
                        format!("{name} ({key})")
                    },
                    on: e.is_on(*fx),
                    beat: is_beat,
                });
            }
        }
        let (a, b) = e.selected();
        let head = &e.doc.measures[a];
        let any_solo = e.doc.tracks.iter().any(|t| t.solo);
        let i = &e.doc.info;
        let picked = e.picks().len();
        PanelView {
            title: self.title(),
            dirty: e.dirty,
            base: d.base,
            dots: d.dots,
            tuplet: if d.is_tuplet() { d.tuplet.0 } else { 1 },
            rest: beat.is_none_or(|b| b.is_rest()),
            voice: c.voice as u8,
            where_: if picked > 1 {
                format!("{picked} notes selected")
            } else {
                format!(
                    "Bar {} · beat {} · {} · {}",
                    c.measure + 1,
                    c.beat + 1,
                    sname,
                    d.name()
                )
            },
            note_info: match note {
                Some(n) if t.drums => format!("Drum {} ({})", n.fret, drum_name(n.fret)),
                Some(n) => format!(
                    "Fret {} · {} · {}",
                    n.fret,
                    crate::key_name(t.key_of(n)),
                    dynamic_name(n.velocity)
                ),
                None => String::new(),
            },
            has_note: note.is_some() || picked > 0,
            dynamic: match beat.and_then(|b| b.notes.first()) {
                Some(n) => DYNAMICS
                    .iter()
                    .position(|x| x.1 == dynamic_vel(n.velocity))
                    .map_or(-1, |i| i as i32),
                None => -1,
            },
            effects,
            beat_text: beat.and_then(|b| b.text.clone()).unwrap_or_default(),
            can_undo: e.can_undo(),
            can_redo: e.can_redo(),
            has_clip: e.clip.is_some(),
            has_selection: e.selection.is_some(),
            signature: SIGNATURES
                .iter()
                .position(|s| *s == head.sig)
                .map_or(-1, |i| i as i32),
            signature_text: format!("{}/{}", head.sig.0, head.sig.1),
            tempo: match (a, head.tempo) {
                (0, _) => format!("{}", e.doc.tempo.round()),
                (_, Some(t)) => format!("{}", t.round()),
                _ => String::new(),
            },
            repeat_open: e.doc.measures[e.repeat_range().map_or(a, |r| r.0)].repeat_open,
            repeat_times: e.doc.measures[e.repeat_range().map_or(b, |r| r.1)].repeat_close as i32
                + 1,
            repeat_bars: e.repeat_range().map_or(0, |(x, y)| (y - x + 1) as i32),
            merge_choices: e
                .merge_choices()
                .into_iter()
                .map(|(i, n)| (i as i32, n))
                .collect(),
            browser_width: self.settings.browser_width,
            side_open: self.settings.side_open,
            endings: (0..32)
                .filter(|k| head.endings & (1 << k) != 0)
                .map(|k| (k + 1).to_string())
                .collect::<Vec<_>>()
                .join(", "),
            marker: head.marker.clone().unwrap_or_default(),
            key: head.key as i32 + 7,
            swing: head.swing,
            bar_info: if a == b {
                format!(
                    "Bar {} of {} · ♩ = {}",
                    a + 1,
                    e.doc.measures.len(),
                    e.doc.tempo_at(a).round()
                )
            } else {
                format!("Bars {}–{} selected", a + 1, b + 1)
            },
            tracks: e
                .doc
                .tracks
                .iter()
                .enumerate()
                .map(|(k, t)| TrackView {
                    name: t.name.clone(),
                    detail: track_detail(t),
                    drums: t.drums,
                    bass: !t.drums && t.strings.iter().copied().max().unwrap_or(64) <= 50,
                    muted: t.mute,
                    soloed: t.solo,
                    audible: if any_solo { t.solo } else { !t.mute },
                    current: k == c.track,
                })
                .collect(),
            track: c.track as i32,
            track_name: t.name.clone(),
            program: t.program as i32,
            drums: t.drums,
            tuning: crate::tuning_index(&t.strings).map_or(-1, |i| i as i32),
            tuning_text: crate::tuning_text(&t.strings),
            capo: t.capo as i32,
            strings: t.strings.len() as i32,
            volume: t.volume as i32,
            pan: t.pan as i32,
            song_title: i.title.clone(),
            artist: i.artist.clone(),
            album: i.album.clone(),
            music: i.music.clone(),
            words: i.words.clone(),
            tab_by: i.tab_by.clone(),
            copyright: i.copyright.clone(),
            format: e.doc.format.clone(),
            speed: SPEEDS
                .iter()
                .position(|&s| (s - self.speed).abs() < 1e-6)
                .map_or(-1, |i| i as i32),
            speed_text: format!("{}%", (self.speed * 100.0).round()),
            looping: self.looping,
            metronome: self.settings.metronome,
            count_in: self.settings.count_in,
            follow: self.follow,
            soundfont: self.soundfont_name.clone(),
            has_soundfont: self.player.has_soundfont(),
            volume_all: (self.settings.volume * 100.0).round() as i32,
            audition: self.settings.audition,
            reopen_last: self.settings.reopen_last,
            theme: self.settings.theme.clone(),
            tab_scale: (self.settings.tab_scale * 100.0).round() as i32,
            view_mode: if self.settings.pages { 1 } else { 0 },
            notation: match (self.settings.show_staff, self.settings.show_tab) {
                (true, true) => 0,
                (false, _) => 1,
                (true, false) => 2,
            },
            paper: (self.settings.page() == crate::layout::Page::LETTER) as i32,
            fx_groups: FX_GROUPS
                .iter()
                .map(|g| {
                    (
                        g.id.to_string(),
                        g.label.to_string(),
                        g.names(),
                        g.current(&self.editor) as i32,
                        g.beat,
                    )
                })
                .collect(),
            picked: picked as i32,
            has_original: self.original.is_some(),
            original_name: self
                .original
                .as_ref()
                .map(|o| o.name().to_string())
                .unwrap_or_default(),
            sound: self.settings.sound as i32,
            dark_pages: self.settings.dark_pages,
        }
    }
}
