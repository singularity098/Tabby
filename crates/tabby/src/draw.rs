//! The tab's layout ([`tabby_core::layout`]) as what the Slint rows draw:
//! fret numbers and marks placed, and the staff, curves and rhythm
//! ([`tabby_core::paint`]) as SVG path data in each row's own pixels.

use slint::{ModelRc, SharedString, VecModel};
use tabby_core::layout::{Layout, Row};
use tabby_core::paint::{self, Layer, TextKind};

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
    let p = paint::paint_row_of(l, r);
    let tuplets: Vec<MarkItem> = p
        .labels
        .iter()
        .filter(|t| t.kind == TextKind::Tuplet)
        .map(|t| MarkItem {
            x: t.x + 3.0,
            y: t.y,
            text: SharedString::from(t.text.as_str()),
            until: 0.0,
        })
        .collect();
    let staff = paint::svg(&p.segs, Layer::Staff);
    let heavy = paint::svg(&p.segs, Layer::Heavy);
    let curves = paint::svg(&p.segs, Layer::Curve);
    let rhythm = paint::svg(&p.segs, Layer::Rhythm);
    let dots = paint::svg_dots(&p.dots);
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
