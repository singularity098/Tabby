//! The tab's layout ([`tabby_core::layout`]) as what the Slint rows draw:
//! fret numbers and marks placed, the staff, curves, rhythm and notation
//! ([`tabby_core::paint`]) as SVG path data in each row's own pixels, all
//! scaled by the zoom; on pages, the paper behind each row and the page's
//! own text (title, page numbers).

use slint::{ModelRc, SharedString, VecModel};
use tabby_core::layout::{Layout, Row};
use tabby_core::paint::{self, Layer, TextKind};
use tabby_core::NoteRef;

use crate::{BarItem, MarkItem, NoteItem, PageTextItem, PaperItem, RestItem, RowItem};

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// The rows, scaled by `s`.
pub fn rows(l: &Layout, s: f32, picked: &[NoteRef]) -> Vec<RowItem> {
    let n = l.rows.len();
    let total = l.height;
    let mut out = Vec::with_capacity(n);
    let mut from = 0.0;
    for (i, r) in l.rows.iter().enumerate() {
        // The item spans from the end of the row before to the end of
        // this one (the last, to the end of the sheet).
        let to = if i + 1 == n {
            total.max(r.y + r.height)
        } else {
            r.y + r.height
        };
        // Each item starts where the one before ended: the view places
        // it at `y - lead`, the title above the first row in its lead.
        let start = from;
        let mut item = row(l, r, s, picked);
        item.lead = (r.y - start) * s;
        item.height = (to - r.y) * s;
        {
            let papers: Vec<PaperItem> = l
                .pages
                .iter()
                .filter(|p| p.y < to && p.y + p.h > start)
                .map(|p| {
                    let a = p.y.max(start);
                    let b = (p.y + p.h).min(to);
                    PaperItem {
                        y: (a - start) * s,
                        h: (b - a) * s,
                    }
                })
                .collect();
            let texts: Vec<PageTextItem> = l
                .texts
                .iter()
                .filter(|t| t.y >= start && t.y < to)
                .map(|t| PageTextItem {
                    x: t.x * s,
                    y: (t.y - start) * s,
                    text: t.text.as_str().into(),
                    size: t.size * s,
                    align: t.align as i32,
                    bold: t.bold,
                })
                .collect();
            item.papers = model(papers);
            item.ptexts = model(texts);
        }
        from = to;
        out.push(item);
    }
    out
}

fn row(l: &Layout, r: &Row, s: f32, picked: &[NoteRef]) -> RowItem {
    let mut p = paint::paint_row_of(l, r);
    paint::scale(&mut p, s);
    let marks_of = |kind: TextKind| -> Vec<MarkItem> {
        p.labels
            .iter()
            .filter(|t| t.kind == kind)
            .map(|t| MarkItem {
                x: t.x
                    + if kind == TextKind::Tuplet {
                        3.0 * s
                    } else {
                        0.0
                    },
                y: t.y,
                text: SharedString::from(t.text.as_str()),
                until: 0.0,
            })
            .collect()
    };
    let tuplets = marks_of(TextKind::Tuplet);
    let sigs = marks_of(TextKind::StaffSig);
    let svg = |layer| SharedString::from(paint::svg(&p.segs, layer));
    let bars = r
        .bars
        .iter()
        .map(|b| BarItem {
            x: b.x * s,
            w: b.w * s,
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
            x: n.x * s,
            y: paint::string_y(l, n.string as f32) * s,
            text: n.text.as_str().into(),
            dim: n.dim,
            second: n.voice > 0,
            selected: picked.contains(&NoteRef {
                measure: n.measure,
                voice: n.voice,
                beat: n.beat,
                string: n.string,
            }),
        })
        .collect();
    let marks = r
        .texts
        .iter()
        .map(|t| MarkItem {
            x: t.x * s,
            y: paint::lane_y(l, t.lane) * s,
            text: t.text.as_str().into(),
            until: t.until * s,
        })
        .collect();
    RowItem {
        y: r.y * s,
        height: r.height * s,
        lead: 0.0,
        papers: model(Vec::new()),
        ptexts: model(Vec::new()),
        sigs: model(sigs),
        ink: svg(Layer::Ink),
        beams: svg(Layer::Beam),
        clef: svg(Layer::Clef),
        accents: svg(Layer::Accent),
        heads: paint::svg_dots(
            &p.dots
                .iter()
                .copied()
                .filter(|d| d.ry != d.r)
                .collect::<Vec<_>>(),
            false,
        )
        .into(),
        hollow: paint::svg_dots(&p.dots, true).into(),
        bars: model(bars),
        notes: model(notes),
        marks: model(marks),
        rests: model(Vec::<RestItem>::new()),
        tuplets: model(tuplets),
        staff: svg(Layer::Staff),
        curves: svg(Layer::Curve),
        rhythm: svg(Layer::Rhythm),
        heavy: svg(Layer::Heavy),
        dots: paint::svg_dots(
            &p.dots
                .iter()
                .copied()
                .filter(|d| d.ry == d.r)
                .collect::<Vec<_>>(),
            false,
        )
        .into(),
    }
}
