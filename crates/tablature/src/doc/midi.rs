//! A [`Document`] as a Standard MIDI File (type 1): a track of tempo and
//! time signatures in the song's own bars (as played, repeats written
//! out), then a track for each of the document's, as [`super::perform`]
//! plays it, with channels of its own (more than one where some notes of its
//! chords bend and others don't).

use super::perform::perform_for_file;
use super::Document;

/// Ticks to a quarter note in the file.
const PPQ: u32 = 480;

fn vlq(out: &mut Vec<u8>, mut v: u32) {
    let mut bytes = vec![(v & 0x7f) as u8];
    v >>= 7;
    while v > 0 {
        bytes.push((v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    bytes.reverse();
    out.extend(bytes);
}

fn chunk(out: &mut Vec<u8>, id: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
}

/// Events at ticks into a track chunk's data.
fn track(mut events: Vec<(u32, Vec<u8>)>) -> Vec<u8> {
    events.sort_by_key(|e| e.0);
    let mut d = Vec::new();
    let mut at = 0;
    for (t, bytes) in events {
        vlq(&mut d, t - at);
        at = t;
        d.extend(bytes);
    }
    vlq(&mut d, 0);
    d.extend_from_slice(&[0xFF, 0x2F, 0x00]);
    d
}

fn meta_text(kind: u8, s: &str) -> Vec<u8> {
    let mut b = vec![0xFF, kind];
    let mut v = Vec::new();
    vlq(&mut v, s.len() as u32);
    b.extend(v);
    b.extend_from_slice(s.as_bytes());
    b
}

/// The document as a MIDI file.
pub fn write(doc: &Document) -> Vec<u8> {
    let perf = perform_for_file(doc);
    let order = doc.play_order();
    // ms to ticks, bar by bar (each bar's ms spread over its quarters).
    let mut starts = Vec::new();
    let mut q = 0u32;
    for &m in &order {
        starts.push(q);
        q += doc.measures[m].ticks() * PPQ / super::PPQ;
    }
    let tick = |ms: f64| -> u32 {
        let Some(i) = perf.bar_at(ms) else { return 0 };
        let b = &perf.bars[i];
        let len = doc.measures[b.measure].ticks() * PPQ / super::PPQ;
        let f = ((ms - b.start_ms) / (b.end_ms - b.start_ms).max(1e-6)).clamp(0.0, 1.5);
        starts[i] + (f * len as f64).round() as u32
    };

    let mut tempo_track = vec![(0, meta_text(0x03, &doc.info.title))];
    let mut last_sig = None;
    let mut last_bpm = None;
    for (k, &m) in order.iter().enumerate() {
        let h = &doc.measures[m];
        if last_sig != Some(h.sig) {
            let den = h.sig.1.max(1).trailing_zeros() as u8;
            tempo_track.push((starts[k], vec![0xFF, 0x58, 4, h.sig.0, den, 24, 8]));
            last_sig = Some(h.sig);
        }
        let bpm = doc.tempo_at(m);
        if last_bpm != Some(bpm) {
            let us = (60_000_000.0 / bpm.max(1.0)).round() as u32;
            tempo_track.push((
                starts[k],
                vec![0xFF, 0x51, 3, (us >> 16) as u8, (us >> 8) as u8, us as u8],
            ));
            last_bpm = Some(bpm);
        }
    }
    let mut chunks = vec![track(tempo_track)];
    for (ti, t) in doc.tracks.iter().enumerate() {
        let mut ev = vec![(0, meta_text(0x03, &t.name))];
        for e in perf.events.iter().filter(|e| e.track == ti) {
            let (s, a, b) = e.msg.bytes();
            let bytes = match s & 0xF0 {
                0xC0 => vec![s, a],
                _ => vec![s, a, b],
            };
            ev.push((tick(e.ms.max(0.0)), bytes));
        }
        chunks.push(track(ev));
    }
    let mut out = Vec::new();
    let mut head = Vec::new();
    head.extend_from_slice(&1u16.to_be_bytes());
    head.extend_from_slice(&(chunks.len() as u16).to_be_bytes());
    head.extend_from_slice(&(PPQ as u16).to_be_bytes());
    chunk(&mut out, b"MThd", &head);
    for c in chunks {
        chunk(&mut out, b"MTrk", &c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn writes_midi() {
        let mut d = Document::new();
        d.tracks[0].bars[0].voices[0] = vec![Beat {
            dur: Duration::new(1),
            notes: vec![Note::new(0, 0)],
            ..Default::default()
        }];
        let b = super::write(&d);
        assert_eq!(&b[..4], b"MThd");
        assert_eq!(u16::from_be_bytes([b[10], b[11]]), 2);
        // The note on is there: E2 (40).
        assert!(b.windows(3).any(|w| w[0] == 0x90 && w[1] == 40));
    }
}
