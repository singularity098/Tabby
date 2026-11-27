//! Writes a short demo song (a riff with bends, slides, hammer-ons, palm
//! muting and a bass line) as Guitar Pro 5: `cargo run -p tabby-core
//! --example demo -- out.gp5`.

use tabby_core::tablature::doc::*;

fn n(s: u8, f: u8) -> Note {
    Note::new(s, f)
}

fn beat(base: u8, notes: Vec<Note>) -> Beat {
    Beat {
        dur: Duration::new(base),
        notes,
        ..Default::default()
    }
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "demo.gp5".into());
    let mut d = Document::new();
    d.info.title = "Tabby Demo".into();
    d.info.artist = "Tabby".into();
    d.tempo = 112.0;
    d.tracks[0].name = "Lead".into();
    d.tracks[0].program = 29;
    d.add_track(Track::bass("Bass"));
    d.add_track(Track::drums("Drums"));
    d.measures[0].marker = Some("Intro".into());
    d.measures[0].repeat_open = true;
    d.measures[1].repeat_close = 1;
    d.measures[4].marker = Some("Solo".into());
    for m in 0..8 {
        let pm = |s: u8, f: u8| {
            let mut x = n(s, f);
            x.fx.palm_mute = true;
            x
        };
        let lead: Vec<Beat> = match m % 4 {
            0 => vec![
                beat(8, vec![pm(0, 0)]),
                beat(8, vec![pm(0, 0)]),
                beat(8, vec![n(0, 3), n(1, 5)]),
                beat(8, vec![pm(0, 0)]),
                beat(8, vec![pm(0, 0)]),
                beat(8, vec![n(0, 5), n(1, 7)]),
                beat(4, vec![n(0, 3), n(1, 5)]),
            ],
            1 => {
                let mut h = n(3, 5);
                h.fx.hammer = true;
                let mut b = n(3, 7);
                b.fx.bend = Some(Bend::up(100));
                let mut v = n(4, 8);
                v.fx.vibrato = true;
                let mut s = n(2, 7);
                s.fx.slide = Slide::Legato;
                vec![
                    beat(8, vec![h]),
                    beat(8, vec![n(3, 7)]),
                    beat(4, vec![b]),
                    beat(8, vec![s]),
                    beat(8, vec![n(2, 9)]),
                    beat(4, vec![v]),
                ]
            }
            2 => {
                let mut t = vec![];
                for (i, f) in [12u8, 15, 12, 14, 12, 15].iter().enumerate() {
                    let mut x = n(5 - (i as u8 % 2), *f);
                    if i % 2 == 0 {
                        x.fx.hammer = true;
                    }
                    t.push(Beat {
                        dur: Duration::new(8).tuplet(3, 2),
                        notes: vec![x],
                        ..Default::default()
                    });
                }
                let mut h = n(4, 12);
                h.fx.harmonic = Harmonic::Natural;
                h.fx.let_ring = true;
                t.push(beat(
                    2,
                    vec![h, {
                        let mut y = n(3, 12);
                        y.fx.harmonic = Harmonic::Natural;
                        y.fx.let_ring = true;
                        y
                    }],
                ));
                t
            }
            _ => {
                let mut c = beat(
                    2,
                    vec![n(0, 0), n(1, 2), n(2, 2), n(3, 1), n(4, 0), n(5, 0)],
                );
                c.fx.stroke = Stroke::Down;
                let mut dead = n(1, 0);
                dead.fx.dead = true;
                vec![
                    c,
                    beat(8, vec![dead]),
                    beat(8, vec![n(1, 2)]),
                    beat(4, vec![n(0, 0)]),
                ]
            }
        };
        d.tracks[0].bars[m].voices[0] = lead;
        d.tracks[1].bars[m].voices[0] = (0..4)
            .map(|i| beat(4, vec![n(0, if i % 2 == 0 { 0 } else { 7 })]))
            .collect();
        d.tracks[2].bars[m].voices[0] = (0..8)
            .map(|i| {
                let mut notes = vec![n(0, 42)];
                if i % 4 == 0 {
                    notes.push(n(1, 36));
                }
                if i % 4 == 2 {
                    notes.push(n(1, 38));
                }
                beat(8, notes)
            })
            .collect();
    }
    d.normalize();
    std::fs::write(&out, write(&d, &out).unwrap()).unwrap();
    println!("wrote {out}");
}
