//! Tab as plain text, the way it is posted online:
//!
//! ```text
//! e|-----------------|
//! B|-----------3-----|
//! G|-------2h4-------|
//! ```
//!
//! Each beat gets room by its value, with the effects marked: `h`
//! hammer-on or pull-off, `/` slide, `b` bend, `~` vibrato, `x` dead
//! note, `(5)` ghost note, `<12>` harmonic, `PM` palm muting above.

use super::{Beat, Document, Harmonic, Note, Slide, Track};

/// A note as it is written on its string.
fn cell(n: &Note) -> String {
    let mut s = if n.fx.dead {
        "x".to_string()
    } else if n.tie {
        "-".to_string()
    } else {
        n.fret.to_string()
    };
    if n.fx.harmonic != Harmonic::None && !n.fx.dead {
        s = format!("<{s}>");
    }
    if n.fx.ghost {
        s = format!("({s})");
    }
    if let Some(b) = &n.fx.bend {
        s.push('b');
        let semis = b.peak() / 50;
        if semis > 0 {
            s.push_str(&((n.fret as i16 + semis).to_string()));
        }
    }
    if n.fx.vibrato {
        s.push('~');
    }
    if n.fx.hammer {
        s.push('h');
    }
    match n.fx.slide {
        Slide::Shift | Slide::Legato | Slide::OutUp => s.push('/'),
        Slide::OutDown => s.push('\\'),
        _ => {}
    }
    s
}

/// The room a beat is given: wider for longer values.
fn room(b: &Beat) -> usize {
    match b.dur.base {
        1 => 8,
        2 => 6,
        4 => 4,
        8 => 3,
        _ => 2,
    }
}

const NAMES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];

/// One track as text, lines no wider than `width`.
pub fn track(doc: &Document, t: &Track, width: usize) -> String {
    let n = t.strings.len();
    let mut label: Vec<String> = t
        .strings
        .iter()
        .map(|&k| {
            if t.drums {
                String::from(" ")
            } else {
                NAMES[k as usize % 12].to_string()
            }
        })
        .collect();
    // The top string in lower case when it has the bottom one's name (e).
    if n > 1 && label[n - 1] == label[0] {
        label[n - 1] = label[n - 1].to_lowercase();
    }
    let lw = label.iter().map(|l| l.len()).max().unwrap_or(1);
    // Each bar as columns of text, one string per line, plus a line above.
    let mut bars: Vec<(String, Vec<String>)> = Vec::new();
    for bar in &t.bars {
        let mut above = String::new();
        let mut lines = vec![String::new(); n];
        for b in bar.voice(0) {
            let cells: Vec<Option<String>> = (0..n).map(|s| b.note_on(s as u8).map(cell)).collect();
            let w = cells
                .iter()
                .flatten()
                .map(|c| c.len())
                .max()
                .unwrap_or(1)
                .max(1)
                + room(b)
                - 1;
            let pm = b.notes.iter().any(|n| n.fx.palm_mute);
            let mark = if pm { "PM" } else { "" };
            above.push_str(&format!("{mark:<w$}"));
            for s in 0..n {
                let c = cells[s].clone().unwrap_or_default();
                lines[s].push_str(&c);
                lines[s].push_str(&"-".repeat(w - c.len()));
            }
        }
        bars.push((above, lines));
    }
    let mut out = String::new();
    let mut k = 0;
    while k < bars.len() {
        let mut row = vec![k];
        let mut len = lw + 1 + bars[k].1.first().map_or(0, |l| l.len()) + 1;
        while k + row.len() < bars.len() {
            let next = bars[k + row.len()].1.first().map_or(0, |l| l.len()) + 1;
            if len + next > width {
                break;
            }
            len += next;
            row.push(k + row.len());
        }
        let mut above = " ".repeat(lw + 1);
        for &i in &row {
            above.push_str(&bars[i].0);
            above.push(' ');
        }
        let num = format!("{}", k + 1);
        if above.trim().is_empty() {
            out.push_str(&num);
            out.push('\n');
        } else {
            out.push_str(&format!(
                "{num}{}\n",
                above[num.len().min(above.len())..].trim_end()
            ));
        }
        for s in (0..n).rev() {
            out.push_str(&format!("{:<lw$}|", label[s]));
            for &i in &row {
                out.push_str(&bars[i].1[s]);
                out.push('|');
            }
            out.push('\n');
        }
        out.push('\n');
        k += row.len();
    }
    let _ = doc;
    out
}

/// The document as text: a track (or all of them), lines no wider than
/// `width`.
pub fn write(doc: &Document, only: Option<usize>, width: usize) -> String {
    let mut out = String::new();
    let i = &doc.info;
    out.push_str(&i.title);
    out.push('\n');
    if !i.artist.is_empty() {
        out.push_str(&i.artist);
        out.push('\n');
    }
    out.push_str(&format!("Tempo: {}\n\n", doc.tempo.round()));
    for (ti, t) in doc.tracks.iter().enumerate() {
        if only.is_some_and(|o| o != ti) {
            continue;
        }
        out.push_str(&t.name);
        if !t.drums {
            out.push_str(&format!(" ({}", t.tuning_name()));
            if t.capo > 0 {
                out.push_str(&format!(", capo {}", t.capo));
            }
            out.push(')');
        }
        out.push_str("\n\n");
        out.push_str(&track(doc, t, width.max(20)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn writes_text() {
        let mut d = Document::new();
        d.measures.truncate(1);
        d.tracks[0].bars.truncate(1);
        let mut a = Note::new(3, 2);
        a.fx.hammer = true;
        d.tracks[0].bars[0].voices[0] = vec![
            Beat {
                dur: Duration::new(4),
                notes: vec![a],
                ..Default::default()
            },
            Beat {
                dur: Duration::new(4),
                notes: vec![Note::new(3, 4)],
                ..Default::default()
            },
            Beat::rest(Duration::new(2)),
        ];
        let s = super::write(&d, Some(0), 80);
        assert!(s.contains("G|2h---4---"), "{s}");
        assert!(s.contains("e|---"), "{s}");
    }
}
