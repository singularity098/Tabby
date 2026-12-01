//! The tab's layout ([`crate::layout`]) as things to draw, in each row's
//! own pixels: line segments and curves (the staff, bar lines, slurs,
//! slides, bends, the rhythm), dots (repeat signs, dotted notes), and text
//! (fret numbers, marks, bar numbers...). Both interfaces draw these.

use crate::layout::{Layout, Row};

/// What a stroke is part of, for its colour and width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Strings and bar lines: faint, thin.
    Staff,
    /// Repeat bars: bold.
    Heavy,
    /// Slurs, slides, bend arrows: the theme's colour.
    Curve,
    /// Stems, flags, beams and rests below the staff.
    Rhythm,
    /// Standard notation: stems, flags, ledger lines, accidentals.
    Ink,
    /// Beams and whole and half rests: thick.
    Beam,
    /// The clef.
    Clef,
    /// The thick strokes of sharps, naturals and rests.
    Accent,
}

impl Layer {
    /// Its number, for the Android app.
    pub fn index(self) -> u8 {
        self as u8
    }
}

/// A straight line, a quadratic curve through `curve`, or a cubic one
/// through `curve` and `curve2`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub layer: Layer,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub curve: Option<(f32, f32)>,
    pub curve2: Option<(f32, f32)>,
}

/// A filled dot, or an ellipse (note heads): `r` across, `ry` down;
/// hollow ones (half and whole notes) outlined.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub ry: f32,
    pub hollow: bool,
}

impl Dot {
    pub fn circle(x: f32, y: f32, r: f32) -> Dot {
        Dot {
            x,
            y,
            r,
            ry: r,
            hollow: false,
        }
    }
}

/// Kinds of text, for their colour and size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    Note,
    /// Tied, ghost, grace.
    DimNote,
    /// In the second voice.
    SecondNote,
    /// Above the staff (P.M., bend amounts...); may stretch with a line.
    Mark,
    BarNumber,
    /// Overfull bar's number.
    BadBarNumber,
    Signature,
    Tempo,
    Marker,
    Ending,
    RepeatCount,
    Tuplet,
    StringName,
    /// A time signature's number on the staff: centred on (x, y).
    StaffSig,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub kind: TextKind,
    /// Notes: the middle of the text, and its middle down; the rest: where
    /// the text starts, and its top.
    pub x: f32,
    pub y: f32,
    pub text: String,
    /// A mark's line stretches to here, else 0.
    pub until: f32,
}

/// A bar's box, for highlights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarArea {
    pub x: f32,
    pub w: f32,
    pub selected: bool,
    pub overfull: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaintedRow {
    pub y: f32,
    pub height: f32,
    pub segs: Vec<Seg>,
    pub dots: Vec<Dot>,
    pub labels: Vec<Label>,
    pub bars: Vec<BarArea>,
    /// The top and bottom of the staves shown (the tab's strings, the
    /// staff's lines), for highlights and the cursor.
    pub staff_top: f32,
    pub staff_bottom: f32,
}

/// Where string `s` (0 the lowest) is drawn down a row.
pub fn string_y(l: &Layout, s: f32) -> f32 {
    l.style.above + (l.strings as f32 - 1.0 - s) * l.style.gap
}

/// The lane above the staff a mark sits in (its text's top).
pub fn lane_y(l: &Layout, lane: u8) -> f32 {
    l.style.lanes - lane as f32 * crate::layout::LANE
}

pub fn paint(l: &Layout) -> Vec<PaintedRow> {
    l.rows.iter().map(|r| paint_row_of(l, r)).collect()
}

fn line(layer: Layer, x0: f32, y0: f32, x1: f32, y1: f32) -> Seg {
    Seg {
        layer,
        x0,
        y0,
        x1,
        y1,
        curve: None,
        curve2: None,
    }
}

/// Half the width a time signature's numerals take ("12/8": the wider
/// number), drawn as on the staff (`sp` * 2.3 high), with a little room.
fn sig_half_width(sig: &str, sp: f32) -> f32 {
    let digits = sig.split('/').map(|s| s.chars().count()).max().unwrap_or(1) as f32;
    digits * sp * 2.3 * 0.31 + 3.0
}

/// One row of [`paint`].
pub fn paint_row_of(l: &Layout, r: &Row) -> PaintedRow {
    let st = &l.style;
    let top = string_y(l, l.strings as f32 - 1.0);
    let bottom = string_y(l, 0.0);
    let end = r.bars.last().map_or(st.label, |b| b.x + b.w);
    let mut p = PaintedRow {
        y: r.y,
        height: r.height,
        staff_top: st.top,
        staff_bottom: st.bottom,
        ..Default::default()
    };
    // The staves bar lines and repeat signs cross: (top, bottom, between
    // a repeat's dots).
    let mut spans: Vec<(f32, f32, f32)> = Vec::new();
    if st.staff {
        spans.push((st.staff_top, st.staff_top + 4.0 * st.sp, st.sp));
    }
    if st.tab {
        spans.push((top, bottom, st.gap));
        // The strings break for a time signature's numerals, as for a
        // note's fret number, so they stand clear.
        let mut breaks: Vec<(f32, f32)> = r
            .bars
            .iter()
            .filter(|b| !b.sig.is_empty())
            .map(|b| {
                let half = sig_half_width(&b.sig, st.sp);
                (b.sig_x - half, b.sig_x + half)
            })
            .collect();
        breaks.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (s, name) in l.string_names.iter().enumerate() {
            let y = string_y(l, s as f32);
            let mut from = st.label;
            for &(a, b) in &breaks {
                if a > from {
                    p.segs.push(line(Layer::Staff, from, y, a, y));
                }
                from = from.max(b);
            }
            if end > from {
                p.segs.push(line(Layer::Staff, from, y, end, y));
            }
            if !name.is_empty() {
                p.labels.push(Label {
                    kind: TextKind::StringName,
                    x: st.left + 4.0,
                    y: y - 7.0,
                    text: name.clone(),
                    until: 0.0,
                });
            }
        }
    }
    let repeat_dots = |p: &mut PaintedRow, x: f32| {
        for &(t, b, g) in &spans {
            let mid = (t + b) / 2.0;
            for y in [mid - g * 0.5, mid + g * 0.5] {
                p.dots.push(Dot::circle(x, y, 1.8));
            }
        }
    };
    let across = |p: &mut PaintedRow, layer: Layer, x: f32| {
        for &(t, b, _) in &spans {
            p.segs.push(line(layer, x, t, x, b));
        }
    };
    for b in &r.bars {
        // A bar wrapped from the row before has no line at its start.
        if !b.cont_in {
            across(&mut p, Layer::Staff, b.x);
        }
        p.bars.push(BarArea {
            x: b.x,
            w: b.w,
            selected: b.selected,
            overfull: b.overfull,
        });
        if b.repeat_open {
            across(&mut p, Layer::Heavy, b.x + 2.0);
            repeat_dots(&mut p, b.x + 8.0);
        }
        if !b.repeat_close.is_empty() {
            let x = b.x + b.w;
            across(&mut p, Layer::Heavy, x - 2.0);
            repeat_dots(&mut p, x - 8.0);
            p.labels.push(Label {
                kind: TextKind::RepeatCount,
                x: x - 18.0,
                y: st.top - 24.0,
                text: b.repeat_close.clone(),
                until: 0.0,
            });
        }
        p.labels.push(Label {
            kind: if b.overfull {
                TextKind::BadBarNumber
            } else {
                TextKind::BarNumber
            },
            x: b.x + 3.0,
            y: st.top - 22.0,
            text: b.number.clone(),
            until: 0.0,
        });
        // The time signature on the tab: its numerals stacked across the
        // middle, as on the staff (and in its column).
        if st.tab {
            if let Some((n, d)) = b.sig.split_once('/') {
                let mid = (top + bottom) / 2.0;
                let off = ((bottom - top) * 0.22).max(st.sp * 0.9);
                for (text, y) in [(n, mid - off), (d, mid + off)] {
                    p.labels.push(Label {
                        kind: TextKind::StaffSig,
                        x: b.sig_x,
                        y,
                        text: text.to_string(),
                        until: 0.0,
                    });
                }
            }
        }
        if !b.tempo.is_empty() {
            p.labels.push(Label {
                kind: TextKind::Tempo,
                x: b.x + 2.0,
                y: 2.0,
                text: b.tempo.clone(),
                until: 0.0,
            });
        }
        if !b.marker.is_empty() {
            let x = b.x + if b.tempo.is_empty() { 2.0 } else { 70.0 };
            p.labels.push(Label {
                kind: TextKind::Marker,
                x,
                y: 1.0,
                text: b.marker.clone(),
                until: 0.0,
            });
        }
        if !b.ending.is_empty() {
            let y = 18.0;
            p.segs.push(line(Layer::Staff, b.x, y, b.x + b.w - 4.0, y));
            p.segs.push(line(Layer::Staff, b.x, y, b.x, y + 12.0));
            p.labels.push(Label {
                kind: TextKind::Ending,
                x: b.x + 4.0,
                y: y + 1.0,
                text: b.ending.clone(),
                until: 0.0,
            });
        }
    }
    // Nor one wrapped onto the next at its end.
    if !r.bars.last().is_some_and(|b| b.cont_out) {
        across(&mut p, Layer::Staff, end);
    }

    if st.tab {
        tab_lines(l, r, &mut p, top);
        if !st.staff {
            rhythm(r, &mut p, bottom);
        }
    }

    for t in &r.texts {
        p.labels.push(Label {
            kind: TextKind::Mark,
            x: t.x,
            y: lane_y(l, t.lane),
            text: t.text.clone(),
            until: t.until,
        });
    }
    if st.tab {
        for n in &r.notes {
            p.labels.push(Label {
                kind: if n.voice > 0 {
                    TextKind::SecondNote
                } else if n.dim {
                    TextKind::DimNote
                } else {
                    TextKind::Note
                },
                x: n.x,
                y: string_y(l, n.string as f32),
                text: n.text.clone(),
                until: 0.0,
            });
        }
    }
    p.segs.extend_from_slice(&r.ink.segs);
    p.dots.extend_from_slice(&r.ink.dots);
    p.labels.extend(r.ink.labels.iter().cloned());
    p
}

/// Slurs, slides and bends on the tab.
fn tab_lines(l: &Layout, r: &Row, p: &mut PaintedRow, top: f32) {
    for ln in &r.lines {
        let y0 = string_y(l, ln.s0);
        let y1 = string_y(l, ln.s1);
        match ln.kind {
            0 => {
                let (x0, x1) = (ln.x0 + 4.0, ln.x1 - 4.0);
                let y = y0 - 9.0;
                p.segs.push(Seg {
                    layer: Layer::Curve,
                    x0,
                    y0: y,
                    x1,
                    y1: y,
                    curve: Some(((x0 + x1) / 2.0, y - 8.0)),
                    curve2: None,
                });
            }
            1 => p.segs.push(line(Layer::Curve, ln.x0, y0, ln.x1, y1)),
            2 => {
                let ty = y1.max(top - 26.0);
                p.segs.push(Seg {
                    layer: Layer::Curve,
                    x0: ln.x0,
                    y0,
                    x1: ln.x1,
                    y1: ty,
                    curve: Some((ln.x1, y0)),
                    curve2: None,
                });
                p.segs
                    .push(line(Layer::Curve, ln.x1 - 3.0, ty + 5.0, ln.x1, ty));
                p.segs
                    .push(line(Layer::Curve, ln.x1, ty, ln.x1 + 3.0, ty + 5.0));
            }
            _ => {}
        }
    }
}

/// The note values below the tab (when no staff shows them): stems
/// down from under the strings, beamed or flagged, and rests drawn as on
/// a staff.
fn rhythm(r: &Row, p: &mut PaintedRow, bottom: f32) {
    let stem_top = bottom + 9.0;
    let curve = |x0: f32, y0: f32, cx: f32, cy: f32, x1: f32, y1: f32| Seg {
        layer: Layer::Rhythm,
        x0,
        y0,
        x1,
        y1,
        curve: Some((cx, cy)),
        curve2: None,
    };
    // A beam: a thick line (three strokes close together).
    let beam = |p: &mut PaintedRow, x0: f32, x1: f32, y: f32| {
        for d in [0.0, 0.9, 1.8] {
            p.segs.push(line(Layer::Rhythm, x0, y - d, x1, y - d));
        }
    };
    for m in &r.rhythm {
        if !m.tuplet.is_empty() {
            p.labels.push(Label {
                kind: TextKind::Tuplet,
                x: m.x - 3.0,
                y: bottom + 30.0,
                text: m.tuplet.clone(),
                until: 0.0,
            });
        }
        if m.rest {
            let (x, c) = (m.x, stem_top + 9.0);
            if !m.stem {
                // A whole rest hangs, a block.
                beam(p, x - 4.0, x + 4.0, c - 2.0);
            } else if m.half {
                // A half rest sits, a block.
                beam(p, x - 4.0, x + 4.0, c + 1.0);
            } else if m.flags == 0 {
                // A quarter rest: a zigzag with a hook.
                let pts = [
                    (x - 2.0, c - 7.5),
                    (x + 2.0, c - 3.0),
                    (x - 1.5, c),
                    (x + 2.0, c + 3.5),
                ];
                for w in pts.windows(2) {
                    p.segs
                        .push(line(Layer::Rhythm, w[0].0, w[0].1, w[1].0, w[1].1));
                }
                p.segs
                    .push(curve(x + 2.0, c + 3.5, x - 4.5, c + 2.0, x, c + 7.5));
            } else {
                // Eighth and shorter: a slanting stem with a flag and dot
                // for each.
                let top = c - 5.0;
                let foot = c + 4.0 + (m.flags as f32 - 1.0) * 3.0;
                p.segs
                    .push(line(Layer::Rhythm, x + 2.5, top, x - 1.0, foot));
                for k in 0..m.flags {
                    let y = top + k as f32 * 3.6;
                    let sx = x + 2.5 - 3.5 * (y - top) / (foot - top);
                    p.segs
                        .push(curve(sx - 5.0, y + 0.8, sx - 2.5, y + 2.2, sx, y));
                    p.dots.push(Dot::circle(sx - 5.0, y, 1.4));
                }
            }
            continue;
        }
        if !m.stem {
            continue;
        }
        let y1 = stem_top + if m.half { 10.0 } else { 18.0 };
        p.segs.push(line(Layer::Rhythm, m.x, stem_top, m.x, y1));
        for k in 0..m.flags {
            let y = y1 - k as f32 * 4.0;
            if m.beam {
                beam(p, m.x, m.next_x, y);
            } else if !m.beamed_in {
                // A flag sweeping up from the stem's end.
                p.segs
                    .push(curve(m.x, y, m.x + 7.0, y - 2.0, m.x + 5.0, y - 9.0));
            }
        }
        for d in 0..m.dots {
            p.dots
                .push(Dot::circle(m.x + 4.0 + d as f32 * 4.0, y1, 1.3));
        }
    }
}

/// Everything in a painted row scaled by `s` (zoom).
pub fn scale(p: &mut PaintedRow, s: f32) {
    if (s - 1.0).abs() < 1e-4 {
        return;
    }
    let f = |v: &mut f32| *v *= s;
    f(&mut p.y);
    f(&mut p.height);
    f(&mut p.staff_top);
    f(&mut p.staff_bottom);
    for g in &mut p.segs {
        for v in [&mut g.x0, &mut g.y0, &mut g.x1, &mut g.y1] {
            f(v);
        }
        if let Some(c) = &mut g.curve {
            f(&mut c.0);
            f(&mut c.1);
        }
        if let Some(c) = &mut g.curve2 {
            f(&mut c.0);
            f(&mut c.1);
        }
    }
    for d in &mut p.dots {
        for v in [&mut d.x, &mut d.y, &mut d.r, &mut d.ry] {
            f(v);
        }
    }
    for t in &mut p.labels {
        f(&mut t.x);
        f(&mut t.y);
        if t.until > 0.0 {
            f(&mut t.until);
        }
    }
    for b in &mut p.bars {
        f(&mut b.x);
        f(&mut b.w);
    }
}

/// The segments of one layer as SVG path data.
pub fn svg(segs: &[Seg], layer: Layer) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for g in segs.iter().filter(|g| g.layer == layer) {
        match (g.curve, g.curve2) {
            (Some((cx, cy)), Some((dx, dy))) => {
                let _ = write!(
                    s,
                    "M {:.1} {:.1} C {:.1} {:.1} {:.1} {:.1} {:.1} {:.1} ",
                    g.x0, g.y0, cx, cy, dx, dy, g.x1, g.y1
                );
            }
            (Some((cx, cy)), None) => {
                let _ = write!(
                    s,
                    "M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} ",
                    g.x0, g.y0, cx, cy, g.x1, g.y1
                );
            }
            _ => {
                let _ = write!(s, "M {:.1} {:.1} L {:.1} {:.1} ", g.x0, g.y0, g.x1, g.y1);
            }
        }
    }
    s
}

/// Dots as SVG path data: the filled ones (`hollow` false) or the
/// outlined ones.
pub fn svg_dots(dots: &[Dot], hollow: bool) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for d in dots.iter().filter(|d| d.hollow == hollow) {
        let _ = write!(
            s,
            "M {:.2} {:.2} A {rx:.2} {ry:.2} 0 1 0 {:.2} {:.2} A {rx:.2} {ry:.2} 0 1 0 {:.2} {:.2} Z ",
            d.x - d.r,
            d.y,
            d.x + d.r,
            d.y,
            d.x - d.r,
            d.y,
            rx = d.r,
            ry = d.ry
        );
    }
    s
}
