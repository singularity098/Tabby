//! Reads a tab file (Guitar Pro 1 to 8, Power Tab, TablEdit, MusicXML),
//! then writes what it read in every format Tabby saves to, reads its
//! Guitar Pro 5 and MusicXML back, and plays it (MIDI events).
#![no_main]

use libfuzzer_sys::fuzz_target;
use tablature::doc;

mod common;

fuzz_target!(|input: &[u8]| {
    let (name, data) = common::split(input);
    let Ok(d) = doc::read(&name, data) else {
        return;
    };
    let _ = d.to_song();
    let _ = doc::perform(&d);
    for ext in doc::WRITES {
        if let Ok(bytes) = doc::write(&d, &format!("out.{ext}")) {
            if matches!(*ext, "gp5" | "musicxml" | "mxl") {
                let _ = doc::read(&format!("out.{ext}"), &bytes);
            }
        }
    }
});
