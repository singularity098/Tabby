//! Tabby's engine, free of any interface: the editor and its document,
//! the tab's layout, playing it through a SoundFont, opening, importing
//! and saving files, and the settings. The desktop app (Slint) and the
//! Android app (Compose, through `tabby-android`) are built on it.

pub mod actions;
pub mod builtin_font;
pub mod editor;
pub mod feed;
pub mod files;
pub mod fretboard;
pub mod layout;
pub mod merge;
pub mod notation;
pub mod original;
pub mod paint;
pub mod player;
pub mod print;
pub mod recovery;
pub mod session;
pub mod settings;
pub mod view;

pub use editor::{Cursor, Editor, Effect, NoteRef};
pub use session::Session;
pub use tablature;
pub use tablature::doc::{Document, Duration, Track};

/// General MIDI's instruments, by program.
pub const GM_PROGRAMS: [&str; 128] = [
    "Acoustic Grand Piano",
    "Bright Acoustic Piano",
    "Electric Grand Piano",
    "Honky-tonk Piano",
    "Electric Piano 1",
    "Electric Piano 2",
    "Harpsichord",
    "Clavinet",
    "Celesta",
    "Glockenspiel",
    "Music Box",
    "Vibraphone",
    "Marimba",
    "Xylophone",
    "Tubular Bells",
    "Dulcimer",
    "Drawbar Organ",
    "Percussive Organ",
    "Rock Organ",
    "Church Organ",
    "Reed Organ",
    "Accordion",
    "Harmonica",
    "Tango Accordion",
    "Acoustic Guitar (nylon)",
    "Acoustic Guitar (steel)",
    "Electric Guitar (jazz)",
    "Electric Guitar (clean)",
    "Electric Guitar (muted)",
    "Overdriven Guitar",
    "Distortion Guitar",
    "Guitar Harmonics",
    "Acoustic Bass",
    "Electric Bass (finger)",
    "Electric Bass (pick)",
    "Fretless Bass",
    "Slap Bass 1",
    "Slap Bass 2",
    "Synth Bass 1",
    "Synth Bass 2",
    "Violin",
    "Viola",
    "Cello",
    "Contrabass",
    "Tremolo Strings",
    "Pizzicato Strings",
    "Orchestral Harp",
    "Timpani",
    "String Ensemble 1",
    "String Ensemble 2",
    "Synth Strings 1",
    "Synth Strings 2",
    "Choir Aahs",
    "Voice Oohs",
    "Synth Voice",
    "Orchestra Hit",
    "Trumpet",
    "Trombone",
    "Tuba",
    "Muted Trumpet",
    "French Horn",
    "Brass Section",
    "Synth Brass 1",
    "Synth Brass 2",
    "Soprano Sax",
    "Alto Sax",
    "Tenor Sax",
    "Baritone Sax",
    "Oboe",
    "English Horn",
    "Bassoon",
    "Clarinet",
    "Piccolo",
    "Flute",
    "Recorder",
    "Pan Flute",
    "Blown Bottle",
    "Shakuhachi",
    "Whistle",
    "Ocarina",
    "Lead 1 (square)",
    "Lead 2 (sawtooth)",
    "Lead 3 (calliope)",
    "Lead 4 (chiff)",
    "Lead 5 (charang)",
    "Lead 6 (voice)",
    "Lead 7 (fifths)",
    "Lead 8 (bass + lead)",
    "Pad 1 (new age)",
    "Pad 2 (warm)",
    "Pad 3 (polysynth)",
    "Pad 4 (choir)",
    "Pad 5 (bowed)",
    "Pad 6 (metallic)",
    "Pad 7 (halo)",
    "Pad 8 (sweep)",
    "FX 1 (rain)",
    "FX 2 (soundtrack)",
    "FX 3 (crystal)",
    "FX 4 (atmosphere)",
    "FX 5 (brightness)",
    "FX 6 (goblins)",
    "FX 7 (echoes)",
    "FX 8 (sci-fi)",
    "Sitar",
    "Banjo",
    "Shamisen",
    "Koto",
    "Kalimba",
    "Bagpipe",
    "Fiddle",
    "Shanai",
    "Tinkle Bell",
    "Agogo",
    "Steel Drums",
    "Woodblock",
    "Taiko Drum",
    "Melodic Tom",
    "Synth Drum",
    "Reverse Cymbal",
    "Guitar Fret Noise",
    "Breath Noise",
    "Seashore",
    "Bird Tweet",
    "Telephone Ring",
    "Helicopter",
    "Applause",
    "Gunshot",
];

/// Tunings to choose from: (name, open strings lowest first).
pub const TUNINGS: &[(&str, &[u8])] = &[
    ("Guitar: standard (E A D G B E)", &[40, 45, 50, 55, 59, 64]),
    ("Guitar: drop D", &[38, 45, 50, 55, 59, 64]),
    ("Guitar: half step down", &[39, 44, 49, 54, 58, 63]),
    ("Guitar: whole step down", &[38, 43, 48, 53, 57, 62]),
    ("Guitar: drop C", &[36, 43, 48, 53, 57, 62]),
    ("Guitar: open G", &[38, 43, 50, 55, 59, 62]),
    ("Guitar: open D", &[38, 45, 50, 54, 57, 62]),
    ("Guitar: DADGAD", &[38, 45, 50, 55, 57, 62]),
    ("7-string: B standard", &[35, 40, 45, 50, 55, 59, 64]),
    ("7-string: drop A", &[33, 40, 45, 50, 55, 59, 64]),
    ("8-string: F# standard", &[30, 35, 40, 45, 50, 55, 59, 64]),
    ("Bass: 4 strings (E A D G)", &[28, 33, 38, 43]),
    ("Bass: drop D", &[26, 33, 38, 43]),
    ("Bass: 5 strings (B E A D G)", &[23, 28, 33, 38, 43]),
    ("Bass: 6 strings", &[23, 28, 33, 38, 43, 48]),
    ("Ukulele (G C E A)", &[67, 60, 64, 69]),
    ("Banjo: open G", &[67, 50, 55, 59, 62]),
    ("Mandolin (G D A E)", &[55, 62, 69, 76]),
];

/// A MIDI key's name with its octave, sharps for black keys: "C#4".
pub fn key_name(key: u8) -> String {
    tablature::key_name(key)
}

/// The note names of a tuning, lowest first: "E A D G B E".
pub fn tuning_text(strings: &[u8]) -> String {
    const N: [&str; 12] = [
        "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
    ];
    strings
        .iter()
        .map(|&k| N[k as usize % 12])
        .collect::<Vec<_>>()
        .join(" ")
}

/// The tuning in [`TUNINGS`] these strings are, if any.
pub fn tuning_index(strings: &[u8]) -> Option<usize> {
    TUNINGS.iter().position(|t| t.1 == strings)
}
