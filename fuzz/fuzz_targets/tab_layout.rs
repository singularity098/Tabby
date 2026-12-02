//! Reads a tab file and lays out each track as Tabby shows it: staff and
//! tab on the screen, and on A4 pages.
#![no_main]

use libfuzzer_sys::fuzz_target;
use tabby_core::layout::{self, Page, Style};
use tablature::doc;

mod common;

fuzz_target!(|input: &[u8]| {
    let (name, data) = common::split(input);
    let Ok(d) = doc::read(&name, data) else {
        return;
    };
    for t in 0..d.tracks.len().min(4) {
        let screen = Style {
            staff: true,
            tab: true,
            ..Style::default()
        };
        let _ = layout::layout(&d, t, 1200.0, screen, None);
        let paged = Style {
            page: Some(Page::A4),
            ..screen
        };
        let _ = layout::layout(&d, t, 794.0, paged, None);
    }
});
