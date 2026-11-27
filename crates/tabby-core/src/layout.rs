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
}

/// The sizes a layout was made with, for drawing it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StyleOut {
    pub gap: f32,
    pub above: f32,
    pub below: f32,
    pub label: f32,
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

/// Lays out `track` across `width`.
pub fn layout(
    doc: &Document,
    track: usize,
    width: f32,
    style: Style,
    selection: Option<(usize, usize)>,
) -> Layout {
    let t = &doc.tracks[track];
    let n = t.strings.len().max(1);
    let staff_h = (n as f32 - 1.0) * style.gap;
    let row_h = style.above + staff_h + style.below;
    let out_style = StyleOut {
        gap: style.gap,
        above: style.above,
        below: style.below,
        label: style.label,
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
                (weight(b) * style.unit).max(widest * style.digit + 10.0)
            })
            .collect();
        let tail = if head.repeat_close > 0 { 12.0 } else { 4.0 };
        naturals.push(Natural {
            head: h,
            beats,
            tail,
        });
    }

    // Bars into rows.
    let avail = (width - style.label - 8.0).max(120.0);
    let mut rows_of: Vec<Vec<usize>> = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    let mut used = 0.0;
    for (m, nat) in naturals.iter().enumerate() {
        let w = nat.head + nat.beats.iter().sum::<f32>() + nat.tail;
        if !cur.is_empty() && used + w > avail {
            rows_of.push(std::mem::take(&mut cur));
            used = 0.0;
        }
        cur.push(m);
        used += w;
    }
    if !cur.is_empty() {
        rows_of.push(cur);
    }

    let mut rows = Vec::new();
    let mut sig_shown = None;
    for (ri, ms) in rows_of.iter().enumerate() {
        let natural: f32 = ms
            .iter()
            .map(|&m| naturals[m].head + naturals[m].beats.iter().sum::<f32>() + naturals[m].tail)
            .sum();
        let fixed: f32 = ms
            .iter()
            .map(|&m| naturals[m].head + naturals[m].tail)
            .sum();
        let flex = natural - fixed;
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
        let mut x = style.label;
        for &m in ms {
            let head = &doc.measures[m];
            let nat = &naturals[m];
            let bar_x = x;
            let sig = if sig_shown != Some(head.sig) {
                format!("{}/{}", head.sig.0, head.sig.1)
            } else {
                String::new()
            };
            sig_shown = Some(head.sig);
            let tempo = match (m, head.tempo) {
                (0, _) => format!("♩ = {}", doc.tempo.round()),
                (_, Some(b)) => format!("♩ = {}", b.round()),
                _ => String::new(),
            };
            let ending = if head.endings != 0 {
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
            let mut bx = x + nat.head;
            // Beat positions of the first voice, and tick → x for others.
            let mut starts: Vec<(u32, f32, f32)> = Vec::new();
            let mut tick = 0u32;
            for (k, b) in bar.voice(0).iter().enumerate() {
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
                        let t1 = starts.get(i + 1).map_or(len.max(t0 + 1), |s| s.0);
                        x0 + w * (tk - t0) as f32 / (t1 - t0).max(1) as f32
                    }
                    None => bar_x + nat.head,
                }
            };
            for (vi, voice) in bar.voices.iter().enumerate() {
                let mut tick = 0u32;
                for (k, b) in voice.iter().enumerate() {
                    let (x0, w) = if vi == 0 {
                        (starts[k].1, starts[k].2)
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
                    if vi == 0 {
                        // Rhythm below the staff.
                        let next = voice.get(k + 1);
                        let flags = match b.dur.base {
                            8 => 1,
                            16 => 2,
                            32 => 3,
                            64 => 4,
                            _ => 0,
                        };
                        let beat_len = if tablature::meter::compound(head.sig) {
                            tablature::doc::PPQ * 3 / 2
                        } else {
                            tablature::doc::PPQ * 4 / head.sig.1.max(1) as u32
                        };
                        let same_beat = |t0: u32, t1: u32| t0 / beat_len == t1 / beat_len;
                        let beam = flags > 0
                            && !b.is_rest()
                            && next.is_some_and(|nb| {
                                !nb.is_rest()
                                    && nb.dur.base >= 8
                                    && same_beat(tick, tick + b.dur.ticks())
                            });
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
                        row.rhythm.push(RhythmMark {
                            x: mid,
                            flags,
                            stem: b.dur.base >= 2,
                            half: b.dur.base == 2,
                            dots: b.dur.dots,
                            beam,
                            next_x: if beam { mid + w } else { mid },
                            tuplet: if first_tuplet {
                                b.dur.tuplet.0.to_string()
                            } else {
                                String::new()
                            },
                            rest: b.is_rest(),
                        });
                    }
                    tick += b.dur.ticks();
                }
            }
            if let Some(mk) = &head.marker {
                row.texts.push(TextMark {
                    x: bar_x + 4.0,
                    lane: 3,
                    text: mk.clone(),
                    until: 0.0,
                });
            }
            let w = end_x + nat.tail - bar_x;
            row.bars.push(BarBox {
                x: bar_x,
                w,
                measure: m,
                number: (m + 1).to_string(),
                sig,
                repeat_open: head.repeat_open,
                repeat_close: if head.repeat_close > 0 {
                    format!("x{}", head.repeat_close as u32 + 1)
                } else {
                    String::new()
                },
                ending,
                marker: head.marker.clone().unwrap_or_default(),
                tempo,
                overfull,
                selected: selection.is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&m)),
            });
            x = bar_x + w;
        }
        merge_spans(&mut row);
        rows.push(row);
    }
    let height = rows.len() as f32 * row_h;
    Layout {
        rows,
        width,
        height,
        strings: n,
        string_names: names,
        style: out_style,
    }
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
/// The beat nearest across the row, the string nearest down it; the
/// second voice only when `voice` is 1.
pub fn hit(l: &Layout, x: f32, y: f32, voice: usize) -> Option<(usize, usize, usize, u8)> {
    let row = l.rows.iter().find(|r| y >= r.y && y < r.y + r.height)?;
    let local = y - row.y;
    let s =
        ((l.style.above + (l.strings as f32 - 1.0) * l.style.gap - local) / l.style.gap).round();
    let s = s.clamp(0.0, l.strings as f32 - 1.0) as u8;
    let beats = row.beats.iter().filter(|b| b.voice == voice);
    let b = beats
        .clone()
        .find(|b| x >= b.x && x < b.x + b.w)
        .or_else(|| beats.min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs())))?;
    Some((b.measure, b.voice, b.beat, s))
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
    for (ri, r) in l.rows.iter().enumerate() {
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
        for m in 0..8 {
            d.tracks[0].bars[m].voices[0] = (0..8)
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
        assert_eq!(hit(&l, b.x + 2.0, y, 0), Some((0, 0, 3, 3)));
        assert_eq!(find_beat(&l, 0, 0, 3).map(|f| f.0), Some(0));
        assert_eq!(bend_label(100), "full");
        assert_eq!(bend_label(50), "½");
        assert_eq!(bend_label(150), "1½");
    }
}
