//! The tab's layout ([`tabby_core::layout`]) as what the Slint rows draw:
//! fret numbers and marks placed, and the staff, curves and rhythm as SVG
//! path data in each row's own pixels.

use std::fmt::Write;

use slint::{ModelRc, SharedString, VecModel};
use tabby_core::layout::{Layout, Row};

use crate::{BarItem, MarkItem, NoteItem, RestItem, RowItem};

fn y_of(l: &Layout, s: f32) -> f32 {
    l.style.above + (l.strings as f32 - 1.0 - s) * l.style.gap
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// The lane above the staff a mark sits in.
fn lane_y(l: &Layout, lane: u8) -> f32 {
    l.style.above - 30.0 - lane as f32 * 12.5
}

pub fn rows(l: &Layout) -> Vec<RowItem> {
    l.rows.iter().map(|r| row(l, r)).collect()
}

fn row(l: &Layout, r: &Row) -> RowItem {
    let top = y_of(l, l.strings as f32 - 1.0);
    let bottom = y_of(l, 0.0);
    let end = r.bars.last().map_or(l.style.label, |b| b.x + b.w);

    // The strings and the bar lines.
    let mut staff = String::new();
    for s in 0..l.strings {
        let y = y_of(l, s as f32);
        let _ = write!(
            staff,
            "M {:.1} {:.1} L {:.1} {:.1} ",
            l.style.label, y, end, y
        );
    }
    let mut heavy = String::new();
    let mut dots = String::new();
    let mid = (top + bottom) / 2.0;
    let dot = |d: &mut String, x: f32| {
        for y in [mid - l.style.gap * 0.5, mid + l.style.gap * 0.5] {
            let _ = write!(
                d,
                "M {:.1} {:.1} A 1.8 1.8 0 1 0 {:.1} {:.1} A 1.8 1.8 0 1 0 {:.1} {:.1} Z ",
                x - 1.8,
                y,
                x + 1.8,
                y,
                x - 1.8,
                y
            );
        }
    };
    for b in &r.bars {
        let _ = write!(staff, "M {:.1} {:.1} L {:.1} {:.1} ", b.x, top, b.x, bottom);
        if b.repeat_open {
            let _ = write!(
                heavy,
                "M {:.1} {:.1} L {:.1} {:.1} ",
                b.x + 2.0,
                top,
                b.x + 2.0,
                bottom
            );
            dot(&mut dots, b.x + 8.0);
        }
        if !b.repeat_close.is_empty() {
            let x = b.x + b.w;
            let _ = write!(
                heavy,
                "M {:.1} {:.1} L {:.1} {:.1} ",
                x - 2.0,
                top,
                x - 2.0,
                bottom
            );
            dot(&mut dots, x - 8.0);
        }
    }
    let _ = write!(staff, "M {:.1} {:.1} L {:.1} {:.1} ", end, top, end, bottom);

    // Slurs, slides and bends.
    let mut curves = String::new();
    for ln in &r.lines {
        let y0 = y_of(l, ln.s0);
        let y1 = y_of(l, ln.s1);
        match ln.kind {
            0 => {
                let (x0, x1) = (ln.x0 + 4.0, ln.x1 - 4.0);
                let y = y0 - 9.0;
                let _ = write!(
                    curves,
                    "M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} ",
                    x0,
                    y,
                    (x0 + x1) / 2.0,
                    y - 8.0,
                    x1,
                    y
                );
            }
            1 => {
                let _ = write!(curves, "M {:.1} {:.1} L {:.1} {:.1} ", ln.x0, y0, ln.x1, y1);
            }
            2 => {
                let ty = y1.max(top - 26.0);
                let _ = write!(
                    curves,
                    "M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} M {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} ",
                    ln.x0,
                    y0,
                    ln.x1,
                    y0,
                    ln.x1,
                    ty,
                    ln.x1 - 3.0,
                    ty + 5.0,
                    ln.x1,
                    ty,
                    ln.x1 + 3.0,
                    ty + 5.0
                );
            }
            _ => {}
        }
    }

    // The rhythm: stems, flags and beams below the staff.
    let mut rhythm = String::new();
    let stem_top = bottom + 9.0;
    let mut tuplets = Vec::new();
    for m in &r.rhythm {
        if !m.tuplet.is_empty() {
            tuplets.push(MarkItem {
                x: m.x,
                y: bottom + 30.0,
                text: SharedString::from(m.tuplet.as_str()),
                until: 0.0,
            });
        }
        if m.rest {
            // A small rest mark.
            let y = stem_top + 6.0;
            match m.flags {
                0 => {
                    let _ = write!(
                        rhythm,
                        "M {:.1} {:.1} L {:.1} {:.1} ",
                        m.x - 4.0,
                        y,
                        m.x + 4.0,
                        y
                    );
                }
                _ => {
                    let _ = write!(
                        rhythm,
                        "M {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} ",
                        m.x - 2.0,
                        y - 4.0,
                        m.x + 2.0,
                        y,
                        m.x - 2.0,
                        y + 6.0
                    );
                }
            }
            continue;
        }
        if !m.stem {
            continue;
        }
        let len = if m.half { 10.0 } else { 18.0 };
        let y1 = stem_top + len;
        let _ = write!(
            rhythm,
            "M {:.1} {:.1} L {:.1} {:.1} ",
            m.x, stem_top, m.x, y1
        );
        for k in 0..m.flags {
            let y = y1 - k as f32 * 4.0;
            if m.beam {
                let _ = write!(rhythm, "M {:.1} {:.1} L {:.1} {:.1} ", m.x, y, m.next_x, y);
            } else {
                let _ = write!(
                    rhythm,
                    "M {:.1} {:.1} L {:.1} {:.1} ",
                    m.x,
                    y,
                    m.x + 6.0,
                    y - 4.0
                );
            }
        }
        for d in 0..m.dots {
            let x = m.x + 4.0 + d as f32 * 4.0;
            let _ = write!(
                dots,
                "M {:.1} {:.1} A 1.3 1.3 0 1 0 {:.1} {:.1} A 1.3 1.3 0 1 0 {:.1} {:.1} Z ",
                x - 1.3,
                y1,
                x + 1.3,
                y1,
                x - 1.3,
                y1
            );
        }
    }

    let bars = r
        .bars
        .iter()
        .map(|b| BarItem {
            x: b.x,
            w: b.w,
            number: b.number.as_str().into(),
            sig: b.sig.as_str().into(),
            repeat_open: b.repeat_open,
            repeat_close: b.repeat_close.as_str().into(),
            ending: b.ending.as_str().into(),
            marker: b.marker.as_str().into(),
            tempo: b.tempo.as_str().into(),
            overfull: b.overfull,
            selected: b.selected,
        })
        .collect();
    let notes = r
        .notes
        .iter()
        .map(|n| NoteItem {
            x: n.x,
            y: y_of(l, n.string as f32),
            text: n.text.as_str().into(),
            dim: n.dim,
            second: n.voice > 0,
        })
        .collect();
    let marks = r
        .texts
        .iter()
        .map(|t| MarkItem {
            x: t.x,
            y: lane_y(l, t.lane),
            text: t.text.as_str().into(),
            until: t.until,
        })
        .collect();
    RowItem {
        y: r.y,
        height: r.height,
        bars: model(bars),
        notes: model(notes),
        marks: model(marks),
        rests: model(Vec::<RestItem>::new()),
        tuplets: model(tuplets),
        staff: staff.into(),
        curves: curves.into(),
        rhythm: rhythm.into(),
        heavy: heavy.into(),
        dots: dots.into(),
    }
}
