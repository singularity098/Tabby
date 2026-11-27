//! Reading MusicXML (`.musicxml`, `.mxl`) as a [`Song`]: read into a
//! [`crate::doc::Document`], then played through.

use crate::song::{Result, Song};

#[cfg(test)]
use crate::doc::musicxml::endings;

/// Reads a compressed MusicXML file.
pub fn read_mxl(data: &[u8]) -> Result<Song> {
    let mut d = crate::doc::musicxml::read_mxl(data)?;
    d.normalize();
    Ok(d.to_song())
}

/// Reads a MusicXML file.
pub fn read(data: &[u8]) -> Result<Song> {
    let mut d = crate::doc::musicxml::read(data)?;
    d.normalize();
    Ok(d.to_song())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_chippy_writes() {
        let score = crate::musicxml::tests::sample();
        let x = crate::musicxml::write(&score);
        let song = read(x.as_bytes()).unwrap();
        assert_eq!(song.format, "MusicXML");
        assert_eq!(song.title, score.title);
        assert_eq!(song.parts.len(), score.tracks.len());
        assert_eq!(song.meter.bars.len(), score.heads.len());
        for (p, t) in song.parts.iter().zip(&score.tracks) {
            assert_eq!(p.name, t.name);
            assert_eq!(p.program, t.program);
            assert_eq!(p.strings, t.strings);
            // Every note once (not once per staff), each on its string.
            let written: usize = t
                .bars
                .iter()
                .flatten()
                .map(|e| e.notes.iter().filter(|n| !n.tie_in).count())
                .sum();
            assert_eq!(p.notes.len(), written, "{}", p.name);
            assert_eq!(p.written.len(), p.notes.len());
            let tuning = crate::tab::Tuning::new("", p.strings.clone());
            let tab = crate::tab::written(&p.notes, &p.written, &tuning).unwrap();
            let frets: Vec<u8> = tab.notes.iter().map(|n| n.fret).collect();
            let expected: Vec<u8> = t
                .bars
                .iter()
                .flatten()
                .flat_map(|e| e.notes.iter().filter(|n| !n.tie_in))
                .map(|n| n.fret)
                .collect();
            let mut a = frets.clone();
            let mut b = expected.clone();
            a.sort();
            b.sort();
            assert_eq!(a, b, "{}", p.name);
        }
    }

    const SCORE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">
<score-partwise version="4.0">
  <work><work-title>Étude</work-title></work>
  <identification>
    <creator type="composer">Someone</creator>
    <rights>Public domain</rights>
  </identification>
  <part-list>
    <score-part id="P1"><part-name>Guitar</part-name>
      <midi-instrument id="P1-I1"><midi-channel>1</midi-channel><midi-program>26</midi-program></midi-instrument>
    </score-part>
    <score-part id="P2"><part-name>Drums</part-name>
      <midi-instrument id="P2-I36"><midi-channel>10</midi-channel><midi-unpitched>37</midi-unpitched></midi-instrument>
    </score-part>
  </part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>2</divisions>
        <time><beats>2</beats><beat-type>4</beat-type></time>
        <staff-details><staff-lines>6</staff-lines>
          <staff-tuning line="1"><tuning-step>D</tuning-step><tuning-octave>2</tuning-octave></staff-tuning>
          <staff-tuning line="2"><tuning-step>A</tuning-step><tuning-octave>2</tuning-octave></staff-tuning>
          <staff-tuning line="3"><tuning-step>D</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
          <staff-tuning line="4"><tuning-step>G</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
          <staff-tuning line="5"><tuning-step>B</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
          <staff-tuning line="6"><tuning-step>E</tuning-step><tuning-octave>4</tuning-octave></staff-tuning>
          <capo>1</capo>
        </staff-details>
      </attributes>
      <direction><sound tempo="60"/></direction>
      <note><pitch><step>D</step><octave>2</octave><alter>1</alter></pitch><duration>2</duration>
        <notations><technical><string>6</string><fret>0</fret></technical></notations></note>
      <note><chord/><pitch><step>F</step><octave>4</octave></pitch><duration>2</duration>
        <notations><technical><string>1</string><fret>0</fret></technical></notations></note>
      <note><grace/><pitch><step>C</step><octave>4</octave></pitch></note>
      <note><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration><tie type="start"/>
        <notations><technical><string>1</string><fret>2</fret></technical></notations></note>
      <barline location="right"><repeat direction="backward"/></barline>
    </measure>
    <measure number="2">
      <note><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration><tie type="stop"/>
        <notations><technical><string>1</string><fret>2</fret></technical></notations></note>
      <note><rest/><duration>2</duration></note>
    </measure>
  </part>
  <part id="P2">
    <measure number="1">
      <attributes><divisions>1</divisions></attributes>
      <note><unpitched><display-step>F</display-step><display-octave>4</display-octave></unpitched>
        <duration>1</duration><instrument id="P2-I36"/></note>
    </measure>
    <measure number="2"><note><rest/><duration>2</duration></note></measure>
  </part>
</score-partwise>"#;

    #[test]
    fn reads_a_score() {
        let song = read(SCORE.as_bytes()).unwrap();
        assert_eq!(song.title, "Étude");
        assert_eq!(
            (song.music.as_str(), song.copyright.as_str()),
            ("Someone", "Public domain")
        );
        // Bar 1 twice, then bar 2; 2/4 at 60 bpm.
        let starts: Vec<f64> = song.meter.bars.iter().map(|b| b.start_ms).collect();
        assert_eq!(starts, vec![0.0, 2000.0, 4000.0]);
        let g = &song.parts[0];
        assert_eq!((g.name.as_str(), g.program, g.capo), ("Guitar", 25, 1));
        // Drop D, with the capo.
        assert_eq!(g.strings, vec![39, 46, 51, 56, 60, 65]);
        let got: Vec<(f64, f64, u8, Option<u8>)> = g
            .notes
            .iter()
            .zip(&g.written)
            .map(|(n, s)| (n.start_ms, n.dur_ms, n.key, *s))
            .collect();
        assert_eq!(
            got,
            vec![
                (0.0, 1000.0, 39, Some(0)),
                (0.0, 1000.0, 65, Some(5)),
                (1000.0, 1000.0, 67, Some(5)),
                (2000.0, 1000.0, 39, Some(0)),
                (2000.0, 1000.0, 65, Some(5)),
                // Tied over into bar 2.
                (3000.0, 2000.0, 67, Some(5)),
            ]
        );
        let d = &song.parts[1];
        assert!(d.drums);
        assert_eq!(
            d.notes.iter().map(|n| n.key).collect::<Vec<_>>(),
            vec![36, 36]
        );
    }

    #[test]
    fn reads_endings() {
        assert_eq!(endings("1"), 1);
        assert_eq!(endings("1, 2"), 3);
        assert_eq!(endings("2-3"), 6);
        assert!(read(b"<html/>").is_err());
        assert!(read(b"not xml").is_err());
    }
}
