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
}

/// A straight line, or a quadratic curve through (cx, cy).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub layer: Layer,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub curve: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub r: f32,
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
    /// The staff's top and bottom strings.
    pub staff_top: f32,
    pub staff_bottom: f32,
}

/// Where string `s` (0 the lowest) is drawn down a row.
pub fn string_y(l: &Layout, s: f32) -> f32 {
    l.style.above + (l.strings as f32 - 1.0 - s) * l.style.gap
}

/// The lane above the staff a mark sits in (its text's top).
fn lane_y(l: &Layout, lane: u8) -> f32 {
    l.style.above - 30.0 - lane as f32 * 12.5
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
    }
}

/// One row of [`paint`].
pub fn paint_row_of(l: &Layout, r: &Row) -> PaintedRow {
    let top = string_y(l, l.strings as f32 - 1.0);
    let bottom = string_y(l, 0.0);
    let end = r.bars.last().map_or(l.style.label, |b| b.x + b.w);
    let mut p = PaintedRow {
        y: r.y,
        height: r.height,
        staff_top: top,
        staff_bottom: bottom,
        ..Default::default()
    };

    for (s, name) in l.string_names.iter().enumerate() {
        let y = string_y(l, s as f32);
        p.segs.push(line(Layer::Staff, l.style.label, y, end, y));
        if !name.is_empty() {
            p.labels.push(Label {
                kind: TextKind::StringName,
                x: 4.0,
                y: y - 7.0,
                text: name.clone(),
                until: 0.0,
            });
        }
    }
    let mid = (top + bottom) / 2.0;
    let repeat_dots = |p: &mut PaintedRow, x: f32| {
        for y in [mid - l.style.gap * 0.5, mid + l.style.gap * 0.5] {
            p.dots.push(Dot { x, y, r: 1.8 });
        }
    };
    for b in &r.bars {
        p.segs.push(line(Layer::Staff, b.x, top, b.x, bottom));
        p.bars.push(BarArea {
            x: b.x,
            w: b.w,
            selected: b.selected,
            overfull: b.overfull,
        });
        if b.repeat_open {
            p.segs
                .push(line(Layer::Heavy, b.x + 2.0, top, b.x + 2.0, bottom));
            repeat_dots(&mut p, b.x + 8.0);
        }
        if !b.repeat_close.is_empty() {
            let x = b.x + b.w;
            p.segs
                .push(line(Layer::Heavy, x - 2.0, top, x - 2.0, bottom));
            repeat_dots(&mut p, x - 8.0);
            p.labels.push(Label {
                kind: TextKind::RepeatCount,
                x: x - 18.0,
                y: top - 24.0,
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
            y: top - 22.0,
            text: b.number.clone(),
            until: 0.0,
        });
        if !b.sig.is_empty() {
            p.labels.push(Label {
                kind: TextKind::Signature,
                x: b.x + if b.repeat_open { 14.0 } else { 4.0 },
                y: top + 4.0,
                text: b.sig.clone(),
                until: 0.0,
            });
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
    p.segs.push(line(Layer::Staff, end, top, end, bottom));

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
                });
                p.segs
                    .push(line(Layer::Curve, ln.x1 - 3.0, ty + 5.0, ln.x1, ty));
                p.segs
                    .push(line(Layer::Curve, ln.x1, ty, ln.x1 + 3.0, ty + 5.0));
            }
            _ => {}
        }
    }

    let stem_top = bottom + 9.0;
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
            let y = stem_top + 6.0;
            if m.flags == 0 {
                p.segs.push(line(Layer::Rhythm, m.x - 4.0, y, m.x + 4.0, y));
            } else {
                p.segs
                    .push(line(Layer::Rhythm, m.x - 2.0, y - 4.0, m.x + 2.0, y));
                p.segs
                    .push(line(Layer::Rhythm, m.x + 2.0, y, m.x - 2.0, y + 6.0));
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
                p.segs.push(line(Layer::Rhythm, m.x, y, m.next_x, y));
            } else {
                p.segs.push(line(Layer::Rhythm, m.x, y, m.x + 6.0, y - 4.0));
            }
        }
        for d in 0..m.dots {
            p.dots.push(Dot {
                x: m.x + 4.0 + d as f32 * 4.0,
                y: y1,
                r: 1.3,
            });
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
    p
}

/// The segments of one layer as SVG path data.
pub fn svg(segs: &[Seg], layer: Layer) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for g in segs.iter().filter(|g| g.layer == layer) {
        match g.curve {
            None => {
                let _ = write!(s, "M {:.1} {:.1} L {:.1} {:.1} ", g.x0, g.y0, g.x1, g.y1);
            }
            Some((cx, cy)) => {
                let _ = write!(
                    s,
                    "M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} ",
                    g.x0, g.y0, cx, cy, g.x1, g.y1
                );
            }
        }
    }
    s
}

/// Dots as SVG path data (filled circles).
pub fn svg_dots(dots: &[Dot]) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for d in dots {
        let _ = write!(
            s,
            "M {:.1} {:.1} A {r:.1} {r:.1} 0 1 0 {:.1} {:.1} A {r:.1} {r:.1} 0 1 0 {:.1} {:.1} Z ",
            d.x - d.r,
            d.y,
            d.x + d.r,
            d.y,
            d.x - d.r,
            d.y,
            r = d.r
        );
    }
    s
}
