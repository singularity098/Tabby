//! Guitar Pro 6 to 8 scores (GPIF, Guitar Pro's XML) read into a
//! [`Document`]: `.gp` files are a zip holding it, `.gpx` files a file
//! system of their own ([`super::gpx`]).
//!
//! The score is kept as lists that refer to each other by number: each bar
//! of the master track names a bar for each staff, each bar its voices,
//! each voice its beats, each beat its notes and its rhythm.

use std::collections::HashMap;

use roxmltree::Node;

use super::{
    Bar, Beat, Bend, Document, Duration, Grace, Harmonic, Info, MeasureHead, Note, Slide, Stroke,
    Technique, Track, DRUM_STRINGS, FORTE,
};
use crate::song::{err, Result};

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

fn numbers(s: &str) -> Vec<i64> {
    s.split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect()
}

fn by_id<'a, 'i>(gpif: Node<'a, 'i>, list: &str) -> HashMap<i64, Node<'a, 'i>> {
    child(gpif, list)
        .map(|l| {
            l.children()
                .filter(|c| c.is_element())
                .filter_map(|c| Some((c.attribute("id")?.parse().ok()?, c)))
                .collect()
        })
        .unwrap_or_default()
}

/// A `<Property name="...">` among `props`.
fn prop<'a, 'i>(props: Option<Node<'a, 'i>>, name: &str) -> Option<Node<'a, 'i>> {
    props?
        .children()
        .find(|p| p.has_tag_name("Property") && p.attribute("name") == Some(name))
}

/// The text of a property's first element.
fn prop_text(props: Option<Node>, name: &str) -> Option<String> {
    prop(props, name)?
        .children()
        .find(|c| c.is_element())
        .map(|c| c.text().unwrap_or("").trim().to_string())
}

fn prop_num(props: Option<Node>, name: &str) -> Option<f64> {
    prop_text(props, name)?.parse().ok()
}

fn prop_on(props: Option<Node>, name: &str) -> bool {
    prop(props, name).is_some_and(|p| {
        p.children()
            .find(|c| c.is_element())
            .is_none_or(|c| !c.has_tag_name("Enable") || c.text().unwrap_or("").trim() != "false")
    })
}

fn duration(r: Node) -> Duration {
    let base = match text(r, "NoteValue").as_str() {
        "Long" | "DoubleWhole" | "Whole" => 1,
        "Half" => 2,
        "Quarter" => 4,
        "Eighth" => 8,
        "16th" => 16,
        "32nd" => 32,
        "64th" | "128th" | "256th" => 64,
        _ => 4,
    };
    let mut d = Duration::new(base);
    d.dots = child(r, "AugmentationDot")
        .and_then(|d| d.attribute("count")?.parse::<u8>().ok())
        .unwrap_or(0)
        .min(2);
    if let Some(t) = child(r, "PrimaryTuplet") {
        let num = t
            .attribute("num")
            .and_then(|n| n.parse::<u8>().ok())
            .unwrap_or(1);
        let den = t.attribute("den").and_then(|n| n.parse::<u8>().ok());
        if num > 1 {
            d.tuplet = match den {
                Some(m) if m > 0 => (num, m),
                _ => Duration::tuplet_of(num),
            };
        }
    }
    d
}

fn velocity(dynamic: &str) -> u8 {
    match dynamic {
        "PPP" => 15,
        "PP" => 31,
        "P" => 47,
        "MP" => 63,
        "MF" => 79,
        "FF" => 111,
        "FFF" => 127,
        _ => FORTE,
    }
}

/// A bend from a note's or beat's properties (`Bend` or `WhammyBar`).
fn bend(props: Option<Node>, prefix: &str) -> Option<Bend> {
    let v = |name: &str| prop_num(props, &format!("{prefix}{name}"));
    let origin = v("OriginValue").unwrap_or(0.0);
    let dest = v("DestinationValue").unwrap_or(origin);
    let middle = v("MiddleValue");
    let pos = |name: &str, default: f64| {
        (v(name).unwrap_or(default).clamp(0.0, 100.0) * 0.6).round() as u8
    };
    let val = |x: f64| x.round().clamp(-1200.0, 1200.0) as i16;
    let mut points = vec![(pos("OriginOffset", 0.0), val(origin))];
    if let Some(m) = middle {
        let m1 = pos("MiddleOffset1", 50.0);
        let m2 = pos("MiddleOffset2", 50.0).max(m1);
        points.push((m1, val(m)));
        if m2 > m1 {
            points.push((m2, val(m)));
        }
    }
    points.push((pos("DestinationOffset", 100.0), val(dest)));
    points.sort_by_key(|p| p.0);
    if points[0].0 > 0 {
        points.insert(0, (0, points[0].1));
    }
    if points.last().unwrap().0 < 60 {
        let last = points.last().unwrap().1;
        points.push((60, last));
    }
    Some(Bend { points })
}

/// Reads a Guitar Pro 7 or 8 file.
pub fn read_gp(data: &[u8]) -> Result<Document> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))
        .or_else(|_| err("not a Guitar Pro 7 file"))?;
    let mut f = zip
        .by_name("Content/score.gpif")
        .or_else(|_| err("no score in the Guitar Pro file"))?;
    let mut xml = Vec::new();
    std::io::Read::read_to_end(&mut f, &mut xml)
        .or_else(|e| err(format!("can't read the score: {e}")))?;
    read_gpif(&xml, "Guitar Pro 7")
}

/// Reads a score in GPIF.
pub fn read_gpif(xml: &[u8], format: &str) -> Result<Document> {
    let xml = String::from_utf8_lossy(xml);
    let parsed = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}'))
        .or_else(|e| err(format!("the score isn't valid XML: {e}")))?;
    let gpif = parsed.root_element();
    if !gpif.has_tag_name("GPIF") {
        return err("not a Guitar Pro score");
    }
    let mut info = Info::default();
    if let Some(s) = child(gpif, "Score") {
        info.title = text(s, "Title");
        info.subtitle = text(s, "SubTitle");
        info.artist = text(s, "Artist");
        info.album = text(s, "Album");
        info.words = text(s, "Words");
        info.music = text(s, "Music");
        info.copyright = text(s, "Copyright");
        info.tab_by = text(s, "Tabber");
        info.instructions = text(s, "Instructions");
        info.notice = text(s, "Notices");
    }

    let mut tempos: Vec<(usize, f64, f64)> = Vec::new();
    if let Some(autos) = child(gpif, "MasterTrack").and_then(|m| child(m, "Automations")) {
        for a in autos.children().filter(|a| a.has_tag_name("Automation")) {
            if text(a, "Type") != "Tempo" {
                continue;
            }
            let v: Vec<f64> = text(a, "Value")
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            let Some(&bpm) = v.first() else { continue };
            let per = match v.get(1).map(|&r| r as i32) {
                Some(1) => 0.5,
                Some(3) => 1.5,
                Some(4) => 2.0,
                Some(5) => 3.0,
                _ => 1.0,
            };
            let bar = text(a, "Bar").parse::<usize>().unwrap_or(0);
            let at = text(a, "Position").parse::<f64>().unwrap_or(0.0);
            tempos.push((bar, at, bpm * per));
        }
    }

    let mut tracks: Vec<Track> = Vec::new();
    let mut staves: Vec<usize> = Vec::new();
    let mut kits: Vec<Vec<u8>> = Vec::new();
    if let Some(list) = child(gpif, "Tracks") {
        for (i, t) in list
            .children()
            .filter(|t| t.has_tag_name("Track"))
            .enumerate()
        {
            let tuning = t
                .descendants()
                .filter(|p| p.has_tag_name("Property") && p.attribute("name") == Some("Tuning"))
                .find_map(|p| child(p, "Pitches"))
                .map(|p| numbers(p.text().unwrap_or("")))
                .unwrap_or_default();
            let capo = t
                .descendants()
                .filter(|p| p.has_tag_name("Property") && p.attribute("name") == Some("CapoFret"))
                .find_map(|p| child(p, "Fret")?.text()?.trim().parse::<i64>().ok())
                .unwrap_or(0);
            let frets = t
                .descendants()
                .filter(|p| p.has_tag_name("Property") && p.attribute("name") == Some("FretCount"))
                .find_map(|p| child(p, "Number")?.text()?.trim().parse::<i64>().ok())
                .unwrap_or(24);
            let program = t
                .descendants()
                .find(|n| n.has_tag_name("Program"))
                .and_then(|n| n.text()?.trim().parse::<i64>().ok())
                .unwrap_or(25);
            let channel = t
                .descendants()
                .find(|n| n.has_tag_name("PrimaryChannel"))
                .and_then(|n| n.text()?.trim().parse::<i64>().ok());
            let kit_type = t
                .descendants()
                .find(|n| n.has_tag_name("InstrumentSet"))
                .map(|s| text(s, "Type"))
                .unwrap_or_default();
            let drums = channel == Some(9)
                || kit_type.eq_ignore_ascii_case("drumKit")
                || child(t, "Instrument")
                    .and_then(|n| n.attribute("ref"))
                    .is_some_and(|r| r.to_ascii_lowercase().contains("drum"));
            let kit: Vec<u8> = t
                .descendants()
                .filter(|n| n.has_tag_name("Articulation"))
                .map(|a| {
                    text(a, "OutputMidiNumber")
                        .parse::<i64>()
                        .unwrap_or(0)
                        .clamp(0, 127) as u8
                })
                .collect();
            let color = numbers(&text(t, "Color"));
            let name = text(t, "Name");
            staves.push(
                child(t, "Staves")
                    .map(|s| s.children().filter(|c| c.has_tag_name("Staff")).count())
                    .unwrap_or(1)
                    .max(1),
            );
            kits.push(kit);
            let mut track = Track::guitar(if name.is_empty() {
                format!("Track {}", i + 1)
            } else {
                name
            });
            track.program = program.clamp(0, 127) as u8;
            track.drums = drums;
            track.strings = if drums {
                DRUM_STRINGS.to_vec()
            } else if tuning.is_empty() {
                super::STANDARD.to_vec()
            } else {
                tuning.iter().map(|&k| k.clamp(0, 127) as u8).collect()
            };
            track.capo = capo.clamp(0, 24) as u8;
            track.frets = frets.clamp(12, 36) as u8;
            if color.len() >= 3 {
                track.color = (color[0] as u8, color[1] as u8, color[2] as u8);
            }
            tracks.push(track);
        }
    }
    if tracks.is_empty() {
        return err("the score has no tracks");
    }

    let bars = by_id(gpif, "Bars");
    let voices = by_id(gpif, "Voices");
    let beats = by_id(gpif, "Beats");
    let notes_by_id = by_id(gpif, "Notes");
    let rhythms = by_id(gpif, "Rhythms");

    let masters: Vec<Node> = child(gpif, "MasterBars")
        .map(|m| {
            m.children()
                .filter(|c| c.has_tag_name("MasterBar"))
                .collect()
        })
        .unwrap_or_default();
    // Whether strings count from the lowest (as they should) or the
    // highest: checked against the notes' MIDI numbers where they have both.
    let (mut low_first, mut high_first) = (0, 0);
    let mut measures: Vec<MeasureHead> = Vec::new();
    for mb in &masters {
        let (num, den) = text(*mb, "Time")
            .split_once('/')
            .and_then(|(a, b)| Some((a.trim().parse::<u8>().ok()?, b.trim().parse::<u8>().ok()?)))
            .unwrap_or((4, 4));
        let mut m = MeasureHead::new((num.clamp(1, 32), den.clamp(1, 32)));
        if let Some(r) = child(*mb, "Repeat") {
            m.repeat_open = r.attribute("start") == Some("true");
            if r.attribute("end") == Some("true") {
                let count = r
                    .attribute("count")
                    .and_then(|c| c.parse::<u32>().ok())
                    .unwrap_or(2);
                m.repeat_close = (count.clamp(2, 33) - 1) as u8;
            }
        }
        for e in numbers(&text(*mb, "AlternateEndings")) {
            if (1..=32).contains(&e) {
                m.endings |= 1 << (e - 1);
            }
        }
        if let Some(k) = child(*mb, "Key") {
            m.key = text(k, "AccidentalCount")
                .parse::<i8>()
                .unwrap_or(0)
                .clamp(-7, 7);
            m.minor = text(k, "Mode").eq_ignore_ascii_case("minor");
        }
        if let Some(s) = child(*mb, "Section") {
            let t = text(s, "Text");
            let l = text(s, "Letter");
            let name = if t.is_empty() { l } else { t };
            if !name.is_empty() {
                m.marker = Some(name);
            }
        }
        m.swing = text(*mb, "TripletFeel").starts_with("Triplet8");

        let bar_ids = numbers(&text(*mb, "Bars"));
        let mut staff = 0;
        for (ti, track) in tracks.iter_mut().enumerate() {
            let mut bar_out = Bar { voices: Vec::new() };
            for st in 0..staves[ti] {
                let bar = bar_ids.get(staff).and_then(|id| bars.get(id));
                staff += 1;
                // Only the first staff of a track is kept.
                if st > 0 {
                    continue;
                }
                let Some(bar) = bar else { continue };
                for vid in numbers(&text(*bar, "Voices")).into_iter().take(2) {
                    let mut voice_out: Vec<Beat> = Vec::new();
                    let voice = if vid >= 0 { voices.get(&vid) } else { None };
                    let Some(voice) = voice else {
                        bar_out.voices.push(voice_out);
                        continue;
                    };
                    // Grace notes waiting for the beat they lead to.
                    let mut graces: Vec<(u8, Grace)> = Vec::new();
                    for bid in numbers(&text(*voice, "Beats")) {
                        let Some(beat) = beats.get(&bid) else {
                            continue;
                        };
                        let dur = child(*beat, "Rhythm")
                            .and_then(|r| r.attribute("ref")?.parse::<i64>().ok())
                            .and_then(|r| rhythms.get(&r))
                            .map_or(Duration::new(4), |r| duration(*r));
                        let vel = velocity(&text(*beat, "Dynamic"));
                        let bprops = child(*beat, "Properties");
                        let grace = text(*beat, "GraceNotes");
                        let mut out = Beat::rest(dur);
                        let free = text(*beat, "FreeText");
                        if !free.is_empty() {
                            out.text = Some(free);
                        }
                        out.fx.fade_in = text(*beat, "Fadding") == "FadeIn";
                        out.fx.stroke = match prop_text(bprops, "Brush").as_deref() {
                            Some("Down") => Stroke::Down,
                            Some("Up") => Stroke::Up,
                            _ => Stroke::None,
                        };
                        out.fx.pick = match prop_text(bprops, "PickStroke").as_deref() {
                            Some("Down") => 1,
                            Some("Up") => 2,
                            _ => 0,
                        };
                        if prop_on(bprops, "Slapped") {
                            out.fx.technique = Technique::Slap;
                        } else if prop_on(bprops, "Popped") {
                            out.fx.technique = Technique::Pop;
                        }
                        if prop_on(bprops, "WhammyBar") {
                            out.fx.tremolo_bar = bend(bprops, "WhammyBar");
                        }
                        let tremolo = match text(*beat, "Tremolo").as_str() {
                            "1/2" => Some(8),
                            "1/4" => Some(16),
                            "1/8" => Some(32),
                            _ => None,
                        };
                        let mut drum_string = 0u8;
                        for nid in numbers(&text(*beat, "Notes")) {
                            let Some(note) = notes_by_id.get(&nid) else {
                                continue;
                            };
                            let props = child(*note, "Properties");
                            let int = |name: &str| prop_num(props, name).map(|v| v as i64);
                            let midi = int("Midi").map(|k| k.clamp(0, 127) as u8);
                            let mut n = Note::new(0, 0);
                            n.velocity = vel;
                            if track.drums {
                                let art =
                                    text(*note, "InstrumentArticulation").parse::<usize>().ok();
                                let Some(k) = midi
                                    .or_else(|| art.and_then(|a| kits[ti].get(a).copied()))
                                    .or_else(|| {
                                        // Guitar Pro 6: element and variation.
                                        int("Element").map(|e| match e {
                                            0 => 36,
                                            1 => 38,
                                            2 => 42,
                                            3 => 46,
                                            _ => 49,
                                        })
                                    })
                                else {
                                    continue;
                                };
                                n.fret = k;
                                n.string = drum_string;
                                drum_string += 1;
                            } else {
                                let ns = track.strings.len() as i64;
                                let (Some(s), Some(f)) = (int("String"), int("Fret")) else {
                                    continue;
                                };
                                if !(0..ns).contains(&s) || f < 0 {
                                    continue;
                                }
                                let open = |i: i64| {
                                    track.strings[i as usize] as i64 + track.capo as i64 + f
                                };
                                if let Some(k) = midi {
                                    if open(s) == k as i64 {
                                        low_first += 1;
                                    } else if open(ns - 1 - s) == k as i64 {
                                        high_first += 1;
                                    }
                                }
                                n.string = s as u8;
                                n.fret = f.min(99) as u8;
                            }
                            n.tie = child(*note, "Tie")
                                .is_some_and(|t| t.attribute("destination") == Some("true"));
                            n.fx.dead = prop_on(props, "Muted");
                            n.fx.palm_mute = prop_on(props, "PalmMuted");
                            n.fx.ghost = text(*note, "AntiAccent") == "Normal";
                            n.fx.let_ring = child(*note, "LetRing").is_some();
                            n.fx.vibrato = child(*note, "Vibrato").is_some();
                            let accent = text(*note, "Accent").parse::<u32>().unwrap_or(0);
                            n.fx.staccato = accent & 1 != 0;
                            n.fx.heavy_accent = accent & 4 != 0;
                            n.fx.accent = accent & 8 != 0;
                            n.fx.hammer = prop_on(props, "HopoOrigin");
                            if let Some(flags) = int("Slide") {
                                n.fx.slide = if flags & 2 != 0 {
                                    Slide::Legato
                                } else if flags & 1 != 0 {
                                    Slide::Shift
                                } else if flags & 4 != 0 {
                                    Slide::OutDown
                                } else if flags & 8 != 0 {
                                    Slide::OutUp
                                } else if flags & 16 != 0 {
                                    Slide::InBelow
                                } else if flags & 32 != 0 {
                                    Slide::InAbove
                                } else {
                                    Slide::None
                                };
                            }
                            if let Some(h) = prop_text(props, "HarmonicType") {
                                n.fx.harmonic = match h.as_str() {
                                    "Natural" => Harmonic::Natural,
                                    "Artificial" => Harmonic::Artificial,
                                    "Pinch" => Harmonic::Pinch,
                                    "Tap" => Harmonic::Tapped,
                                    "Semi" => Harmonic::Semi,
                                    "Feedback" => Harmonic::Pinch,
                                    _ => Harmonic::None,
                                };
                            }
                            if prop_on(props, "Bended") {
                                n.fx.bend = bend(props, "Bend");
                            }
                            if let Ok(t) = text(*note, "Trill").parse::<i64>() {
                                // The trill's other note, as a MIDI key.
                                let base_key = track.key_of(&n) as i64;
                                let fret = n.fret as i64 + (t - base_key);
                                if (0..=99).contains(&fret) {
                                    n.fx.trill = Some((fret as u8, 16));
                                }
                            }
                            n.fx.tremolo = tremolo;
                            if prop_on(props, "Tapped") {
                                out.fx.technique = Technique::Tap;
                            }
                            n.fx.left_finger = match text(*note, "LeftFingering").as_str() {
                                "P" => 5,
                                "I" => 1,
                                "M" => 2,
                                "A" => 3,
                                "C" => 4,
                                _ => 0,
                            };
                            if !grace.is_empty() {
                                graces.push((
                                    n.string,
                                    Grace {
                                        fret: n.fret,
                                        base: dur.base.clamp(16, 64),
                                        dead: n.fx.dead,
                                        on_beat: grace == "OnBeat",
                                        transition: if n.fx.hammer {
                                            3
                                        } else if n.fx.slide != Slide::None {
                                            1
                                        } else {
                                            0
                                        },
                                    },
                                ));
                                continue;
                            }
                            out.notes.push(n);
                        }
                        if !grace.is_empty() {
                            continue;
                        }
                        for (s, g) in graces.drain(..) {
                            if let Some(n) = out.notes.iter_mut().find(|n| n.string == s) {
                                n.fx.grace = Some(g);
                            }
                        }
                        out.notes.sort_by_key(|n| n.string);
                        voice_out.push(out);
                    }
                    bar_out.voices.push(voice_out);
                }
            }
            if bar_out.voices.is_empty() {
                bar_out.voices.push(Vec::new());
            }
            track.bars.push(bar_out);
        }
        measures.push(m);
    }
    if high_first > low_first {
        for t in tracks.iter_mut().filter(|t| !t.drums) {
            let n = t.strings.len() as u8;
            for b in t
                .bars
                .iter_mut()
                .flat_map(|b| b.voices.iter_mut().flatten())
            {
                for note in &mut b.notes {
                    note.string = n - 1 - note.string.min(n - 1);
                }
                b.notes.sort_by_key(|n| n.string);
            }
        }
    }
    let first = tempos.iter().position(|t| t.0 == 0 && t.1 < 0.5);
    let tempo = first.map_or(120.0, |i| tempos.remove(i).2);
    super::place_tempos(&mut measures, &tempos);
    Ok(Document {
        info,
        tempo,
        measures,
        tracks,
        format: format.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCORE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<GPIF version="7">
  <Score><Title><![CDATA[Song]]></Title><Artist><![CDATA[Band]]></Artist><Tabber>Me</Tabber></Score>
  <MasterTrack>
    <Automations>
      <Automation><Type>Tempo</Type><Bar>0</Bar><Position>0</Position><Value>60 3</Value></Automation>
    </Automations>
  </MasterTrack>
  <Tracks>
    <Track id="0">
      <Name><![CDATA[Lead]]></Name>
      <Sounds><Sound><MIDI><Program>29</Program></MIDI></Sound></Sounds>
      <Staves><Staff><Properties>
        <Property name="Tuning"><Pitches>38 45 50 55 59 64</Pitches></Property>
        <Property name="CapoFret"><Fret>2</Fret></Property>
      </Properties></Staff></Staves>
    </Track>
  </Tracks>
  <MasterBars>
    <MasterBar><Time>3/4</Time><Repeat start="true" end="true" count="2"/><Section><Text>Intro</Text></Section><Bars>0</Bars></MasterBar>
  </MasterBars>
  <Bars><Bar id="0"><Voices>0 -1 -1 -1</Voices></Bar></Bars>
  <Voices><Voice id="0"><Beats>0 1 2</Beats></Voice></Voices>
  <Beats>
    <Beat id="0"><GraceNotes>BeforeBeat</GraceNotes><Rhythm ref="1"/><Notes>0</Notes></Beat>
    <Beat id="1"><Rhythm ref="0"/><Notes>1</Notes></Beat>
    <Beat id="2"><Rhythm ref="2"/><Dynamic>P</Dynamic><Notes>2</Notes></Beat>
  </Beats>
  <Notes>
    <Note id="0"><Properties><Property name="String"><String>5</String></Property><Property name="Fret"><Fret>3</Fret></Property></Properties></Note>
    <Note id="1"><Properties>
      <Property name="String"><String>5</String></Property><Property name="Fret"><Fret>5</Fret></Property>
      <Property name="Bended"><Enable/></Property><Property name="BendDestinationValue"><Float>100</Float></Property>
      <Property name="HopoOrigin"><Enable/></Property>
    </Properties></Note>
    <Note id="2"><Vibrato>Slight</Vibrato><Properties>
      <Property name="String"><String>0</String></Property><Property name="Fret"><Fret>0</Fret></Property>
      <Property name="PalmMuted"><Enable/></Property>
    </Properties></Note>
  </Notes>
  <Rhythms>
    <Rhythm id="0"><NoteValue>Quarter</NoteValue></Rhythm>
    <Rhythm id="1"><NoteValue>32nd</NoteValue></Rhythm>
    <Rhythm id="2"><NoteValue>Half</NoteValue></Rhythm>
  </Rhythms>
</GPIF>"#;

    #[test]
    fn reads_notes_and_effects() {
        let d = read_gpif(SCORE.as_bytes(), "Guitar Pro 7").unwrap();
        assert_eq!(d.info.title, "Song");
        assert_eq!(d.tempo, 90.0);
        assert_eq!(d.measures[0].sig, (3, 4));
        assert_eq!(d.measures[0].repeat_close, 1);
        assert_eq!(d.measures[0].marker.as_deref(), Some("Intro"));
        let t = &d.tracks[0];
        assert_eq!(t.strings, vec![38, 45, 50, 55, 59, 64]);
        assert_eq!(t.capo, 2);
        let v = &t.bars[0].voices[0];
        assert_eq!(v.len(), 2);
        let n = &v[0].notes[0];
        assert_eq!((n.string, n.fret), (5, 5));
        assert_eq!(n.fx.grace.unwrap().fret, 3);
        assert!(n.fx.hammer);
        assert_eq!(n.fx.bend.as_ref().unwrap().peak(), 100);
        let n = &v[1].notes[0];
        assert!(n.fx.palm_mute && n.fx.vibrato);
        assert_eq!(n.velocity, 47);
        assert_eq!(v[1].dur, Duration::new(2));
    }
}
