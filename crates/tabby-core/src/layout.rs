//! Where everything on the tab goes: bars laid out in rows across the
//! width there is, each beat given room by its note value, the notes on
//! their strings, effect marks above the staff, the rhythm below it, and
//! which beat and string a click lands on. Both interfaces (Slint on the
//! desktop, Compose on Android) draw from this, in logical pixels.

use tablature::doc::{Beat, Document, Harmonic, Note, Slide, Stroke, Technique, Track};

/// Sizes the layout is made with.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Between strings.
    pub gap: f32,
    /// The room a sixty-fourth gets; longer values get more.
    pub unit: f32,
    /// Above the top string, for effect marks.
    pub above: f32,
    /// Below the bottom string, for the rhythm.
    pub below: f32,
    /// Left of the first bar, for the strings' names.
    pub label: f32,
    /// How wide a digit of a fret number is drawn.
    pub digit: f32,
    /// Standard notation shown (above the tab).
    pub staff: bool,
    /// The tab shown.
    pub tab: bool,
    /// Between the staff's lines.
    pub sp: f32,
    /// Laid out on pages of this size (else one long sheet).
    pub page: Option<Page>,
}

/// A page's size and margins, in logical pixels (96 a inch).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub w: f32,
    pub h: f32,
    pub margin: f32,
    /// Between pages on the screen.
    pub gap: f32,
}

impl Page {
    pub const A4: Page = Page {
        w: 794.0,
        h: 1123.0,
        margin: 56.0,
        gap: 28.0,
    };
    pub const LETTER: Page = Page {
        w: 816.0,
        h: 1056.0,
        margin: 56.0,
        gap: 28.0,
    };
}

/// A page laid out: where it is down the sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageBox {
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Text on a page outside the rows: the title block, page numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageText {
    /// Where it is anchored (by `align`) and its top.
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub size: f32,
    /// 0 left, 1 centred, 2 right.
    pub align: u8,
    pub bold: bool,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            gap: 15.0,
            unit: 15.0,
            above: 58.0,
            below: 40.0,
            label: 24.0,
            digit: 8.0,
            staff: false,
            tab: true,
            sp: 8.0,
            page: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarBox {
    pub x: f32,
    pub w: f32,
    pub measure: usize,
    pub number: String,
    /// Shown where it changes: "3/4".
    pub sig: String,
    /// Where the time signature's numerals are centred across (in the
    /// same column on the staff and the tab).
    pub sig_x: f32,
    pub repeat_open: bool,
    /// Times played, where a repeat closes ("x3"), else empty.
    pub repeat_close: String,
    /// Alternate ending: "1." or "1, 2."
    pub ending: String,
    pub marker: String,
    /// A tempo change: "♩ = 120".
    pub tempo: String,
    /// Holds more than its time signature allows.
    pub overfull: bool,
    pub selected: bool,
    /// Carried on from the row before: a bar too long for one row is
    /// wrapped onto the next, and the piece after the break has no bar
    /// line at its start (nor number, signature or headings).
    pub cont_in: bool,
    /// Carried on onto the next row: no bar line at its end.
    pub cont_out: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BeatBox {
    pub x: f32,
    pub w: f32,
    pub measure: usize,
    pub voice: usize,
    pub beat: usize,
    pub rest: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteMark {
    /// The middle of the number.
    pub x: f32,
    /// 0 is the lowest string.
    pub string: u8,
    pub text: String,
    /// Drawn dimmer: a tied note, a ghost note, the second voice.
    pub dim: bool,
    pub voice: usize,
    pub measure: usize,
    pub beat: usize,
}

/// A mark above the staff, in lanes counted up from the top string.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextMark {
    pub x: f32,
    pub lane: u8,
    pub text: String,
    /// Stretches to here (palm muting, let ring...), else 0.
    pub until: f32,
}

/// A line between notes: a slur (hammer-on, tie), a slide, a bend.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineMark {
    pub x0: f32,
    /// In strings (0 the lowest; above the top string for bends' tops).
    pub s0: f32,
    pub x1: f32,
    pub s1: f32,
    /// 0 slur, 1 slide, 2 bend (an arrow), 3 vibrato (a wave).
    pub kind: u8,
}

/// A beat's note value drawn below the staff.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RhythmMark {
    pub x: f32,
    /// Flags or beams: 1 for an eighth, 2 for a sixteenth...
    pub flags: u8,
    /// Has a stem (half notes and shorter).
    pub stem: bool,
    /// A half note's stem is shorter.
    pub half: bool,
    pub dots: u8,
    /// Beamed to the next beat (same flags count, same beat of the bar).
    pub beam: bool,
    /// Where the next beat is (for the beam).
    pub next_x: f32,
    /// The beat before is beamed to this one (so it has no flag).
    pub beamed_in: bool,
    /// "3" over a triplet's first beat.
    pub tuplet: String,
    pub rest: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub y: f32,
    pub height: f32,
    pub bars: Vec<BarBox>,
    pub beats: Vec<BeatBox>,
    pub notes: Vec<NoteMark>,
    pub texts: Vec<TextMark>,
    pub lines: Vec<LineMark>,
    pub rhythm: Vec<RhythmMark>,
    /// Standard notation.
    pub ink: crate::notation::Ink,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub rows: Vec<Row>,
    pub width: f32,
    pub height: f32,
    pub strings: usize,
    /// Lowest first.
    pub string_names: Vec<String>,
    pub style: StyleOut,
    /// The pages (empty on one long sheet).
    pub pages: Vec<PageBox>,
    /// The title block and page numbers.
    pub texts: Vec<PageText>,
}

/// The sizes a layout was made with, for drawing it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StyleOut {
    pub gap: f32,
    /// Down to the tab's top string.
    pub above: f32,
    pub below: f32,
    /// Where the bars start (after the strings' names).
    pub label: f32,
    /// Where the row starts (the page's margin).
    pub left: f32,
    pub tab: bool,
    pub staff: bool,
    /// The staff's top line, and the space between its lines.
    pub staff_top: f32,
    pub sp: f32,
    /// The top of the marks' lowest lane above the staff.
    pub lanes: f32,
    /// The top and bottom of the staves shown.
    pub top: f32,
    pub bottom: f32,
}

impl Row {
    /// Where string `s` is drawn, down from the row's top.
    pub fn string_y(&self, style: &StyleOut, strings: usize, s: f32) -> f32 {
        style.above + (strings as f32 - 1.0 - s) * style.gap
    }
}

const NAMES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];

/// A note as written on its string.
pub fn note_text(n: &Note, drums: bool) -> String {
    let mut s = if n.fx.dead {
        "x".to_string()
    } else {
        n.fret.to_string()
    };
    if n.fx.harmonic != Harmonic::None && !n.fx.dead && !drums {
        s = format!("<{s}>");
    }
    if n.fx.ghost {
        s = format!("({s})");
    }
    if n.tie {
        s = format!("({})", n.fret);
    }
    s
}

fn weight(b: &Beat) -> f32 {
    let w = match b.dur.base {
        1 => 4.2,
        2 => 3.1,
        4 => 2.3,
        8 => 1.75,
        16 => 1.4,
        32 => 1.15,
        _ => 1.0,
    };
    w * match b.dur.dots {
        0 => 1.0,
        1 => 1.25,
        _ => 1.4,
    }
}

/// Bend amounts as written: "full", "½", "1½"...
pub fn bend_label(hundredths: i16) -> String {
    let quarters = (hundredths.abs() as f32 / 25.0).round() as i32;
    let whole = quarters / 4;
    let frac = match quarters % 4 {
        1 => "¼",
        2 => "½",
        3 => "¾",
        _ => "",
    };
    let s = match (whole, frac) {
        (0, "") => "0".to_string(),
        (1, "") => "full".to_string(),
        (0, f) => f.to_string(),
        (w, f) => format!("{w}{f}"),
    };
    if hundredths < 0 {
        format!("-{s}")
    } else {
        s
    }
}

/// A bar, or the piece of one that fits a row: the first voice's beats
/// `from..to`, carried on from the row before or onto the next.
#[derive(Clone, Copy, Debug)]
struct Unit {
    m: usize,
    from: usize,
    to: usize,
    cont_in: bool,
    cont_out: bool,
}

/// Lays out `track` across `width`, or on pages of `style.page` (then
/// `width` is the page's).
pub fn layout(
    doc: &Document,
    track: usize,
    width: f32,
    style: Style,
    selection: Option<(usize, usize)>,
) -> Layout {
    use crate::notation::{self, NBeat, Staff};
    let t = &doc.tracks[track];
    let n = t.strings.len().max(1);
    let show_staff = style.staff;
    let show_tab = style.tab || !style.staff;
    let sp = style.sp;
    let tab_h = (n as f32 - 1.0) * style.gap;
    let (left, width) = match style.page {
        Some(p) => (p.margin, p.w - p.margin),
        None => (0.0, width),
    };
    let label = left + style.label;

    // Down a row: the headings (tempo, marker, ending), the staff with
    // room for its highest and lowest notes, the marks' lanes, the tab.
    let probe = Staff::for_track(t, 0.0, sp);
    let (lo, hi) = if show_staff { probe.range(t) } else { (0, 8) };
    let above_room = ((hi - 8).max(2) as f32 * sp / 2.0 + sp * 2.0).min(sp * 9.0);
    let below_room = ((-lo).max(2) as f32 * sp / 2.0 + sp * 2.0).min(sp * 9.0);
    let head_h = 34.0;
    let (staff_top, tab_top, lanes, row_h) = if show_staff && show_tab {
        let staff_top = head_h + above_room;
        let tab_top = staff_top + 4.0 * sp + below_room + 56.0;
        (staff_top, tab_top, tab_top - 30.0, tab_top + tab_h + 22.0)
    } else if show_staff {
        let staff_top = head_h + 52.0 + above_room;
        (
            staff_top,
            staff_top,
            head_h + 37.5,
            staff_top + 4.0 * sp + below_room + 10.0,
        )
    } else {
        // The marks' lanes go up from the tab into the headings' room:
        // with words or chord names (lane 3) or P.M. and let ring (lane
        // 2) above the tab, the tab moves down to keep them clear of the
        // tempo, marker and ending.
        let tab_top = style
            .above
            .max(head_h - 4.0 + 30.0 + top_lane(t) as f32 * LANE);
        (
            tab_top,
            tab_top,
            tab_top - 30.0,
            tab_top + tab_h + style.below,
        )
    };
    let out_style = StyleOut {
        gap: style.gap,
        above: tab_top,
        below: style.below,
        label,
        left,
        tab: show_tab,
        staff: show_staff,
        staff_top,
        sp,
        lanes,
        top: if show_staff { staff_top } else { tab_top },
        bottom: if show_tab {
            tab_top + tab_h
        } else {
            staff_top + 4.0 * sp
        },
    };
    let mut names: Vec<String> = t
        .strings
        .iter()
        .map(|&k| {
            if t.drums {
                String::new()
            } else {
                NAMES[k as usize % 12].to_string()
            }
        })
        .collect();
    if names.len() > 1 && names[0] == names[names.len() - 1] && !names[0].is_empty() {
        let last = names.len() - 1;
        names[last] = names[last].to_lowercase();
    }

    // Each bar's natural width: its beats, and its heading.
    struct Natural {
        head: f32,
        beats: Vec<f32>,
        tail: f32,
    }
    let mut naturals = Vec::with_capacity(doc.measures.len());
    let mut prev_sig = None;
    for (m, head) in doc.measures.iter().enumerate() {
        let bar = &t.bars[m];
        let mut h = 10.0;
        if prev_sig != Some(head.sig) {
            h += 16.0;
            if show_staff {
                h += 6.0;
            }
        }
        if head.repeat_open {
            h += 8.0;
        }
        prev_sig = Some(head.sig);
        let beats: Vec<f32> = bar
            .voice(0)
            .iter()
            .map(|b| {
                let widest = b
                    .notes
                    .iter()
                    .map(|n| note_text(n, t.drums).chars().count())
                    .max()
                    .unwrap_or(1) as f32;
                let w = (weight(b) * style.unit).max(widest * style.digit + 10.0);
                if show_staff {
                    w.max(2.4 * sp + 12.0)
                } else {
                    w
                }
            })
            .collect();
        let tail = if head.repeat_close > 0 { 12.0 } else { 4.0 };
        naturals.push(Natural {
            head: h,
            beats,
            tail,
        });
    }
    // Room for the clef and key at the start of a row, and for a key
    // that changes within one.
    let row_start = |m: usize| -> f32 {
        if show_staff {
            notation::clef_width(sp) + notation::key_width(doc.measures[m].key, sp) + 8.0
        } else {
            0.0
        }
    };
    let key_change = |m: usize| -> f32 {
        if show_staff && m > 0 && doc.measures[m].key != doc.measures[m - 1].key {
            notation::key_width(doc.measures[m].key, sp) + 6.0
        } else {
            0.0
        }
    };
    let fixed_of = |m: usize, first: bool| -> f32 {
        naturals[m].head + naturals[m].tail + if first { row_start(m) } else { key_change(m) }
    };

    // Bars into pieces: a whole bar, or, where one is too long for a row
    // (a shred run of thirty-seconds), runs of its beats, each a row
    // wide, wrapped down the rows.
    let avail = (width - label - 8.0).max(120.0);
    // A piece carried on from the row before starts with this much room.
    const CONT_HEAD: f32 = 6.0;
    let mut rows_of: Vec<Vec<Unit>> = Vec::new();
    let mut cur: Vec<Unit> = Vec::new();
    let mut used = 0.0;
    for (m, nat) in naturals.iter().enumerate() {
        let beats: f32 = nat.beats.iter().sum();
        let n = nat.beats.len();
        let whole = Unit {
            m,
            from: 0,
            to: n,
            cont_in: false,
            cont_out: false,
        };
        // On this row, or whole on the next.
        let here = fixed_of(m, cur.is_empty()) + beats;
        if used + here <= avail {
            cur.push(whole);
            used += here;
            continue;
        }
        let alone = fixed_of(m, true) + beats;
        if alone <= avail || n < 2 {
            if !cur.is_empty() {
                rows_of.push(std::mem::take(&mut cur));
            }
            cur.push(whole);
            used = alone;
            continue;
        }
        // Too long for any row: its beats as far as the row goes, the
        // rest wrapped onto the rows after.
        let fit = |start: f32, from: usize| -> usize {
            let mut used = start;
            let mut to = from;
            while to < n {
                let tail = if to + 1 == n { nat.tail } else { 0.0 };
                if used + nat.beats[to] + tail > avail {
                    break;
                }
                used += nat.beats[to];
                to += 1;
            }
            to
        };
        let mut from = 0;
        while from < n {
            let head = if from == 0 { nat.head } else { CONT_HEAD };
            let pre = |first: bool| if first { row_start(m) } else { key_change(m) };
            let mut start = used + pre(cur.is_empty()) + head;
            let mut to = fit(start, from);
            // Not begun at the end of a row for only a few beats.
            if !cur.is_empty() && to - from < 4.min(n - from) {
                rows_of.push(std::mem::take(&mut cur));
                start = pre(true) + head;
                to = fit(start, from);
            }
            let mut to = to.max(from + 1);
            // Broken on a beat (not in a beamed group) where one is near.
            if to < n {
                let head = &doc.measures[m];
                let beat_len = if tablature::meter::compound(head.sig) {
                    tablature::doc::PPQ * 3 / 2
                } else {
                    tablature::doc::PPQ * 4 / head.sig.1.max(1) as u32
                };
                let v0 = t.bars[m].voice(0);
                let tick_of = |k: usize| -> u32 { v0[..k].iter().map(|b| b.dur.ticks()).sum() };
                if let Some(k) = (from + (to - from) / 2 + 1..to)
                    .rev()
                    .find(|&k| tick_of(k) % beat_len == 0)
                {
                    to = k;
                }
            }
            let tail = if to == n { nat.tail } else { 0.0 };
            cur.push(Unit {
                m,
                from,
                to,
                cont_in: from > 0,
                cont_out: to < n,
            });
            used = start + nat.beats[from..to].iter().sum::<f32>() + tail;
            if to < n {
                rows_of.push(std::mem::take(&mut cur));
                used = 0.0;
            }
            from = to;
        }
    }
    if !cur.is_empty() {
        rows_of.push(cur);
    }
    // A piece's room besides its beats, first in its row or not.
    let fixed_u = |u: &Unit, first: bool| -> f32 {
        let nat = &naturals[u.m];
        let head = if u.cont_in { CONT_HEAD } else { nat.head };
        let tail = if u.cont_out { 0.0 } else { nat.tail };
        let pre = if first {
            row_start(u.m)
        } else if u.cont_in {
            0.0
        } else {
            key_change(u.m)
        };
        head + tail + pre
    };
    let beats_u = |u: &Unit| -> f32 { naturals[u.m].beats[u.from..u.to].iter().sum() };

    let staff = Staff::for_track(t, staff_top, sp);
    let mut ties: [Vec<(i32, f32)>; 2] = [Vec::new(), Vec::new()];
    let mut rows = Vec::new();
    let mut sig_shown = None;
    for (ri, ms) in rows_of.iter().enumerate() {
        let fixed: f32 = ms.iter().enumerate().map(|(j, u)| fixed_u(u, j == 0)).sum();
        let flex: f32 = ms.iter().map(&beats_u).sum();
        let natural = fixed + flex;
        let last = ri + 1 == rows_of.len();
        // Stretch the beats to fill the row (not a short last row).
        let scale = if flex > 0.0 && (!last || natural > avail * 0.7) {
            ((avail - fixed) / flex).max(1.0)
        } else {
            1.0
        };
        let mut row = Row {
            y: ri as f32 * row_h,
            height: row_h,
            ..Default::default()
        };
        // Ties into the row start at its left.
        for v in ties.iter_mut() {
            for e in v.iter_mut() {
                e.1 = label;
            }
        }
        let mut x = label;
        for (j, u) in ms.iter().enumerate() {
            let m = u.m;
            let head = &doc.measures[m];
            let nat = &naturals[m];
            let bar_x = x;
            let pre = if j == 0 {
                row_start(m)
            } else if u.cont_in {
                0.0
            } else {
                key_change(m)
            };
            let sig = if !u.cont_in && sig_shown != Some(head.sig) {
                format!("{}/{}", head.sig.0, head.sig.1)
            } else {
                String::new()
            };
            sig_shown = Some(head.sig);
            let tempo = match (u.cont_in, m, head.tempo) {
                (true, _, _) => String::new(),
                (_, 0, _) => format!("♩ = {}", doc.tempo.round()),
                (_, _, Some(b)) => format!("♩ = {}", b.round()),
                _ => String::new(),
            };
            let ending = if head.endings != 0 && !u.cont_in {
                let nums: Vec<String> = (0..32)
                    .filter(|b| head.endings & (1 << b) != 0)
                    .map(|b| (b + 1).to_string())
                    .collect();
                format!("{}.", nums.join(", "))
            } else {
                String::new()
            };
            let bar = &t.bars[m];
            let len = head.ticks();
            let overfull = (0..bar.voices.len()).any(|v| bar.voice_ticks(v) > len);
            let first_beat = x + pre + if u.cont_in { CONT_HEAD } else { nat.head };
            let mut bx = first_beat;
            // The ticks this piece of the bar covers.
            let v0 = bar.voice(0);
            let tick_of = |k: usize| -> u32 { v0[..k].iter().map(|b| b.dur.ticks()).sum() };
            let t_from = tick_of(u.from);
            let t_to = if u.cont_out { tick_of(u.to) } else { u32::MAX };
            let in_piece = |tk: u32| tk >= t_from && tk < t_to;
            // Beat positions of the first voice, and tick → x for others.
            let mut starts: Vec<(u32, f32, f32)> = Vec::new();
            let mut tick = t_from;
            for (k, b) in v0.iter().enumerate().take(u.to).skip(u.from) {
                let w = nat.beats[k] * scale;
                starts.push((tick, bx, w));
                row.beats.push(BeatBox {
                    x: bx,
                    w,
                    measure: m,
                    voice: 0,
                    beat: k,
                    rest: b.is_rest(),
                });
                tick += b.dur.ticks();
                bx += w;
            }
            let end_x = bx;
            let x_of = |tk: u32| -> f32 {
                match starts.iter().rposition(|s| s.0 <= tk) {
                    Some(i) => {
                        let (t0, x0, w) = starts[i];
                        let end = if u.cont_out { t_to } else { len };
                        let t1 = starts.get(i + 1).map_or(end.max(t0 + 1), |s| s.0);
                        x0 + w * (tk - t0) as f32 / (t1 - t0).max(1) as f32
                    }
                    None => first_beat,
                }
            };
            let beat_len = if tablature::meter::compound(head.sig) {
                tablature::doc::PPQ * 3 / 2
            } else {
                tablature::doc::PPQ * 4 / head.sig.1.max(1) as u32
            };
            let mut nbeats: Vec<NBeat> = Vec::new();
            for (vi, voice) in bar.voices.iter().enumerate() {
                let mut tick = 0u32;
                for (k, b) in voice.iter().enumerate() {
                    if !in_piece(tick) {
                        tick += b.dur.ticks();
                        continue;
                    }
                    let (x0, w) = if vi == 0 {
                        (starts[k - u.from].1, starts[k - u.from].2)
                    } else {
                        let x0 = x_of(tick);
                        let x1 = x_of(tick + b.dur.ticks());
                        (x0, (x1 - x0).max(8.0))
                    };
                    let mid = x0 + 12.0_f32.min(w / 2.0);
                    if vi > 0 {
                        row.beats.push(BeatBox {
                            x: x0,
                            w,
                            measure: m,
                            voice: vi,
                            beat: k,
                            rest: b.is_rest(),
                        });
                    }
                    place_beat(&mut row, t, b, mid, x0 + w, m, vi, k);
                    let first_tuplet = b.dur.is_tuplet()
                        && (k == 0 || voice[k - 1].dur.tuplet != b.dur.tuplet || {
                            // A new group every n beats.
                            let mut c = 0;
                            let mut j = k;
                            while j > 0 && voice[j - 1].dur.tuplet == b.dur.tuplet {
                                c += 1;
                                j -= 1;
                            }
                            c % b.dur.tuplet.0 as usize == 0
                        });
                    let tuplet = if first_tuplet {
                        b.dur.tuplet.0.to_string()
                    } else {
                        String::new()
                    };
                    if show_staff && vi < 2 {
                        nbeats.push(NBeat {
                            x: mid,
                            voice: vi,
                            tick,
                            dur: b.dur,
                            notes: b
                                .notes
                                .iter()
                                .map(|n| (t.key_of(n), n.tie, n.fx.dead))
                                .collect(),
                            tuplet: tuplet.clone(),
                        });
                    }
                    if vi == 0 {
                        // Rhythm below the staff (beamed no further than
                        // the piece).
                        let next = voice.get(k + 1).filter(|_| k + 1 < u.to);
                        let flags = match b.dur.base {
                            8 => 1,
                            16 => 2,
                            32 => 3,
                            64 => 4,
                            _ => 0,
                        };
                        let same_beat = |t0: u32, t1: u32| t0 / beat_len == t1 / beat_len;
                        let beam = flags > 0
                            && !b.is_rest()
                            && next.is_some_and(|nb| {
                                !nb.is_rest()
                                    && nb.dur.base >= 8
                                    && same_beat(tick, tick + b.dur.ticks())
                            });
                        let beamed_in = k > 0
                            && row
                                .rhythm
                                .last()
                                .is_some_and(|r| r.beam && (r.next_x - mid).abs() < 0.5);
                        row.rhythm.push(RhythmMark {
                            beamed_in,
                            x: mid,
                            flags,
                            stem: b.dur.base >= 2,
                            half: b.dur.base == 2,
                            dots: b.dur.dots,
                            beam,
                            next_x: if beam { mid + w } else { mid },
                            tuplet,
                            rest: b.is_rest(),
                        });
                    }
                    tick += b.dur.ticks();
                }
            }
            if show_staff {
                let ink = &mut row.ink;
                if j == 0 {
                    // A bar wrapped onto this row gets its clef and key again.
                    notation::clef(ink, &staff, bar_x + 6.0);
                    notation::key_signature(
                        ink,
                        &staff,
                        head.key,
                        bar_x + 4.0 + notation::clef_width(sp),
                    );
                } else if pre > 0.0 {
                    notation::key_signature(ink, &staff, head.key, bar_x + 2.0);
                }
                if !sig.is_empty() {
                    notation::time_signature(ink, &staff, head.sig, first_beat - 11.0);
                }
                notation::bar(ink, &staff, head.key, head.sig, &nbeats, &mut ties);
            }
            let w = end_x + if u.cont_out { 0.0 } else { nat.tail } - bar_x;
            row.bars.push(BarBox {
                x: bar_x,
                w,
                measure: m,
                number: if u.cont_in {
                    String::new()
                } else {
                    (m + 1).to_string()
                },
                sig,
                sig_x: first_beat - 11.0,
                repeat_open: head.repeat_open && !u.cont_in,
                repeat_close: if head.repeat_close > 0 && !u.cont_out {
                    format!("x{}", head.repeat_close as u32 + 1)
                } else {
                    String::new()
                },
                ending,
                marker: if u.cont_in {
                    String::new()
                } else {
                    head.marker.clone().unwrap_or_default()
                },
                tempo,
                overfull,
                selected: selection.is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&m)),
                cont_in: u.cont_in,
                cont_out: u.cont_out,
            });
            x = bar_x + w;
        }
        if show_staff {
            notation::lines(&mut row.ink, &staff, label, x);
        }
        merge_spans(&mut row);
        rows.push(row);
    }

    // Down the sheet, or onto pages.
    let mut pages = Vec::new();
    let mut texts = Vec::new();
    let height = match style.page {
        None => {
            // The title block across the top, as on the first page.
            let top = title_block(doc, t, width, 12.0, 18.0, &mut texts);
            for row in rows.iter_mut() {
                row.y += top;
            }
            top + rows.len() as f32 * row_h
        }
        Some(p) => {
            let page_top = |k: usize| k as f32 * (p.h + p.gap);
            let mut y = title_block(doc, t, p.w, p.margin, p.margin, &mut texts);
            let mut k = 0;
            let mut on_page = 0;
            for row in rows.iter_mut() {
                if on_page > 0 && y + row_h > page_top(k) + p.h - p.margin {
                    k += 1;
                    on_page = 0;
                    y = page_top(k) + p.margin;
                }
                row.y = y;
                y += row_h;
                on_page += 1;
            }
            let count = k + 1;
            let title = doc.info.title.trim();
            for k in 0..count {
                let top = page_top(k);
                pages.push(PageBox {
                    y: top,
                    w: p.w,
                    h: p.h,
                });
                if count > 1 {
                    texts.push(PageText {
                        x: p.w / 2.0,
                        y: top + p.h - p.margin * 0.6,
                        text: format!("{} / {count}", k + 1),
                        size: 11.0,
                        align: 1,
                        bold: false,
                    });
                }
                if k > 0 && !title.is_empty() {
                    texts.push(PageText {
                        x: p.margin,
                        y: top + p.margin * 0.4,
                        text: title.to_string(),
                        size: 10.0,
                        align: 0,
                        bold: false,
                    });
                }
            }
            page_top(count) - p.gap
        }
    };
    Layout {
        rows,
        width: style.page.map_or(width, |p| p.w),
        height,
        strings: n,
        string_names: names,
        style: out_style,
        pages,
        texts,
    }
}

/// The first page's title block: the title, subtitle and artist across
/// the middle, who wrote it on the right, the instrument and its tuning on
/// the left; the same across the top of the screen view. `w` wide, `side`
/// in from its edges, from `top` down. Returns where it ends.
fn title_block(
    doc: &Document,
    t: &Track,
    w: f32,
    side: f32,
    top: f32,
    texts: &mut Vec<PageText>,
) -> f32 {
    let i = &doc.info;
    let cx = w / 2.0;
    let mut y = top;
    let add = |texts: &mut Vec<PageText>,
               x: f32,
               y: f32,
               text: String,
               size: f32,
               align: u8,
               bold: bool| {
        texts.push(PageText {
            x,
            y,
            text,
            size,
            align,
            bold,
        })
    };
    let title = if i.title.trim().is_empty() {
        "Untitled".to_string()
    } else {
        i.title.trim().to_string()
    };
    add(texts, cx, y, title, 26.0, 1, true);
    y += 40.0;
    for s in [&i.subtitle, &i.artist] {
        if !s.trim().is_empty() {
            add(texts, cx, y, s.trim().to_string(), 15.0, 1, false);
            y += 24.0;
        }
    }
    y += 8.0;
    let mut right = Vec::new();
    if !i.music.trim().is_empty() {
        right.push(format!("Music by {}", i.music.trim()));
    }
    if !i.words.trim().is_empty() {
        right.push(format!("Words by {}", i.words.trim()));
    }
    if !i.tab_by.trim().is_empty() {
        right.push(format!("Tab by {}", i.tab_by.trim()));
    }
    let mut left = vec![t.name.clone()];
    if !t.drums {
        let mut s = format!("Tuning: {}", crate::tuning_text(&t.strings));
        if t.capo > 0 {
            s.push_str(&format!(" · capo fret {}", t.capo));
        }
        left.push(s);
    }
    for (k, s) in right.iter().enumerate() {
        add(
            texts,
            w - side,
            y + k as f32 * 16.0,
            s.clone(),
            11.0,
            2,
            false,
        );
    }
    for (k, s) in left.iter().enumerate() {
        add(texts, side, y + k as f32 * 16.0, s.clone(), 11.0, 0, false);
    }
    y + right.len().max(left.len()) as f32 * 16.0 + 18.0
}

/// How far apart the marks' lanes are (as [`crate::paint::lane_y`] has them).
pub const LANE: f32 = 12.5;

/// The highest of the marks' lanes the track puts anything in (see
/// [`place_beat`]).
fn top_lane(t: &Track) -> u8 {
    let mut top = 1;
    for b in t.bars.iter().flat_map(|bar| bar.voices.iter().flatten()) {
        if b.text.is_some() || b.fx.chord.is_some() {
            return 3;
        }
        if b.fx.tremolo_bar.is_some() || b.notes.iter().any(|n| n.fx.palm_mute || n.fx.let_ring) {
            top = 2;
        }
    }
    top
}

/// Puts a beat's notes and marks into the row.
#[allow(clippy::too_many_arguments)]
fn place_beat(
    row: &mut Row,
    t: &Track,
    b: &Beat,
    mid: f32,
    end: f32,
    m: usize,
    vi: usize,
    k: usize,
) {
    let top = t.strings.len() as f32 - 1.0;
    for n in &b.notes {
        let text = note_text(n, t.drums);
        row.notes.push(NoteMark {
            x: mid,
            string: n.string,
            text,
            dim: n.tie || n.fx.ghost || vi > 0,
            voice: vi,
            measure: m,
            beat: k,
        });
        let s = n.string as f32;
        if n.fx.hammer {
            row.lines.push(LineMark {
                x0: mid,
                s0: s,
                x1: end + 12.0,
                s1: s,
                kind: 0,
            });
        }
        match n.fx.slide {
            Slide::Shift | Slide::Legato => {
                row.lines.push(LineMark {
                    x0: mid + 7.0,
                    s0: s - 0.3,
                    x1: end + 4.0,
                    s1: s + 0.3,
                    kind: 1,
                });
                if n.fx.slide == Slide::Legato {
                    row.lines.push(LineMark {
                        x0: mid,
                        s0: s,
                        x1: end + 12.0,
                        s1: s,
                        kind: 0,
                    });
                }
            }
            Slide::InBelow => row.lines.push(LineMark {
                x0: mid - 18.0,
                s0: s - 0.35,
                x1: mid - 8.0,
                s1: s,
                kind: 1,
            }),
            Slide::InAbove => row.lines.push(LineMark {
                x0: mid - 18.0,
                s0: s + 0.35,
                x1: mid - 8.0,
                s1: s,
                kind: 1,
            }),
            Slide::OutDown => row.lines.push(LineMark {
                x0: mid + 8.0,
                s0: s,
                x1: mid + 20.0,
                s1: s - 0.35,
                kind: 1,
            }),
            Slide::OutUp => row.lines.push(LineMark {
                x0: mid + 8.0,
                s0: s,
                x1: mid + 20.0,
                s1: s + 0.35,
                kind: 1,
            }),
            Slide::None => {}
        }
        if let Some(bend) = &n.fx.bend {
            row.lines.push(LineMark {
                x0: mid + 6.0,
                s0: s,
                x1: mid + 16.0,
                s1: top + 1.2,
                kind: 2,
            });
            row.texts.push(TextMark {
                x: mid + 16.0,
                lane: 0,
                text: bend_label(bend.peak()),
                until: 0.0,
            });
        }
        if n.fx.vibrato {
            row.texts.push(TextMark {
                x: mid - 4.0,
                lane: 1,
                text: "~".into(),
                until: end - 2.0,
            });
        }
        if n.fx.palm_mute {
            row.texts.push(TextMark {
                x: mid - 6.0,
                lane: 2,
                text: "P.M.".into(),
                until: end,
            });
        }
        if n.fx.let_ring {
            row.texts.push(TextMark {
                x: mid - 6.0,
                lane: 2,
                text: "let ring".into(),
                until: end,
            });
        }
        if n.fx.harmonic == Harmonic::Pinch {
            row.texts.push(TextMark {
                x: mid - 4.0,
                lane: 1,
                text: "P.H.".into(),
                until: 0.0,
            });
        }
        if n.fx.harmonic == Harmonic::Artificial {
            row.texts.push(TextMark {
                x: mid - 4.0,
                lane: 1,
                text: "A.H.".into(),
                until: 0.0,
            });
        }
        if n.fx.harmonic == Harmonic::Tapped {
            row.texts.push(TextMark {
                x: mid - 4.0,
                lane: 1,
                text: "T.H.".into(),
                until: 0.0,
            });
        }
        if n.fx.accent || n.fx.heavy_accent {
            row.texts.push(TextMark {
                x: mid - 3.0,
                lane: 0,
                text: if n.fx.heavy_accent {
                    "^".into()
                } else {
                    ">".into()
                },
                until: 0.0,
            });
        }
        if n.fx.staccato {
            row.texts.push(TextMark {
                x: mid - 1.0,
                lane: 0,
                text: "·".into(),
                until: 0.0,
            });
        }
        if n.fx.tremolo.is_some() {
            row.texts.push(TextMark {
                x: mid - 4.0,
                lane: 1,
                text: "///".into(),
                until: 0.0,
            });
        }
        if let Some((f, _)) = n.fx.trill {
            row.texts.push(TextMark {
                x: mid - 4.0,
                lane: 1,
                text: format!("tr ({f})"),
                until: 0.0,
            });
        }
        if let Some(g) = n.fx.grace {
            row.notes.push(NoteMark {
                x: mid - 14.0,
                string: n.string,
                text: g.fret.to_string(),
                dim: true,
                voice: vi,
                measure: m,
                beat: k,
            });
        }
    }
    let mut beat_mark = |text: &str, lane: u8| {
        row.texts.push(TextMark {
            x: mid - 4.0,
            lane,
            text: text.into(),
            until: 0.0,
        });
    };
    match b.fx.stroke {
        Stroke::Down => beat_mark("↓", 1),
        Stroke::Up => beat_mark("↑", 1),
        Stroke::None => {}
    }
    match b.fx.pick {
        1 => beat_mark("⊓", 0),
        2 => beat_mark("V", 0),
        _ => {}
    }
    match b.fx.technique {
        Technique::Tap => beat_mark("T", 1),
        Technique::Slap => beat_mark("S", 1),
        Technique::Pop => beat_mark("P", 1),
        Technique::None => {}
    }
    if b.fx.fade_in {
        beat_mark("<", 1);
    }
    if let Some(tb) = &b.fx.tremolo_bar {
        beat_mark(
            &format!(
                "w/bar {}",
                bend_label(
                    tb.points
                        .iter()
                        .map(|p| p.1)
                        .min_by_key(|v| -v.abs())
                        .unwrap_or(0)
                )
            ),
            2,
        );
    }
    if let Some(c) = &b.fx.chord {
        beat_mark(c, 3);
    }
    if let Some(txt) = &b.text {
        beat_mark(txt, 3);
    }
}

/// Runs of the same stretching mark (P.M., let ring, vibrato) next to
/// each other become one.
fn merge_spans(row: &mut Row) {
    let mut out: Vec<TextMark> = Vec::new();
    row.texts.sort_by(|a, b| {
        (a.lane, &a.text)
            .cmp(&(b.lane, &b.text))
            .then(a.x.total_cmp(&b.x))
    });
    for t in row.texts.drain(..) {
        if t.until > 0.0 {
            if let Some(last) = out.last_mut() {
                if last.lane == t.lane
                    && last.text == t.text
                    && last.until > 0.0
                    && t.x - last.until < 30.0
                {
                    last.until = last.until.max(t.until);
                    continue;
                }
            }
        }
        if let Some(last) = out.last() {
            if last.lane == t.lane && last.text == t.text && (last.x - t.x).abs() < 1.0 {
                continue;
            }
        }
        out.push(t);
    }
    row.texts = out;
}

/// What a click at (`x`, `y`) lands on: (measure, voice, beat, string).
/// The beat nearest across the row; the string nearest down it when the
/// click is on the tab (else none: the cursor keeps its string). The
/// second voice only when `voice` is 1.
pub fn hit(l: &Layout, x: f32, y: f32, voice: usize) -> Option<(usize, usize, usize, Option<u8>)> {
    let row = l.rows.iter().find(|r| y >= r.y && y < r.y + r.height)?;
    let local = y - row.y;
    let st = &l.style;
    let tab_bottom = st.above + (l.strings as f32 - 1.0) * st.gap;
    let on_tab = st.tab && local >= st.above - st.gap && local <= tab_bottom + st.gap;
    let s = on_tab.then(|| {
        let s = ((tab_bottom - local) / st.gap).round();
        s.clamp(0.0, l.strings as f32 - 1.0) as u8
    });
    // The bar there (or the row's nearest), then the voice's beat in it: a
    // voice with nothing in this bar starts at its beginning.
    let off = |at: f32, w: f32| (at - x).max(x - at - w).max(0.0);
    let bar = row
        .bars
        .iter()
        .min_by(|a, b| off(a.x, a.w).total_cmp(&off(b.x, b.w)))?;
    let beats = row
        .beats
        .iter()
        .filter(|b| b.voice == voice && b.measure == bar.measure);
    let beat = beats
        .clone()
        .find(|b| x >= b.x && x < b.x + b.w)
        .or_else(|| beats.min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs())))
        .map_or(0, |b| b.beat);
    Some((bar.measure, voice, beat, s))
}

/// Where the cursor's beat is drawn: (row index, x, w), if it is laid out.
/// A beat past the end of the voice (about to be added) sits after the
/// bar's last.
pub fn find_beat(
    l: &Layout,
    measure: usize,
    voice: usize,
    beat: usize,
) -> Option<(usize, f32, f32)> {
    for (ri, r) in l.rows.iter().enumerate() {
        if let Some(b) = r
            .beats
            .iter()
            .find(|b| b.measure == measure && b.voice == voice && b.beat == beat)
        {
            return Some((ri, b.x, b.w));
        }
    }
    // The bar's last piece, where it was wrapped over rows.
    for (ri, r) in l.rows.iter().enumerate().rev() {
        if let Some(bar) = r.bars.iter().find(|b| b.measure == measure) {
            let last = r
                .beats
                .iter()
                .rfind(|b| b.measure == measure && b.voice == voice);
            return Some(match last {
                Some(b) => (ri, b.x + b.w, 20.0),
                None => (ri, bar.x + 10.0, 20.0),
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tablature::doc::{Duration, Note as DNote};

    #[test]
    fn lays_out_rows_and_hits() {
        let mut d = Document::new();
        for bar in d.tracks[0].bars.iter_mut().take(8) {
            bar.voices[0] = (0..8)
                .map(|i| Beat {
                    dur: Duration::new(8),
                    notes: vec![DNote::new((i % 6) as u8, i as u8)],
                    ..Default::default()
                })
                .collect();
        }
        let mut n = DNote::new(3, 5);
        n.fx.hammer = true;
        n.fx.palm_mute = true;
        d.tracks[0].bars[0].voices[0][0].notes = vec![n];
        let l = layout(&d, 0, 900.0, Style::default(), Some((1, 2)));
        assert!(l.rows.len() >= 2);
        assert_eq!(l.rows.iter().map(|r| r.bars.len()).sum::<usize>(), 8);
        assert!(l.rows[0].bars[1].selected);
        // Rows are filled to the width.
        let r = &l.rows[0];
        let end = r.bars.last().map(|b| b.x + b.w).unwrap();
        assert!((end - (900.0 - 8.0)).abs() < 20.0, "{end}");
        assert!(r.lines.iter().any(|x| x.kind == 0));
        assert!(r.texts.iter().any(|t| t.text == "P.M."));
        let b = &r.beats[3];
        let y = r.y + l.style.above + 2.0 * l.style.gap;
        assert_eq!(hit(&l, b.x + 2.0, y, 0), Some((0, 0, 3, Some(3))));
        assert_eq!(find_beat(&l, 0, 0, 3).map(|f| f.0), Some(0));
        assert_eq!(bend_label(100), "full");
        assert_eq!(bend_label(50), "½");
        assert_eq!(bend_label(150), "1½");
    }

    #[test]
    fn a_long_first_bar_wraps_too() {
        let mut d = Document::new();
        d.tracks[0].bars[0].voices[0] = (0..64)
            .map(|i| Beat {
                dur: Duration::new(64),
                notes: vec![DNote::new((i % 6) as u8, 12)],
                ..Default::default()
            })
            .collect();
        let width = 500.0;
        let l = layout(&d, 0, width, Style::default(), None);
        assert!(l.rows.iter().all(|r| !r.bars.is_empty()));
        for r in &l.rows {
            let end = r.bars.last().map(|b| b.x + b.w).unwrap();
            assert!(end <= width, "{end}");
        }
        assert!(l.rows[1].bars[0].cont_in);
    }

    #[test]
    fn a_tap_stays_in_its_bar() {
        // Two voices, the second only in the second bar: a tap on another
        // bar goes to that bar's start in the second voice, not across.
        let mut d = Document::new();
        let beat = Beat {
            dur: Duration::new(4),
            notes: vec![DNote::new(0, 1)],
            ..Default::default()
        };
        d.tracks[0].bars[1].voices.resize(2, Vec::new());
        d.tracks[0].bars[1].voices[1] = vec![beat; 4];
        let l = layout(&d, 0, 1200.0, Style::default(), None);
        let r = &l.rows[0];
        let y = r.y + l.style.above;
        for b in &r.bars {
            let at = hit(&l, b.x + b.w * 0.6, y, 1).unwrap();
            assert_eq!((at.0, at.1), (b.measure, 1));
            assert_eq!(at.2 > 0, b.measure == 1);
        }
        // Beside the bars: the nearest one.
        assert_eq!(hit(&l, 0.0, y, 0).map(|h| h.0), Some(0));
    }

    #[test]
    fn wraps_a_bar_too_long_for_a_row() {
        let mut d = Document::new();
        // A shred bar: sixty-four 64ths, two voices' worth of fret numbers.
        d.tracks[0].bars[1].voices[0] = (0..64)
            .map(|i| Beat {
                dur: Duration::new(64),
                notes: vec![DNote::new((i % 6) as u8, 12 + (i % 10) as u8)],
                ..Default::default()
            })
            .collect();
        for staff in [false, true] {
            let style = Style {
                staff,
                ..Style::default()
            };
            let width = 500.0;
            let l = layout(&d, 0, width, style, None);
            let pieces: Vec<(usize, &BarBox)> = l
                .rows
                .iter()
                .enumerate()
                .flat_map(|(i, r)| r.bars.iter().map(move |b| (i, b)))
                .filter(|(_, b)| b.measure == 1)
                .collect();
            assert!(pieces.len() >= 2, "{}", pieces.len());
            // Wrapped from row to row, all of it on the screen.
            for (k, (ri, b)) in pieces.iter().enumerate() {
                assert_eq!(b.cont_in, k > 0);
                assert_eq!(b.cont_out, k + 1 < pieces.len());
                assert_eq!(b.number.is_empty(), k > 0);
                assert!(b.x + b.w <= width, "{} {}", b.x, b.w);
                if k > 0 {
                    assert_eq!(*ri, pieces[k - 1].0 + 1);
                }
            }
            // Every beat laid out once, in order.
            let beats: Vec<usize> = l
                .rows
                .iter()
                .flat_map(|r| r.beats.iter())
                .filter(|b| b.measure == 1 && b.voice == 0)
                .map(|b| b.beat)
                .collect();
            assert_eq!(beats, (0..64).collect::<Vec<_>>());
            let last = pieces.last().unwrap().0;
            assert_eq!(find_beat(&l, 1, 0, 63).map(|f| f.0), Some(last));
            assert_eq!(find_beat(&l, 1, 0, 64).map(|f| f.0), Some(last));
            // No bar line where it wraps.
            let p = crate::paint::paint(&l);
            let first = &p[pieces[0].0];
            let end = pieces[0].1.x + pieces[0].1.w;
            assert!(!first
                .segs
                .iter()
                .any(|g| (g.x0 - end).abs() < 0.5 && (g.x1 - end).abs() < 0.5));
        }
    }
}
