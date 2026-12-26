//! The tab on paper: a track laid out on pages ([`crate::layout::Page`])
//! and written as a PDF to print (or as SVG). Everything is drawn from
//! the same layout and painting as on the screen, in black ink, with the
//! Jost font embedded.

use std::fmt::Write as _;

use tablature::doc::Document;

use crate::layout::{self, Layout, Page, PageText, Style};
use crate::paint::{self, Dot, Label, Layer, Seg, TextKind};

const FONT: &[u8] = include_bytes!("../../../assets/fonts/Jost-Regular.ttf");

/// Something drawn on a page, in its pixels (96 an inch, y down).
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Seg(Seg),
    Dot(Dot),
    /// Text anchored at (x, y) by `align` (0 left, 1 centre, 2 right),
    /// its top at y (or its middle, when `middle`).
    Text {
        x: f32,
        y: f32,
        text: String,
        size: f32,
        align: u8,
        middle: bool,
        grey: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub w: f32,
    pub h: f32,
    pub marks: Vec<Mark>,
}

/// How big each kind of label is printed, and whether it is centred on
/// its (x, y).
fn label_style(kind: TextKind, sp: f32) -> (f32, bool, bool) {
    match kind {
        TextKind::Note | TextKind::DimNote | TextKind::SecondNote => (12.0, true, false),
        TextKind::StaffSig => (sp * 2.3, true, false),
        TextKind::Signature => (15.0, false, false),
        TextKind::Tempo | TextKind::StringName => (11.0, false, false),
        TextKind::BarNumber | TextKind::BadBarNumber => (9.0, false, true),
        _ => (10.0, false, false),
    }
}

/// The track laid out on pages, ready to print.
pub fn sheets(doc: &Document, track: usize, page: Page, staff: bool, tab: bool) -> Vec<Sheet> {
    let style = Style {
        above: 76.0,
        below: 42.0,
        staff,
        tab,
        page: Some(page),
        ..Style::default()
    };
    let l = layout::layout(doc, track, page.w, style, None);
    sheets_of(&l)
}

/// A layout made on pages as sheets.
pub fn sheets_of(l: &Layout) -> Vec<Sheet> {
    let mut out: Vec<Sheet> = l
        .pages
        .iter()
        .map(|p| Sheet {
            w: p.w,
            h: p.h,
            marks: Vec::new(),
        })
        .collect();
    let page_of = |y: f32| l.pages.iter().rposition(|p| p.y <= y + 0.5).unwrap_or(0);
    for t in &l.texts {
        let k = page_of(t.y);
        let PageText {
            x,
            y,
            text,
            size,
            align,
            ..
        } = t.clone();
        out[k].marks.push(Mark::Text {
            x,
            y: y - l.pages[k].y,
            text,
            size,
            align,
            middle: false,
            grey: false,
        });
    }
    for r in &l.rows {
        let k = page_of(r.y);
        let oy = r.y - l.pages[k].y;
        let p = paint::paint_row_of(l, r);
        let sheet = &mut out[k];
        for s in &p.segs {
            let mut s = *s;
            s.y0 += oy;
            s.y1 += oy;
            if let Some(c) = &mut s.curve {
                c.1 += oy;
            }
            if let Some(c) = &mut s.curve2 {
                c.1 += oy;
            }
            sheet.marks.push(Mark::Seg(s));
        }
        for d in &p.dots {
            let mut d = *d;
            d.y += oy;
            sheet.marks.push(Mark::Dot(d));
        }
        for Label {
            kind,
            x,
            y,
            text,
            until,
        } in &p.labels
        {
            let (size, middle, grey) = label_style(*kind, l.style.sp);
            let align = if middle { 1 } else { 0 };
            sheet.marks.push(Mark::Text {
                x: *x,
                y: y + oy,
                text: text.clone(),
                size,
                align,
                middle,
                grey,
            });
            if *until > 0.0 {
                let w = text_width(text, size);
                if *until > x + w + 4.0 {
                    let yy = y + oy + size * 0.6;
                    sheet.marks.push(Mark::Seg(Seg {
                        layer: Layer::Staff,
                        x0: x + w + 3.0,
                        y0: yy,
                        x1: *until,
                        y1: yy,
                        curve: None,
                        curve2: None,
                    }));
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- the font

struct Font {
    units: f32,
    /// Advance widths (in 1000ths of the size) of Windows-1252 codes 32–255.
    widths: Vec<u16>,
    ascent: i16,
    descent: i16,
    bbox: [i16; 4],
}

fn be16(d: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([d[o], d[o + 1]])
}

fn be32(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

fn table(d: &[u8], tag: &[u8; 4]) -> Option<usize> {
    let n = be16(d, 4) as usize;
    (0..n)
        .map(|i| 12 + 16 * i)
        .find(|&o| &d[o..o + 4] == tag)
        .map(|o| be32(d, o + 8) as usize)
}

/// The glyph of a character, from the font's format 4 cmap.
fn glyph(d: &[u8], cmap: usize, c: u32) -> u16 {
    if c > 0xFFFF {
        return 0;
    }
    let c = c as u16;
    let n = be16(d, cmap + 2) as usize;
    for i in 0..n {
        let o = cmap + 4 + 8 * i;
        let (platform, encoding) = (be16(d, o), be16(d, o + 2));
        if !(platform == 3 && encoding == 1 || platform == 0) {
            continue;
        }
        let sub = cmap + be32(d, o + 4) as usize;
        if be16(d, sub) != 4 {
            continue;
        }
        let segs = be16(d, sub + 6) as usize / 2;
        let ends = sub + 14;
        let starts = ends + 2 * segs + 2;
        let deltas = starts + 2 * segs;
        let offsets = deltas + 2 * segs;
        for s in 0..segs {
            let end = be16(d, ends + 2 * s);
            if c > end {
                continue;
            }
            let start = be16(d, starts + 2 * s);
            if c < start {
                return 0;
            }
            let delta = be16(d, deltas + 2 * s);
            let ro = be16(d, offsets + 2 * s) as usize;
            if ro == 0 {
                return c.wrapping_add(delta);
            }
            let at = offsets + 2 * s + ro + 2 * (c - start) as usize;
            let g = be16(d, at);
            return if g == 0 { 0 } else { g.wrapping_add(delta) };
        }
    }
    0
}

/// Windows-1252's characters 128–159.
const CP1252_HIGH: [u32; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC,
    0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

fn cp1252_char(code: u8) -> u32 {
    match code {
        128..=159 => CP1252_HIGH[code as usize - 128],
        c => c as u32,
    }
}

fn cp1252_code(c: char) -> Option<u8> {
    let u = c as u32;
    if (32..128).contains(&u) || (160..256).contains(&u) {
        return Some(u as u8);
    }
    CP1252_HIGH
        .iter()
        .position(|&x| x == u && x != 0)
        .map(|i| (128 + i) as u8)
}

fn font() -> &'static Font {
    use std::sync::OnceLock;
    static F: OnceLock<Font> = OnceLock::new();
    F.get_or_init(|| {
        let d = FONT;
        let head = table(d, b"head").unwrap_or(0);
        let hhea = table(d, b"hhea").unwrap_or(0);
        let hmtx = table(d, b"hmtx").unwrap_or(0);
        let cmap = table(d, b"cmap").unwrap_or(0);
        let units = be16(d, head + 18) as f32;
        let metrics = be16(d, hhea + 34) as usize;
        let advance = |g: u16| -> u16 {
            let g = (g as usize).min(metrics.saturating_sub(1));
            be16(d, hmtx + 4 * g)
        };
        let widths = (32u8..=255)
            .map(|code| {
                let g = glyph(d, cmap, cp1252_char(code));
                (advance(g) as f32 * 1000.0 / units).round() as u16
            })
            .collect();
        let s16 = |o: usize| be16(d, o) as i16;
        Font {
            units,
            widths,
            ascent: s16(hhea + 4),
            descent: s16(hhea + 6),
            bbox: [
                s16(head + 36),
                s16(head + 38),
                s16(head + 40),
                s16(head + 42),
            ],
        }
    })
}

/// How wide text is printed at `size` pixels.
pub fn text_width(text: &str, size: f32) -> f32 {
    let f = font();
    text.chars()
        .map(|c| match cp1252_code(c) {
            Some(code) => f.widths[(code - 32) as usize] as f32 / 1000.0 * size,
            None => size * 0.6,
        })
        .sum()
}

// ---------------------------------------------------------------- the PDF

fn ink_of(layer: Layer) -> (f32, f32) {
    // (grey level, width in pixels)
    match layer {
        Layer::Staff => (0.45, 0.7),
        Layer::Heavy => (0.0, 2.6),
        Layer::Curve => (0.0, 1.0),
        Layer::Rhythm | Layer::Ink => (0.0, 1.0),
        Layer::Beam => (0.0, 3.4),
        Layer::Clef => (0.0, 1.5),
        Layer::Accent => (0.0, 2.0),
    }
}

/// The characters the font hasn't got, drawn: (x, top, size).
fn symbol(out: &mut String, c: char, x: f32, top: f32, size: f32) {
    let s = size;
    let line = |out: &mut String, pts: &[(f32, f32)]| {
        for (i, (px, py)) in pts.iter().enumerate() {
            let _ = write!(
                out,
                "{:.2} {:.2} {} ",
                x + px * s,
                top + py * s,
                if i == 0 { "m" } else { "l" }
            );
        }
        out.push_str("S\n");
    };
    out.push_str("0 G 1 w\n");
    match c {
        '♩' => {
            let (cx, cy) = (x + 0.22 * s, top + 0.78 * s);
            // (Filled: not in whatever the text before was drawn in.)
            out.push_str("0 g\n");
            ellipse(out, cx, cy, 0.2 * s, 0.14 * s);
            out.push_str("f\n");
            line(out, &[(0.41, 0.76), (0.41, 0.05)]);
        }
        '↓' => {
            line(out, &[(0.3, 0.1), (0.3, 0.9)]);
            line(out, &[(0.1, 0.65), (0.3, 0.9), (0.5, 0.65)]);
        }
        '↑' => {
            line(out, &[(0.3, 0.9), (0.3, 0.1)]);
            line(out, &[(0.1, 0.35), (0.3, 0.1), (0.5, 0.35)]);
        }
        '↗' => line(out, &[(0.1, 0.85), (0.5, 0.25)]),
        '↘' => line(out, &[(0.1, 0.25), (0.5, 0.85)]),
        '⊓' => line(out, &[(0.1, 0.85), (0.1, 0.3), (0.5, 0.3), (0.5, 0.85)]),
        _ => line(out, &[(0.1, 0.5), (0.5, 0.5)]),
    }
}

fn ellipse(out: &mut String, cx: f32, cy: f32, rx: f32, ry: f32) {
    const K: f32 = 0.5523;
    let _ = write!(
        out,
        "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ",
        cx + rx, cy,
        cx + rx, cy + ry * K, cx + rx * K, cy + ry, cx, cy + ry,
        cx - rx * K, cy + ry, cx - rx, cy + ry * K, cx - rx, cy,
        cx - rx, cy - ry * K, cx - rx * K, cy - ry, cx, cy - ry,
        cx + rx * K, cy - ry, cx + rx, cy - ry * K, cx + rx, cy,
    );
}

fn pdf_string(text: &str) -> String {
    let mut s = String::from("(");
    for c in text.chars() {
        let code = cp1252_code(c).unwrap_or(b'?');
        match code {
            b'(' | b')' | b'\\' => {
                s.push('\\');
                s.push(code as char);
            }
            32..=126 => s.push(code as char),
            _ => {
                let _ = write!(s, "\\{:03o}", code);
            }
        }
    }
    s.push(')');
    s
}

fn content(sheet: &Sheet) -> String {
    let f = font();
    let mut out = String::new();
    // Pixels, y down.
    let _ = writeln!(out, "0.75 0 0 -0.75 0 {:.2} cm 1 J 1 j", sheet.h * 0.75);
    for m in &sheet.marks {
        match m {
            Mark::Seg(s) => {
                let (grey, w) = ink_of(s.layer);
                let cap = if s.layer == Layer::Beam { 0 } else { 1 };
                let _ = write!(
                    out,
                    "{grey:.2} G {w:.2} w {cap} J {:.2} {:.2} m ",
                    s.x0, s.y0
                );
                match (s.curve, s.curve2) {
                    (Some(c1), Some(c2)) => {
                        let _ = write!(
                            out,
                            "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ",
                            c1.0, c1.1, c2.0, c2.1, s.x1, s.y1
                        );
                    }
                    (Some(c), None) => {
                        // A quadratic curve as a cubic one.
                        let k = 2.0 / 3.0;
                        let _ = write!(
                            out,
                            "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ",
                            s.x0 + k * (c.0 - s.x0),
                            s.y0 + k * (c.1 - s.y0),
                            s.x1 + k * (c.0 - s.x1),
                            s.y1 + k * (c.1 - s.y1),
                            s.x1,
                            s.y1
                        );
                    }
                    _ => {
                        let _ = write!(out, "{:.2} {:.2} l ", s.x1, s.y1);
                    }
                }
                out.push_str("S\n");
            }
            Mark::Dot(d) => {
                ellipse(&mut out, d.x, d.y, d.r, d.ry);
                out.push_str(if d.hollow { "0 G 1.1 w S\n" } else { "0 g f\n" });
            }
            Mark::Text {
                x,
                y,
                text,
                size,
                align,
                middle,
                grey,
            } => {
                let w = text_width(text, *size);
                let x0 = match align {
                    1 => x - w / 2.0,
                    2 => x - w,
                    _ => *x,
                };
                let asc = f.ascent as f32 / f.units * size;
                let desc = -(f.descent as f32) / f.units * size;
                let height = asc + desc;
                let top = if *middle { y - height / 2.0 } else { *y };
                let base = top + asc;
                let level = if *grey { 0.45 } else { 0.0 };
                // Characters the font can't show are drawn.
                let mut cx = x0;
                let mut run = String::new();
                let mut run_x = cx;
                let flush = |out: &mut String, run: &mut String, run_x: f32| {
                    if !run.is_empty() {
                        let _ = writeln!(
                            out,
                            "BT /F1 1 Tf {level:.2} g {s:.2} 0 0 {ns:.2} {run_x:.2} {base:.2} Tm {} Tj ET",
                            pdf_string(run),
                            s = size,
                            ns = -size
                        );
                        run.clear();
                    }
                };
                for c in text.chars() {
                    match cp1252_code(c) {
                        Some(code) => {
                            if run.is_empty() {
                                run_x = cx;
                            }
                            run.push(c);
                            cx += f.widths[(code - 32) as usize] as f32 / 1000.0 * size;
                        }
                        None => {
                            flush(&mut out, &mut run, run_x);
                            symbol(&mut out, c, cx, top, *size);
                            cx += size * 0.6;
                        }
                    }
                }
                flush(&mut out, &mut run, run_x);
            }
        }
    }
    out
}

/// Sheets as a PDF.
pub fn pdf(sheets: &[Sheet], title: &str) -> Vec<u8> {
    let f = font();
    let mut objs: Vec<Vec<u8>> = Vec::new();
    // 1 catalog, 2 pages, 3 font, 4 descriptor, 5 font file, 6 info; then
    // a page and its content for each sheet.
    let n = sheets.len();
    let page_ids: Vec<usize> = (0..n).map(|i| 7 + 2 * i).collect();
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objs.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {n} >>",
            page_ids
                .iter()
                .map(|i| format!("{i} 0 R"))
                .collect::<Vec<_>>()
                .join(" ")
        )
        .into_bytes(),
    );
    let widths: Vec<String> = f.widths.iter().map(|w| w.to_string()).collect();
    objs.push(
        format!(
            "<< /Type /Font /Subtype /TrueType /BaseFont /Jost-Regular /FirstChar 32 /LastChar 255 /Widths [{}] /Encoding /WinAnsiEncoding /FontDescriptor 4 0 R >>",
            widths.join(" ")
        )
        .into_bytes(),
    );
    let k = 1000.0 / f.units;
    let sc = |v: i16| (v as f32 * k).round() as i32;
    objs.push(
        format!(
            "<< /Type /FontDescriptor /FontName /Jost-Regular /Flags 32 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 5 0 R >>",
            sc(f.bbox[0]), sc(f.bbox[1]), sc(f.bbox[2]), sc(f.bbox[3]),
            sc(f.ascent), sc(f.descent), (sc(f.ascent) as f32 * 0.7) as i32
        )
        .into_bytes(),
    );
    let mut file = format!(
        "<< /Length {} /Length1 {} >>\nstream\n",
        FONT.len(),
        FONT.len()
    )
    .into_bytes();
    file.extend_from_slice(FONT);
    file.extend_from_slice(b"\nendstream");
    objs.push(file);
    let esc: String = title
        .chars()
        .filter(|c| cp1252_code(*c).is_some())
        .collect();
    objs.push(format!("<< /Title {} /Creator (Tabby) >>", pdf_string(&esc)).into_bytes());
    for (i, s) in sheets.iter().enumerate() {
        let c = content(s);
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
                s.w * 0.75,
                s.h * 0.75,
                8 + 2 * i
            )
            .into_bytes(),
        );
        let mut body = format!("<< /Length {} >>\nstream\n", c.len()).into_bytes();
        body.extend_from_slice(c.as_bytes());
        body.extend_from_slice(b"\nendstream");
        objs.push(body);
    }
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::with_capacity(objs.len());
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut x = format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1);
    for o in offsets {
        let _ = writeln!(x, "{o:010} 00000 n ");
    }
    let _ = write!(
        x,
        "trailer\n<< /Size {} /Root 1 0 R /Info 6 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objs.len() + 1
    );
    out.extend_from_slice(x.as_bytes());
    out
}

/// A sheet as SVG (to look at in a browser).
pub fn svg(sheet: &Sheet) -> String {
    let mut s = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='0 0 {w} {h}'><rect width='100%' height='100%' fill='white'/>",
        w = sheet.w,
        h = sheet.h
    );
    for m in &sheet.marks {
        match m {
            Mark::Seg(g) => {
                let (grey, w) = ink_of(g.layer);
                let d = paint::svg(std::slice::from_ref(g), g.layer);
                let _ = write!(
                    s,
                    "<path d='{d}' stroke='rgb({c},{c},{c})' stroke-width='{w}' fill='none' stroke-linecap='round'/>",
                    c = (grey * 255.0) as u8
                );
            }
            Mark::Dot(d) => {
                let _ = write!(
                    s,
                    "<ellipse cx='{}' cy='{}' rx='{}' ry='{}' {}/>",
                    d.x,
                    d.y,
                    d.r,
                    d.ry,
                    if d.hollow {
                        "fill='none' stroke='black' stroke-width='1.1'"
                    } else {
                        "fill='black'"
                    }
                );
            }
            Mark::Text {
                x,
                y,
                text,
                size,
                align,
                middle,
                grey,
            } => {
                let anchor = ["start", "middle", "end"][(*align as usize).min(2)];
                let base = if *middle { "central" } else { "hanging" };
                let t = text
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                let _ = write!(
                    s,
                    "<text x='{x}' y='{y}' font-family='Jost, sans-serif' font-size='{size}' text-anchor='{anchor}' dominant-baseline='{base}' fill='{}'>{t}</text>",
                    if *grey { "#777" } else { "black" }
                );
            }
        }
    }
    s.push_str("</svg>");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use tablature::doc::{Beat, Duration, Note};

    #[test]
    fn prints_pages() {
        let mut d = Document::new();
        d.info.title = "Test (song)".into();
        for bar in d.tracks[0].bars.iter_mut() {
            bar.voices[0] = (0..8)
                .map(|i| Beat {
                    dur: Duration::new(8),
                    notes: vec![Note::new((i % 6) as u8, i as u8)],
                    ..Default::default()
                })
                .collect();
        }
        let s = sheets(&d, 0, Page::A4, true, true);
        assert!(!s.is_empty());
        assert!(s[0]
            .marks
            .iter()
            .any(|m| matches!(m, Mark::Text { text, .. } if text == "Test (song)")));
        let p = pdf(&s, "Test");
        assert!(p.starts_with(b"%PDF-1.4"));
        assert!(p.ends_with(b"%%EOF\n"));
        assert!(text_width("Hello", 10.0) > 15.0);
    }
}
