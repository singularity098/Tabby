//! Reading Guitar Pro 6 to 8 files (`.gpx`, `.gp`) as a [`Song`]: read
//! into a [`crate::doc::Document`] (with every effect), then played
//! through.

use crate::song::{Result, Song};

/// Reads a Guitar Pro 7 or 8 file.
pub fn read_gp(data: &[u8]) -> Result<Song> {
    let mut d = crate::doc::gpif_read::read_gp(data)?;
    d.normalize();
    Ok(d.to_song())
}

/// Reads a score in GPIF, Guitar Pro 6 to 8's XML.
pub fn read_gpif(xml: &[u8]) -> Result<Song> {
    let mut d = crate::doc::gpif_read::read_gpif(xml, "Guitar Pro")?;
    d.normalize();
    Ok(d.to_song())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A guitar in drop D with a capo on 2 and a drum kit: a bar of 3/4 at
    /// 90 bpm (counted in dotted quarters: 60), repeated, with a tie into
    /// a second bar of eighth-note triplets.
    pub const SCORE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<GPIF version="7">
  <Score><Title><![CDATA[Song]]></Title><Artist><![CDATA[Band]]></Artist><Tabber>Me</Tabber></Score>
  <MasterTrack>
    <Tracks>0 1</Tracks>
    <Automations>
      <Automation><Type>Tempo</Type><Linear>false</Linear><Bar>0</Bar><Position>0</Position><Value>60 3</Value></Automation>
    </Automations>
  </MasterTrack>
  <Tracks>
    <Track id="0">
      <Name><![CDATA[Lead]]></Name>
      <Sounds><Sound><MIDI><Program>29</Program></MIDI></Sound></Sounds>
      <MidiConnection><PrimaryChannel>0</PrimaryChannel></MidiConnection>
      <Staves><Staff><Properties>
        <Property name="Tuning"><Pitches>38 45 50 55 59 64</Pitches></Property>
        <Property name="CapoFret"><Fret>2</Fret></Property>
      </Properties></Staff></Staves>
    </Track>
    <Track id="1">
      <Name><![CDATA[Drums]]></Name>
      <InstrumentSet><Type>drumKit</Type><Elements><Element><Articulations>
        <Articulation><OutputMidiNumber>38</OutputMidiNumber></Articulation>
        <Articulation><OutputMidiNumber>36</OutputMidiNumber></Articulation>
      </Articulations></Element></Elements></InstrumentSet>
      <MidiConnection><PrimaryChannel>9</PrimaryChannel></MidiConnection>
      <Staves><Staff/></Staves>
    </Track>
  </Tracks>
  <MasterBars>
    <MasterBar><Time>3/4</Time><Repeat start="true" end="true" count="2"/><Bars>0 1</Bars></MasterBar>
    <MasterBar><Time>3/4</Time><Bars>2 3</Bars></MasterBar>
  </MasterBars>
  <Bars>
    <Bar id="0"><Voices>0 -1 -1 -1</Voices></Bar>
    <Bar id="1"><Voices>1 -1 -1 -1</Voices></Bar>
    <Bar id="2"><Voices>2 -1 -1 -1</Voices></Bar>
    <Bar id="3"><Voices>-1 -1 -1 -1</Voices></Bar>
  </Bars>
  <Voices>
    <Voice id="0"><Beats>0 1</Beats></Voice>
    <Voice id="1"><Beats>2</Beats></Voice>
    <Voice id="2"><Beats>3 4 5</Beats></Voice>
  </Voices>
  <Beats>
    <Beat id="0"><Rhythm ref="0"/><Notes>0 1</Notes></Beat>
    <Beat id="1"><Dynamic>P</Dynamic><Rhythm ref="1"/><Notes>2</Notes></Beat>
    <Beat id="2"><Rhythm ref="2"/><Notes>3</Notes></Beat>
    <Beat id="3"><Rhythm ref="3"/><Notes>4</Notes></Beat>
    <Beat id="4"><Rhythm ref="3"/></Beat>
    <Beat id="5"><Rhythm ref="3"/><Notes>5</Notes></Beat>
  </Beats>
  <Notes>
    <Note id="0"><Properties><Property name="String"><String>0</String></Property><Property name="Fret"><Fret>0</Fret></Property></Properties></Note>
    <Note id="1"><Properties><Property name="String"><String>5</String></Property><Property name="Fret"><Fret>3</Fret></Property><Property name="Midi"><Number>69</Number></Property></Properties></Note>
    <Note id="2"><Tie origin="true" destination="false"/><Properties><Property name="String"><String>4</String></Property><Property name="Fret"><Fret>1</Fret></Property></Properties></Note>
    <Note id="3"><InstrumentArticulation>1</InstrumentArticulation></Note>
    <Note id="4"><Tie origin="false" destination="true"/><Properties><Property name="String"><String>4</String></Property><Property name="Fret"><Fret>1</Fret></Property></Properties></Note>
    <Note id="5"><Properties><Property name="String"><String>3</String></Property><Property name="Fret"><Fret>0</Fret></Property></Properties></Note>
  </Notes>
  <Rhythms>
    <Rhythm id="0"><NoteValue>Half</NoteValue></Rhythm>
    <Rhythm id="1"><NoteValue>Quarter</NoteValue></Rhythm>
    <Rhythm id="2"><NoteValue>Half</NoteValue><AugmentationDot count="1"/></Rhythm>
    <Rhythm id="3"><NoteValue>Eighth</NoteValue><PrimaryTuplet num="3" den="2"/></Rhythm>
  </Rhythms>
</GPIF>"#;

    #[test]
    fn reads_a_score() {
        let song = read_gpif(SCORE.as_bytes()).unwrap();
        assert_eq!(
            (song.title.as_str(), song.artist.as_str()),
            ("Song", "Band")
        );
        assert_eq!(song.tab_by, "Me");
        // 60 dotted quarters a minute: 90 quarters; 2 s a bar of 3/4.
        let starts: Vec<f64> = song.meter.bars.iter().map(|b| b.start_ms).collect();
        assert_eq!(starts, vec![0.0, 2000.0, 4000.0]);
        let g = &song.parts[0];
        assert_eq!((g.name.as_str(), g.program, g.capo), ("Lead", 29, 2));
        assert_eq!(g.strings, vec![40, 47, 52, 57, 61, 66]);
        let ms = 1000.0 / 1.5;
        let got: Vec<(i64, i64, u8, Option<u8>)> = g
            .notes
            .iter()
            .zip(&g.written)
            .map(|(n, s)| {
                (
                    n.start_ms.round() as i64,
                    n.dur_ms.round() as i64,
                    n.key,
                    *s,
                )
            })
            .collect();
        let r = |x: f64| x.round() as i64;
        assert_eq!(
            got,
            vec![
                (0, r(2.0 * ms), 40, Some(0)),
                (0, r(2.0 * ms), 69, Some(5)),
                (r(2.0 * ms), r(ms), 62, Some(4)),
                (2000, r(2.0 * ms), 40, Some(0)),
                (2000, r(2.0 * ms), 69, Some(5)),
                // Tied into the next bar's first triplet eighth.
                (r(2000.0 + 2.0 * ms), r(ms + ms / 3.0), 62, Some(4)),
                (r(4000.0 + 2.0 * ms / 3.0), r(ms / 3.0), 57, Some(3)),
            ]
        );
        // Quieter where marked so.
        assert!(g.notes[2].velocity < g.notes[0].velocity);
        let d = &song.parts[1];
        assert!(d.drums && d.strings.is_empty());
        assert_eq!(
            d.notes.iter().map(|n| n.key).collect::<Vec<_>>(),
            vec![36, 36]
        );
    }

    #[test]
    fn reads_the_zip() {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("VERSION", o).unwrap();
            std::io::Write::write_all(&mut z, b"7.0").unwrap();
            z.start_file("Content/score.gpif", o).unwrap();
            std::io::Write::write_all(&mut z, SCORE.as_bytes()).unwrap();
            z.finish().unwrap();
        }
        let song = read_gp(buf.get_ref()).unwrap();
        assert_eq!(song.format, "Guitar Pro 7");
        assert_eq!(song.parts.len(), 2);
        assert!(read_gp(b"BCFZ....").is_err());
    }
}
