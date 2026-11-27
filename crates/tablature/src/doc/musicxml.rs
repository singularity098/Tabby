//! MusicXML read into and written from a [`Document`]: a part per track,
//! written with a staff of notes and a staff of tab below it; read from
//! the first staff of each part, using its strings and frets where it has
//! them (tab), else placing the notes on the neck.
//!
//! Technical marks carried both ways: hammer-ons and pull-offs, slides,
//! bends, harmonics, palm muting, accents, staccato, ghost and dead notes,
//! tremolo picking, trills, vibrato and grace notes.

use std::fmt::Write;

use roxmltree::Node;

use super::{
    Bar, Beat, Bend, Document, Duration, Grace, Harmonic, Info, MeasureHead, Note, Slide, Track,
    DRUM_STRINGS, FORTE,
};
use crate::song::{err, Result};

// --------------------------------------------------------------- reading

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn text(n: Node, name: &str) -> String {
    child(n, name)
        .and_then(|c| c.text())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn num<T: std::str::FromStr>(n: Node, name: &str) -> Option<T> {
    text(n, name).parse().ok()
}

fn step_key(step: &str, alter: f64, octave: i32) -> Option<u8> {
    let s = match step {
        "C" => 0,
        "D" => 2,
        "E" => 4,
        "F" => 5,
        "G" => 7,
        "A" => 9,
        "B" => 11,
        _ => return None,
    };
    let k = (octave + 1) * 12 + s + alter.round() as i32;
    (0..=127).contains(&k).then_some(k as u8)
}

fn base_of(t: &str) -> Option<u8> {
    Some(match t {
        "breve" | "long" | "whole" => 1,
        "half" => 2,
        "quarter" => 4,
        "eighth" => 8,
        "16th" => 16,
        "32nd" => 32,
        "64th" | "128th" | "256th" => 64,
        _ => return None,
    })
}

/// Reads a compressed MusicXML file (`.mxl`).
pub fn read_mxl(data: &[u8]) -> Result<Document> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))
        .or_else(|_| err("not a compressed MusicXML file"))?;
    let mut name = None;
    if let Ok(mut f) = zip.by_name("META-INF/container.xml") {
        let mut s = String::new();
        if std::io::Read::read_to_string(&mut f, &mut s).is_ok() {
            if let Ok(d) = roxmltree::Document::parse(&s) {
                name = d
                    .descendants()
                    .find(|n| n.has_tag_name("rootfile"))
                    .and_then(|n| n.attribute("full-path"))
                    .map(str::to_string);
            }
        }
    }
    let name = match name {
        Some(n) => n,
        None => (0..zip.len())
            .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
            .find(|n| {
                !n.starts_with("META-INF") && (n.ends_with(".xml") || n.ends_with(".musicxml"))
            })
            .map_or_else(|| err("no score in the MusicXML file"), Ok)?,
    };
    let mut f = zip
        .by_name(&name)
        .or_else(|_| err("no score in the MusicXML file"))?;
    let mut xml = Vec::new();
    std::io::Read::read_to_end(&mut f, &mut xml)
        .or_else(|e| err(format!("can't read the score: {e}")))?;
    read(&xml)
}

/// An ending's numbers ("1", "1, 2", "2-3") as bits.
pub(crate) fn endings(s: &str) -> u32 {
    let mut bits = 0u32;
    for part in s.split([',', ' ']).filter(|p| !p.is_empty()) {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        if let (Ok(a), Ok(b)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
            for n in a.max(1)..=b.min(32) {
                bits |= 1 << (n - 1);
            }
        }
    }
    bits
}

/// A voice of a part being read: its beats, and where it has got to (in
/// divisions from the start of the bar).
#[derive(Default)]
struct VoiceIn {
    beats: Vec<Beat>,
    /// The notes of each beat as MIDI keys (to place them on strings when
    /// the file gives no tab), parallel to `beats`.
    keys: Vec<Vec<u8>>,
    end: i64,
}

/// Reads a MusicXML file.
pub fn read(data: &[u8]) -> Result<Document> {
    let xml = String::from_utf8_lossy(data);
    // The DTD declaration is not needed, and roxmltree refuses some.
    let parsed = roxmltree::Document::parse_with_options(
        xml.trim_start_matches('\u{feff}'),
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .or_else(|e| err(format!("the score isn't valid XML: {e}")))?;
    let root = parsed.root_element();
    if root.has_tag_name("score-timewise") {
        return err("timewise MusicXML isn't read; save it as partwise");
    }
    if !root.has_tag_name("score-partwise") {
        return err("not a MusicXML score");
    }
    let mut info = Info::default();
    if let Some(w) = child(root, "work") {
        info.title = text(w, "work-title");
    }
    if info.title.is_empty() {
        info.title = text(root, "movement-title");
    }
    if let Some(id) = child(root, "identification") {
        for c in id.children().filter(|c| c.has_tag_name("creator")) {
            let v = c.text().unwrap_or("").trim().to_string();
            match c.attribute("type") {
                Some("composer") => info.music = v,
                Some("lyricist") => info.words = v,
                Some("arranger") => info.tab_by = v,
                _ => {
                    if info.artist.is_empty() {
                        info.artist = v
                    }
                }
            }
        }
        info.copyright = text(id, "rights");
    }
    if info.artist.is_empty() {
        info.artist = info.music.clone();
    }

    // The part list: names, programs, drums.
    let mut names = std::collections::HashMap::new();
    // Each drum's General MIDI key, by instrument id.
    let mut drum_keys: std::collections::HashMap<String, u8> = std::collections::HashMap::new();
    if let Some(pl) = child(root, "part-list") {
        for sp in pl.children().filter(|c| c.has_tag_name("score-part")) {
            let id = sp.attribute("id").unwrap_or("").to_string();
            let name = text(sp, "part-name");
            let mi = child(sp, "midi-instrument");
            let program = mi
                .and_then(|m| num::<u8>(m, "midi-program"))
                .unwrap_or(26)
                .clamp(1, 128)
                - 1;
            let channel = mi.and_then(|m| num::<u8>(m, "midi-channel"));
            let unpitched = mi.and_then(|m| num::<u8>(m, "midi-unpitched")).is_some();
            for m in sp.children().filter(|c| c.has_tag_name("midi-instrument")) {
                if let (Some(iid), Some(k)) = (m.attribute("id"), num::<u8>(m, "midi-unpitched")) {
                    drum_keys.insert(iid.to_string(), k.clamp(1, 128) - 1);
                }
            }
            names.insert(id, (name, program, channel == Some(10) || unpitched));
        }
    }

    let mut measures: Vec<MeasureHead> = Vec::new();
    let mut tracks: Vec<Track> = Vec::new();
    let mut tempo = None;
    for (pi, part) in root
        .children()
        .filter(|c| c.has_tag_name("part"))
        .enumerate()
    {
        let id = part.attribute("id").unwrap_or("");
        let (name, program, drums) =
            names
                .get(id)
                .cloned()
                .unwrap_or((format!("Track {}", pi + 1), 25, false));
        let mut track = if drums {
            Track::drums(name)
        } else {
            Track::guitar(name)
        };
        track.program = program;
        let mut tuning: Option<Vec<(usize, u8)>> = None;
        let mut divisions = 1i64;
        let mut sig = (4u8, 4u8);
        let mut tab_given = false;
        // The staff read: the tab staff where there is one, else the first.
        let mut read_staff = 1u32;
        let mut voice_ids: Vec<String> = Vec::new();
        let mut pending_keys: Vec<Vec<Vec<Vec<u8>>>> = Vec::new();
        for (mi, m) in part
            .children()
            .filter(|c| c.has_tag_name("measure"))
            .enumerate()
        {
            let first_part = pi == 0;
            if first_part && measures.len() <= mi {
                let mut h = MeasureHead::new(sig);
                if let Some(p) = measures.last() {
                    h.key = p.key;
                    h.minor = p.minor;
                }
                measures.push(h);
            }
            let mut voices: Vec<VoiceIn> = vec![VoiceIn::default(), VoiceIn::default()];
            let mut pos = 0i64;
            let mut last_start = 0i64;
            let mut last_voice = 0usize;
            let mut graces: Vec<(u8, Grace)> = Vec::new();
            for e in m.children().filter(|c| c.is_element()) {
                match e.tag_name().name() {
                    "attributes" => {
                        if let Some(d) = num::<i64>(e, "divisions") {
                            divisions = d.max(1);
                        }
                        if let Some(t) = child(e, "time") {
                            if let (Some(b), Some(bt)) =
                                (num::<u8>(t, "beats"), num::<u8>(t, "beat-type"))
                            {
                                sig = (b.clamp(1, 32), bt.clamp(1, 32));
                                if first_part {
                                    measures[mi].sig = sig;
                                }
                            }
                        }
                        if let Some(k) = child(e, "key") {
                            if first_part {
                                measures[mi].key = num::<i8>(k, "fifths").unwrap_or(0).clamp(-7, 7);
                                measures[mi].minor = text(k, "mode") == "minor";
                            }
                        }
                        for c in e.children().filter(|c| c.has_tag_name("clef")) {
                            if text(c, "sign") == "TAB" {
                                read_staff = c
                                    .attribute("number")
                                    .and_then(|n| n.parse().ok())
                                    .unwrap_or(1);
                            }
                        }
                        for sd in e.children().filter(|c| c.has_tag_name("staff-details")) {
                            let mut t = Vec::new();
                            for st in sd.children().filter(|c| c.has_tag_name("staff-tuning")) {
                                let line = st
                                    .attribute("line")
                                    .and_then(|l| l.parse::<usize>().ok())
                                    .unwrap_or(1);
                                let key = step_key(
                                    &text(st, "tuning-step"),
                                    num::<f64>(st, "tuning-alter").unwrap_or(0.0),
                                    num::<i32>(st, "tuning-octave").unwrap_or(3),
                                );
                                if let Some(k) = key {
                                    t.push((line, k));
                                }
                            }
                            if !t.is_empty() {
                                tuning = Some(t);
                            }
                            if let Some(c) = num::<u8>(sd, "capo") {
                                track.capo = c.min(24);
                            }
                        }
                    }
                    "direction" => {
                        if let Some(s) = child(e, "sound") {
                            if let Some(t) =
                                s.attribute("tempo").and_then(|t| t.parse::<f64>().ok())
                            {
                                if first_part && t > 0.0 {
                                    if mi == 0 && tempo.is_none() {
                                        tempo = Some(t);
                                    } else {
                                        measures[mi].tempo = Some(t);
                                    }
                                }
                            }
                        }
                        if first_part {
                            for w in e.descendants().filter(|c| c.has_tag_name("rehearsal")) {
                                let t = w.text().unwrap_or("").trim();
                                if !t.is_empty() {
                                    measures[mi].marker = Some(t.to_string());
                                }
                            }
                        }
                    }
                    "sound" => {
                        if let Some(t) = e.attribute("tempo").and_then(|t| t.parse::<f64>().ok()) {
                            if first_part && t > 0.0 {
                                if mi == 0 && tempo.is_none() {
                                    tempo = Some(t);
                                } else {
                                    measures[mi].tempo = Some(t);
                                }
                            }
                        }
                    }
                    "barline" => {
                        if !first_part {
                            continue;
                        }
                        if let Some(r) = child(e, "repeat") {
                            if r.attribute("direction") == Some("forward") {
                                measures[mi].repeat_open = true;
                            } else {
                                let times = r
                                    .attribute("times")
                                    .and_then(|t| t.parse::<u8>().ok())
                                    .unwrap_or(2);
                                measures[mi].repeat_close = times.clamp(2, 33) - 1;
                            }
                        }
                        if let Some(en) = child(e, "ending") {
                            if en.attribute("type") == Some("start") {
                                measures[mi].endings |=
                                    endings(en.attribute("number").unwrap_or(""));
                            }
                        }
                    }
                    "backup" => pos -= num::<i64>(e, "duration").unwrap_or(0),
                    "forward" => pos += num::<i64>(e, "duration").unwrap_or(0),
                    "note" => {
                        let staff = num::<u32>(e, "staff").unwrap_or(1);
                        let chord = child(e, "chord").is_some();
                        let dur = num::<i64>(e, "duration").unwrap_or(0);
                        let grace = child(e, "grace");
                        if staff != read_staff {
                            if !chord && grace.is_none() {
                                pos += dur;
                            }
                            continue;
                        }
                        let vname = text(e, "voice");
                        let vi = match voice_ids.iter().position(|v| *v == vname) {
                            Some(i) => i,
                            None => {
                                voice_ids.push(vname.clone());
                                voice_ids.len() - 1
                            }
                        };
                        let start = if chord { last_start } else { pos };
                        let notations = child(e, "notations");
                        let technical = notations.and_then(|n| child(n, "technical"));
                        let key = child(e, "pitch").and_then(|p| {
                            step_key(
                                &text(p, "step"),
                                num::<f64>(p, "alter").unwrap_or(0.0),
                                num::<i32>(p, "octave").unwrap_or(4),
                            )
                        });
                        let drum_key = child(e, "instrument")
                            .and_then(|i| i.attribute("id"))
                            .and_then(|i| drum_keys.get(i).copied());
                        let key = if drums { drum_key.or(key) } else { key };
                        let key = key.or_else(|| {
                            child(e, "unpitched").and_then(|p| {
                                step_key(
                                    &text(p, "display-step"),
                                    0.0,
                                    num::<i32>(p, "display-octave").unwrap_or(4),
                                )
                            })
                        });
                        let string_fret = technical
                            .and_then(|t| Some((num::<u8>(t, "string")?, num::<u8>(t, "fret")?)));
                        // A note of the tab: string 1 the highest.
                        let mut note = Note::new(0, 0);
                        if let Some(v) = num::<f64>(e, "dynamics")
                            .or_else(|| e.attribute("dynamics").and_then(|d| d.parse().ok()))
                        {
                            note.velocity = (v * 0.9).round().clamp(1.0, 127.0) as u8;
                        }
                        let ties = e.children().filter(|c| c.has_tag_name("tie")).chain(
                            notations
                                .into_iter()
                                .flat_map(|n| n.children().filter(|c| c.has_tag_name("tied"))),
                        );
                        for t in ties {
                            if t.attribute("type") == Some("stop") {
                                note.tie = true;
                            }
                        }
                        if child(e, "notehead")
                            .is_some_and(|h| h.text().unwrap_or("").trim() == "x")
                        {
                            note.fx.dead = true;
                        }
                        if child(e, "notehead")
                            .is_some_and(|h| h.attribute("parentheses") == Some("yes"))
                        {
                            note.fx.ghost = true;
                        }
                        if let Some(n) = notations {
                            if let Some(a) = child(n, "articulations") {
                                note.fx.accent = child(a, "accent").is_some();
                                note.fx.heavy_accent = child(a, "strong-accent").is_some();
                                note.fx.staccato = child(a, "staccato").is_some();
                            }
                            if let Some(o) = child(n, "ornaments") {
                                if child(o, "trill-mark").is_some() {
                                    note.fx.trill = Some((0, 16));
                                }
                                if child(o, "wavy-line").is_some() || child(o, "vibrato").is_some()
                                {
                                    note.fx.vibrato = true;
                                }
                                if let Some(t) = child(o, "tremolo") {
                                    let marks =
                                        t.text().unwrap_or("2").trim().parse::<u8>().unwrap_or(2);
                                    note.fx.tremolo = Some(match marks {
                                        1 => 8,
                                        3 => 32,
                                        _ => 16,
                                    });
                                }
                            }
                            for s in n
                                .children()
                                .filter(|c| c.has_tag_name("slide") || c.has_tag_name("glissando"))
                            {
                                if s.attribute("type") == Some("start") {
                                    note.fx.slide = Slide::Legato;
                                }
                            }
                        }
                        if let Some(t) = technical {
                            note.fx.hammer = t.children().any(|c| {
                                (c.has_tag_name("hammer-on") || c.has_tag_name("pull-off"))
                                    && c.attribute("type") == Some("start")
                            });
                            if child(t, "harmonic").is_some() {
                                note.fx.harmonic =
                                    if child(child(t, "harmonic").unwrap(), "artificial").is_some()
                                    {
                                        Harmonic::Artificial
                                    } else {
                                        Harmonic::Natural
                                    };
                            }
                            if let Some(b) = child(t, "bend") {
                                let alter = num::<f64>(b, "bend-alter").unwrap_or(2.0);
                                let v = (alter * 50.0).round() as i16;
                                note.fx.bend = Some(if child(b, "release").is_some() {
                                    Bend::up_release(v)
                                } else if child(b, "pre-bend").is_some() {
                                    Bend::release(v)
                                } else {
                                    Bend::up(v)
                                });
                            }
                            if child(t, "palm-mute").is_some() {
                                note.fx.palm_mute = true;
                            }
                            if let Some(f) = num::<u8>(t, "fingering") {
                                note.fx.left_finger = f.min(5);
                            }
                        }
                        if let Some(n) = notations {
                            if n.descendants().any(|c| {
                                c.has_tag_name("other-technical")
                                    && c.text().unwrap_or("").contains("P.M.")
                            }) {
                                note.fx.palm_mute = true;
                            }
                        }
                        let rest = child(e, "rest").is_some();
                        // The beat's value: from its type, else from its
                        // length.
                        let mut d = match base_of(&text(e, "type")) {
                            Some(b) => {
                                let mut d = Duration::new(b);
                                d.dots = e
                                    .children()
                                    .filter(|c| c.has_tag_name("dot"))
                                    .count()
                                    .min(2) as u8;
                                if let Some(tm) = child(e, "time-modification") {
                                    let a = num::<u8>(tm, "actual-notes").unwrap_or(1);
                                    let n = num::<u8>(tm, "normal-notes").unwrap_or(1);
                                    if a > 1 && a != n {
                                        d.tuplet = (a, n);
                                    }
                                }
                                d
                            }
                            None => Duration::nearest(
                                (dur * super::PPQ as i64 / divisions).max(1) as u32
                            ),
                        };
                        if rest
                            && child(e, "rest").and_then(|r| r.attribute("measure")) == Some("yes")
                        {
                            d = Duration::new(1);
                        }
                        if let Some(g) = grace {
                            if let Some(k) = key {
                                let s = string_fret.map(|(s, _)| s).unwrap_or(0);
                                graces.push((
                                    s,
                                    Grace {
                                        fret: string_fret.map(|(_, f)| f).unwrap_or(k),
                                        base: base_of(&text(e, "type")).unwrap_or(32).clamp(16, 64),
                                        dead: false,
                                        on_beat: g.attribute("slash") != Some("yes"),
                                        transition: 0,
                                    },
                                ));
                            }
                            continue;
                        }
                        if vi >= 2 {
                            if !chord {
                                pos += dur;
                            }
                            continue;
                        }
                        let voice = &mut voices[vi];
                        let at_div = start;
                        if !chord {
                            // A gap before it: rests.
                            let gap = at_div - voice.end;
                            if gap > 0 {
                                for r in
                                    Duration::fill((gap * super::PPQ as i64 / divisions) as u32)
                                {
                                    voice.beats.push(Beat::rest(r));
                                    voice.keys.push(Vec::new());
                                }
                            }
                            voice.beats.push(Beat::rest(d));
                            voice.keys.push(Vec::new());
                            voice.end = at_div + dur;
                            last_start = start;
                            last_voice = vi;
                            pos += dur;
                        }
                        let voice = &mut voices[if chord { last_voice } else { vi }];
                        if rest {
                            continue;
                        }
                        let Some(beat) = voice.beats.last_mut() else {
                            continue;
                        };
                        let Some(k) = key else { continue };
                        if let Some((s, f)) = string_fret {
                            tab_given = true;
                            note.string = s; // high-first for now
                            note.fret = f;
                        } else {
                            note.string = 0;
                            note.fret = k;
                        }
                        for (gs, g) in graces.drain(..) {
                            if string_fret.is_none_or(|(s, _)| s == gs) {
                                note.fx.grace = Some(g);
                            }
                        }
                        beat.notes.push(note);
                        voice.keys.last_mut().unwrap().push(k);
                    }
                    _ => {}
                }
            }
            let mut bar = Bar { voices: Vec::new() };
            let mut bar_keys = Vec::new();
            for (vi, v) in voices.into_iter().enumerate() {
                if vi == 0 || !v.beats.is_empty() {
                    bar.voices.push(v.beats);
                    bar_keys.push(v.keys);
                }
            }
            track.bars.push(bar);
            pending_keys.push(bar_keys);
        }
        // Strings: from the tuning, lowest line first.
        if let Some(mut t) = tuning {
            t.sort_by_key(|l| l.0);
            if !drums {
                track.strings = t.into_iter().map(|l| l.1).collect();
            }
        } else if drums {
            track.strings = DRUM_STRINGS.to_vec();
        }
        let n = track.strings.len() as u8;
        // Notes on strings: as written (string 1 the highest), or placed.
        for (bar, keys) in track.bars.iter_mut().zip(&pending_keys) {
            for (voice, vkeys) in bar.voices.iter_mut().zip(keys) {
                for (beat, bkeys) in voice.iter_mut().zip(vkeys) {
                    if drums {
                        for (i, note) in beat.notes.iter_mut().enumerate() {
                            note.string = i as u8;
                        }
                    } else if tab_given {
                        for note in beat.notes.iter_mut() {
                            note.string = n.saturating_sub(note.string.max(1));
                        }
                    } else {
                        let places = place(bkeys, &track.strings, track.capo);
                        for (note, p) in beat.notes.iter_mut().zip(places) {
                            match p {
                                Some((s, f)) => {
                                    note.string = s;
                                    note.fret = f;
                                }
                                None => note.string = u8::MAX,
                            }
                        }
                        beat.notes.retain(|n| n.string != u8::MAX);
                    }
                }
            }
        }
        tracks.push(track);
    }
    if tracks.is_empty() {
        return err("the score has no parts");
    }
    Ok(Document {
        info,
        tempo: tempo.unwrap_or(120.0),
        measures,
        tracks,
        format: "MusicXML".into(),
    })
}

/// Places the keys of a chord on the strings: each on its own string, as
/// low on the neck as it will go, lowest key on the lowest string.
pub(crate) fn place(keys: &[u8], strings: &[u8], capo: u8) -> Vec<Option<(u8, u8)>> {
    let mut order: Vec<usize> = (0..keys.len()).collect();
    order.sort_by_key(|&i| keys[i]);
    let mut used = vec![false; strings.len()];
    let mut out = vec![None; keys.len()];
    for i in order {
        let k = keys[i] as i32;
        let best = (0..strings.len())
            .filter(|&s| !used[s])
            .filter_map(|s| {
                let f = k - strings[s] as i32 - capo as i32;
                (0..=24).contains(&f).then_some((s, f))
            })
            .min_by_key(|&(s, f)| (f.max(0), std::cmp::Reverse(s)));
        if let Some((s, f)) = best {
            used[s] = true;
            out[i] = Some((s as u8, f as u8));
        }
    }
    out
}

// --------------------------------------------------------------- writing

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' => {}
            c => out.push(c),
        }
    }
    out
}

fn pitch(key: u8) -> (&'static str, i8, i32) {
    const STEPS: [(&str, i8); 12] = [
        ("C", 0),
        ("C", 1),
        ("D", 0),
        ("D", 1),
        ("E", 0),
        ("F", 0),
        ("F", 1),
        ("G", 0),
        ("G", 1),
        ("A", 0),
        ("A", 1),
        ("B", 0),
    ];
    let (step, alter) = STEPS[key as usize % 12];
    (step, alter, key as i32 / 12 - 1)
}

fn type_name(base: u8) -> &'static str {
    match base {
        1 => "whole",
        2 => "half",
        4 => "quarter",
        8 => "eighth",
        16 => "16th",
        32 => "32nd",
        _ => "64th",
    }
}

fn clef(strings: &[u8]) -> (&'static str, u8, i8) {
    let low = strings.iter().copied().min().unwrap_or(40);
    let high = strings.iter().copied().max().unwrap_or(64);
    if high <= 50 {
        ("F", 4, -1)
    } else if low >= 55 {
        ("G", 2, 0)
    } else {
        ("G", 2, -1)
    }
}

/// Writes a compressed MusicXML file (`.mxl`).
pub fn write_mxl(doc: &Document) -> Result<Vec<u8>> {
    use std::io::Write as _;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let e = |e: zip::result::ZipError| crate::song::Error(e.to_string());
        let io = |e: std::io::Error| crate::song::Error(e.to_string());
        z.start_file("mimetype", stored).map_err(e)?;
        z.write_all(b"application/vnd.recordare.musicxml")
            .map_err(io)?;
        z.start_file("META-INF/container.xml", deflated)
            .map_err(e)?;
        z.write_all(
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
                "<container>\n  <rootfiles>\n",
                "    <rootfile full-path=\"score.musicxml\" media-type=\"application/vnd.recordare.musicxml+xml\"/>\n",
                "  </rootfiles>\n</container>\n"
            )
            .as_bytes(),
        )
        .map_err(io)?;
        z.start_file("score.musicxml", deflated).map_err(e)?;
        z.write_all(write(doc).as_bytes()).map_err(io)?;
        z.finish().map_err(e)?;
    }
    Ok(buf.into_inner())
}

/// The document as a MusicXML 4.0 score.
pub fn write(doc: &Document) -> String {
    let mut x = String::new();
    x.push_str(concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n",
        "<!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" ",
        "\"http://www.musicxml.org/dtds/partwise.dtd\">\n",
        "<score-partwise version=\"4.0\">\n"
    ));
    let i = &doc.info;
    let title = escape(&i.title);
    let _ = writeln!(x, "  <work>\n    <work-title>{title}</work-title>\n  </work>\n  <movement-title>{title}</movement-title>");
    x.push_str("  <identification>\n");
    if !i.music.is_empty() || !i.artist.is_empty() {
        let c = if i.music.is_empty() {
            &i.artist
        } else {
            &i.music
        };
        let _ = writeln!(x, "    <creator type=\"composer\">{}</creator>", escape(c));
    }
    if !i.words.is_empty() {
        let _ = writeln!(
            x,
            "    <creator type=\"lyricist\">{}</creator>",
            escape(&i.words)
        );
    }
    if !i.tab_by.is_empty() {
        let _ = writeln!(
            x,
            "    <creator type=\"arranger\">{}</creator>",
            escape(&i.tab_by)
        );
    }
    if !i.copyright.is_empty() {
        let _ = writeln!(x, "    <rights>{}</rights>", escape(&i.copyright));
    }
    x.push_str(
        "    <encoding>\n      <software>Tabby</software>\n    </encoding>\n  </identification>\n",
    );
    x.push_str("  <part-list>\n");
    let chans = super::perform::channels(doc);
    for (k, t) in doc.tracks.iter().enumerate() {
        let id = k + 1;
        let name = escape(&t.name);
        let _ = write!(
            x,
            concat!(
                "    <score-part id=\"P{id}\">\n",
                "      <part-name>{name}</part-name>\n",
                "      <score-instrument id=\"P{id}-I1\">\n",
                "        <instrument-name>{name}</instrument-name>\n",
                "      </score-instrument>\n",
                "      <midi-instrument id=\"P{id}-I1\">\n",
                "        <midi-channel>{ch}</midi-channel>\n",
                "        <midi-program>{prog}</midi-program>\n",
                "        <volume>{vol}</volume>\n",
                "        <pan>{pan}</pan>\n",
                "      </midi-instrument>\n",
                "    </score-part>\n"
            ),
            id = id,
            name = name,
            ch = chans[k] + 1,
            prog = t.program as u32 + 1,
            vol = (t.volume as u32 * 100 / 127),
            pan = ((t.pan as i32 - 64) * 90 / 64),
        );
    }
    x.push_str("  </part-list>\n");
    for (k, t) in doc.tracks.iter().enumerate() {
        write_part(&mut x, doc, t, k + 1);
    }
    x.push_str("</score-partwise>\n");
    x
}

/// For each voice's beats in order through the song: which of its notes
/// are tied on into the next beat (by string).
fn tie_outs(t: &Track, v: usize) -> Vec<Vec<Vec<u8>>> {
    let flat: Vec<(usize, usize)> = t
        .bars
        .iter()
        .enumerate()
        .flat_map(|(bi, b)| (0..b.voice(v).len()).map(move |k| (bi, k)))
        .collect();
    let mut out: Vec<Vec<Vec<u8>>> = t
        .bars
        .iter()
        .map(|b| vec![Vec::new(); b.voice(v).len()])
        .collect();
    for w in flat.windows(2) {
        let (a, b) = (w[0], w[1]);
        let next = &t.bars[b.0].voice(v)[b.1];
        for n in next.notes.iter().filter(|n| n.tie) {
            out[a.0][a.1].push(n.string);
        }
    }
    out
}

#[allow(clippy::needless_range_loop)]
fn write_part(x: &mut String, doc: &Document, t: &Track, id: usize) {
    let _ = writeln!(x, "  <part id=\"P{id}\">");
    let strings = t.strings.len();
    let ties: Vec<Vec<Vec<Vec<u8>>>> = (0..2).map(|v| tie_outs(t, v)).collect();
    let mut last_sig = None;
    let mut last_key = None;
    let staves = if t.drums { 1 } else { 2 };
    for (bi, (head, bar)) in doc.measures.iter().zip(&t.bars).enumerate() {
        let _ = writeln!(x, "    <measure number=\"{}\">", bi + 1);
        if head.repeat_open || head.endings != 0 {
            x.push_str("      <barline location=\"left\">\n");
            if head.repeat_open {
                x.push_str("        <repeat direction=\"forward\"/>\n");
            }
            if head.endings != 0 {
                let nums: Vec<String> = (0..32)
                    .filter(|b| head.endings & (1 << b) != 0)
                    .map(|b| (b + 1).to_string())
                    .collect();
                let _ = writeln!(
                    x,
                    "        <ending number=\"{}\" type=\"start\"/>",
                    nums.join(", ")
                );
            }
            x.push_str("      </barline>\n");
        }
        let new_sig = last_sig != Some(head.sig);
        let new_key = last_key != Some((head.key, head.minor));
        if bi == 0 || new_sig || new_key {
            x.push_str("      <attributes>\n");
            if bi == 0 {
                let _ = writeln!(x, "        <divisions>{}</divisions>", super::PPQ);
            }
            if new_key {
                let _ = writeln!(
                    x,
                    "        <key>\n          <fifths>{}</fifths>\n          <mode>{}</mode>\n        </key>",
                    head.key,
                    if head.minor { "minor" } else { "major" }
                );
                last_key = Some((head.key, head.minor));
            }
            if new_sig {
                let _ = writeln!(
                    x,
                    "        <time>\n          <beats>{}</beats>\n          <beat-type>{}</beat-type>\n        </time>",
                    head.sig.0, head.sig.1
                );
                last_sig = Some(head.sig);
            }
            if bi == 0 {
                if t.drums {
                    x.push_str(
                        "        <clef>\n          <sign>percussion</sign>\n        </clef>\n",
                    );
                } else {
                    let (sign, line, octave) = clef(&t.strings);
                    x.push_str("        <staves>2</staves>\n");
                    let _ = write!(x, "        <clef number=\"1\">\n          <sign>{sign}</sign>\n          <line>{line}</line>\n");
                    if octave != 0 {
                        let _ = writeln!(
                            x,
                            "          <clef-octave-change>{octave}</clef-octave-change>"
                        );
                    }
                    x.push_str("        </clef>\n");
                    x.push_str("        <clef number=\"2\">\n          <sign>TAB</sign>\n          <line>5</line>\n        </clef>\n");
                    let _ = writeln!(x, "        <staff-details number=\"2\">\n          <staff-lines>{strings}</staff-lines>");
                    for (line, &k) in t.strings.iter().enumerate() {
                        let (step, alter, octave) = pitch(k);
                        let _ = write!(x, "          <staff-tuning line=\"{}\">\n            <tuning-step>{step}</tuning-step>\n", line + 1);
                        if alter != 0 {
                            let _ = writeln!(x, "            <tuning-alter>{alter}</tuning-alter>");
                        }
                        let _ = writeln!(x, "            <tuning-octave>{octave}</tuning-octave>\n          </staff-tuning>");
                    }
                    if t.capo > 0 {
                        let _ = writeln!(x, "          <capo>{}</capo>", t.capo);
                    }
                    x.push_str("        </staff-details>\n");
                }
            }
            x.push_str("      </attributes>\n");
        }
        if let Some(m) = &head.marker {
            let _ = write!(
                x,
                "      <direction placement=\"above\">\n        <direction-type>\n          <rehearsal>{}</rehearsal>\n        </direction-type>\n      </direction>\n",
                escape(m)
            );
        }
        let bpm = if bi == 0 {
            Some(head.tempo.unwrap_or(doc.tempo))
        } else {
            head.tempo
        };
        if let Some(bpm) = bpm {
            let bpm = (bpm * 100.0).round() / 100.0;
            let _ = write!(
                x,
                concat!(
                    "      <direction placement=\"above\">\n",
                    "        <direction-type>\n",
                    "          <metronome>\n",
                    "            <beat-unit>quarter</beat-unit>\n",
                    "            <per-minute>{shown}</per-minute>\n",
                    "          </metronome>\n",
                    "        </direction-type>\n",
                    "        <sound tempo=\"{bpm}\"/>\n",
                    "      </direction>\n"
                ),
                shown = bpm.round(),
                bpm = bpm,
            );
        }
        let ticks = head.ticks();
        for staff in 1..=staves {
            let mut first_in_staff = true;
            for v in 0..bar.voices.len().min(2) {
                let beats = bar.voice(v);
                if beats.is_empty() {
                    continue;
                }
                if !first_in_staff {
                    let _ = writeln!(
                        x,
                        "      <backup>\n        <duration>{}</duration>\n      </backup>",
                        bar.voice_ticks(v - 1).min(ticks)
                    );
                }
                if first_in_staff && staff == 2 {
                    let _ = writeln!(
                        x,
                        "      <backup>\n        <duration>{}</duration>\n      </backup>",
                        bar.voice_ticks(bar.voices.len().min(2) - 1).min(ticks)
                    );
                }
                first_in_staff = false;
                let voice = v as u32 + 1 + (staff as u32 - 1) * 4;
                let mut in_tuplet = false;
                for (k, b) in beats.iter().enumerate() {
                    let next_tuplet = beats
                        .get(k + 1)
                        .is_some_and(|n| n.dur.tuplet == b.dur.tuplet);
                    let tstart = b.dur.is_tuplet() && !in_tuplet;
                    in_tuplet = b.dur.is_tuplet() && next_tuplet;
                    let tstop = b.dur.is_tuplet() && !in_tuplet;
                    write_beat(
                        x,
                        t,
                        b,
                        staff,
                        voice,
                        strings,
                        &ties[v][bi][k],
                        tstart,
                        tstop,
                    );
                }
            }
        }
        if head.repeat_close > 0 || (head.endings != 0 && bi + 1 < doc.measures.len()) {
            x.push_str(
                "      <barline location=\"right\">\n        <bar-style>light-heavy</bar-style>\n",
            );
            if head.endings != 0 {
                let nums: Vec<String> = (0..32)
                    .filter(|b| head.endings & (1 << b) != 0)
                    .map(|b| (b + 1).to_string())
                    .collect();
                let _ = writeln!(
                    x,
                    "        <ending number=\"{}\" type=\"{}\"/>",
                    nums.join(", "),
                    if head.repeat_close > 0 {
                        "stop"
                    } else {
                        "discontinue"
                    }
                );
            }
            if head.repeat_close > 0 {
                let _ = writeln!(
                    x,
                    "        <repeat direction=\"backward\" times=\"{}\"/>",
                    head.repeat_close as u32 + 1
                );
            }
            x.push_str("      </barline>\n");
        }
        x.push_str("    </measure>\n");
    }
    x.push_str("  </part>\n");
}

#[allow(clippy::too_many_arguments)]
fn write_beat(
    x: &mut String,
    t: &Track,
    b: &Beat,
    staff: u8,
    voice: u32,
    strings: usize,
    ties_out: &[u8],
    tstart: bool,
    tstop: bool,
) {
    let d = b.dur;
    let common = |x: &mut String, tie_in: bool, tie_out: bool| {
        let _ = writeln!(x, "        <duration>{}</duration>", d.ticks());
        if tie_in {
            x.push_str("        <tie type=\"stop\"/>\n");
        }
        if tie_out {
            x.push_str("        <tie type=\"start\"/>\n");
        }
        let _ = writeln!(x, "        <voice>{voice}</voice>");
        let _ = writeln!(x, "        <type>{}</type>", type_name(d.base));
        for _ in 0..d.dots {
            x.push_str("        <dot/>\n");
        }
        if d.is_tuplet() {
            let _ = writeln!(
                x,
                "        <time-modification>\n          <actual-notes>{}</actual-notes>\n          <normal-notes>{}</normal-notes>\n        </time-modification>",
                d.tuplet.0, d.tuplet.1
            );
        }
        if !t.drums {
            let _ = writeln!(x, "        <staff>{staff}</staff>");
        }
    };
    let tuplet = |x: &mut String| {
        if tstart {
            x.push_str("          <tuplet type=\"start\" bracket=\"yes\"/>\n");
        }
        if tstop {
            x.push_str("          <tuplet type=\"stop\"/>\n");
        }
    };
    if b.notes.is_empty() {
        x.push_str("      <note>\n        <rest/>\n");
        common(x, false, false);
        if tstart || tstop {
            x.push_str("        <notations>\n");
            tuplet(x);
            x.push_str("        </notations>\n");
        }
        x.push_str("      </note>\n");
        return;
    }
    let mut notes: Vec<&Note> = b.notes.iter().collect();
    notes.sort_by_key(|n| std::cmp::Reverse(t.key_of(n)));
    // Grace notes first.
    for n in &notes {
        if let Some(g) = n.fx.grace {
            let key = (t.key_of(n) as i32 - n.fret as i32 + g.fret as i32).clamp(0, 127) as u8;
            let (step, alter, octave) = pitch(key);
            x.push_str("      <note>\n");
            let _ = writeln!(
                x,
                "        <grace{}/>",
                if g.on_beat { "" } else { " slash=\"yes\"" }
            );
            let _ = write!(x, "        <pitch>\n          <step>{step}</step>\n");
            if alter != 0 {
                let _ = writeln!(x, "          <alter>{alter}</alter>");
            }
            let _ = writeln!(x, "          <octave>{octave}</octave>\n        </pitch>");
            let _ = writeln!(
                x,
                "        <voice>{voice}</voice>\n        <type>{}</type>",
                type_name(g.base)
            );
            if !t.drums {
                let _ = writeln!(x, "        <staff>{staff}</staff>");
            }
            if staff == 2 {
                let _ = writeln!(
                    x,
                    "        <notations>\n          <technical>\n            <string>{}</string>\n            <fret>{}</fret>\n          </technical>\n        </notations>",
                    strings - n.string as usize,
                    g.fret
                );
            }
            x.push_str("      </note>\n");
        }
    }
    for (i, n) in notes.iter().enumerate() {
        let f = &n.fx;
        let tie_out = ties_out.contains(&n.string);
        x.push_str("      <note");
        if n.velocity != FORTE {
            let _ = write!(x, " dynamics=\"{:.0}\"", n.velocity as f64 / 0.9);
        }
        x.push_str(">\n");
        if i > 0 {
            x.push_str("        <chord/>\n");
        }
        let key = t.key_of(n);
        let (step, alter, octave) = pitch(key);
        let _ = write!(x, "        <pitch>\n          <step>{step}</step>\n");
        if alter != 0 {
            let _ = writeln!(x, "          <alter>{alter}</alter>");
        }
        let _ = writeln!(x, "          <octave>{octave}</octave>\n        </pitch>");
        common(x, n.tie, tie_out);
        if f.dead {
            x.push_str("        <notehead>x</notehead>\n");
        } else if f.ghost {
            x.push_str("        <notehead parentheses=\"yes\">normal</notehead>\n");
        }
        x.push_str("        <notations>\n");
        if n.tie {
            x.push_str("          <tied type=\"stop\"/>\n");
        }
        if tie_out {
            x.push_str("          <tied type=\"start\"/>\n");
        }
        if i == 0 {
            tuplet(x);
        }
        if matches!(f.slide, Slide::Shift | Slide::Legato) {
            x.push_str("          <slide type=\"start\" line-type=\"solid\"/>\n");
        }
        if f.accent || f.heavy_accent || f.staccato {
            x.push_str("          <articulations>\n");
            if f.accent {
                x.push_str("            <accent/>\n");
            }
            if f.heavy_accent {
                x.push_str("            <strong-accent/>\n");
            }
            if f.staccato {
                x.push_str("            <staccato/>\n");
            }
            x.push_str("          </articulations>\n");
        }
        if f.trill.is_some() || f.vibrato || f.tremolo.is_some() {
            x.push_str("          <ornaments>\n");
            if f.trill.is_some() {
                x.push_str("            <trill-mark/>\n");
            }
            if f.vibrato {
                x.push_str("            <wavy-line type=\"start\"/>\n");
            }
            if let Some(tr) = f.tremolo {
                let marks = match tr {
                    8 => 1,
                    32 => 3,
                    _ => 2,
                };
                let _ = writeln!(x, "            <tremolo type=\"single\">{marks}</tremolo>");
            }
            x.push_str("          </ornaments>\n");
        }
        let technical = staff == 2
            || f.hammer
            || f.bend.is_some()
            || f.harmonic != Harmonic::None
            || f.palm_mute;
        if technical && !t.drums {
            x.push_str("          <technical>\n");
            if f.hammer {
                x.push_str("            <hammer-on type=\"start\">H</hammer-on>\n");
            }
            if f.harmonic != Harmonic::None {
                if f.harmonic == Harmonic::Natural {
                    x.push_str("            <harmonic><natural/></harmonic>\n");
                } else {
                    x.push_str("            <harmonic><artificial/></harmonic>\n");
                }
            }
            if let Some(bend) = &f.bend {
                let _ = writeln!(x, "            <bend>\n              <bend-alter>{}</bend-alter>\n            </bend>", bend.peak() as f64 / 50.0);
            }
            if f.palm_mute {
                x.push_str("            <other-technical>P.M.</other-technical>\n");
            }
            if staff == 2 {
                let _ = writeln!(
                    x,
                    "            <string>{}</string>\n            <fret>{}</fret>",
                    strings - n.string as usize,
                    n.fret
                );
            }
            x.push_str("          </technical>\n");
        }
        x.push_str("        </notations>\n");
        x.push_str("      </note>\n");
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn round_trips() {
        let mut d = Document::new();
        d.info.title = "A & B".into();
        d.measures[0].key = -3;
        d.measures[1].repeat_open = true;
        d.measures[2].repeat_close = 1;
        d.measures[2].endings = 1;
        d.measures[3].endings = 2;
        d.measures[4].tempo = Some(150.0);
        d.measures[5].sig = (3, 4);
        d.tracks[0].capo = 2;
        let mut a = Note::new(5, 5);
        a.fx.hammer = true;
        let mut b = Note::new(5, 7);
        b.fx.bend = Some(Bend::up(100));
        let mut c = Note::new(0, 3);
        c.tie = true;
        d.tracks[0].bars[0].voices[0] = vec![
            Beat {
                dur: Duration::new(8),
                notes: vec![a],
                ..Default::default()
            },
            Beat {
                dur: Duration::new(8),
                notes: vec![b],
                ..Default::default()
            },
            Beat {
                dur: Duration::new(8).tuplet(3, 2),
                notes: vec![Note::new(0, 3), Note::new(2, 2)],
                ..Default::default()
            },
            Beat {
                dur: Duration::new(8).tuplet(3, 2),
                notes: vec![c],
                ..Default::default()
            },
            Beat::rest(Duration::new(8).tuplet(3, 2)),
            Beat::rest(Duration::new(2)),
        ];
        d.normalize();
        let x = write(&d, "a.musicxml").unwrap();
        let back = read("a.musicxml", &x).unwrap();
        assert_eq!(back.info.title, "A & B");
        assert_eq!(back.measures, d.measures);
        assert_eq!(back.tracks[0].strings, d.tracks[0].strings);
        assert_eq!(back.tracks[0].capo, 2);
        assert_eq!(back.tracks[0].bars[0], d.tracks[0].bars[0]);
        let mxl = write(&d, "a.mxl").unwrap();
        assert_eq!(
            read("a.mxl", &mxl).unwrap().tracks[0].bars,
            back.tracks[0].bars
        );
    }

    #[test]
    fn places_notes_without_tab() {
        let p = super::place(&[40, 52, 64], &STANDARD, 0);
        assert_eq!(p, vec![Some((0, 0)), Some((2, 2)), Some((5, 0))]);
    }
}
