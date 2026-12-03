//! The browser's folders as pills above it, which wrap onto a few lines
//! (local folders first, network shares on lines of their own; as in
//! Chippy, whose `chippy_core::pills` this layout is a copy of). The UI
//! measures each pill and the room; [`layout`] says where each goes.
//!
//! This keeps apart from the App: the UI reports sizes while it builds the
//! pills, when the App may be busy, so it only notes them here and lays
//! them out once the UI is done.

use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crate::{Browser, LibDir, MainWindow};

const GAP: f32 = 6.0;
const MAX_LINES: usize = 3;

pub struct Pills {
    ui: slint::Weak<MainWindow>,
    pub model: Rc<VecModel<LibDir>>,
    widths: Vec<f32>,
    room: f32,
    queued: bool,
}

impl Pills {
    pub fn new(ui: &MainWindow) -> Rc<RefCell<Pills>> {
        let pills = Rc::new(RefCell::new(Pills {
            ui: ui.as_weak(),
            model: Rc::new(VecModel::default()),
            widths: Vec::new(),
            room: 0.0,
            queued: false,
        }));
        let b = ui.global::<Browser>();
        b.set_dirs(ModelRc::from(pills.borrow().model.clone()));
        let weak = Rc::downgrade(&pills);
        b.on_pill_width(move |i, w| {
            if let Some(p) = weak.upgrade() {
                let mut p = p.borrow_mut();
                let i = i.max(0) as usize;
                if p.widths.len() <= i {
                    p.widths.resize(i + 1, 0.0);
                }
                p.widths[i] = w;
                Pills::queue(&weak, &mut p);
            }
        });
        let weak = Rc::downgrade(&pills);
        b.on_pill_room(move |w| {
            if let Some(p) = weak.upgrade() {
                let mut p = p.borrow_mut();
                p.room = w;
                Pills::queue(&weak, &mut p);
            }
        });
        pills
    }

    fn queue(weak: &std::rc::Weak<RefCell<Pills>>, p: &mut Pills) {
        if p.queued {
            return;
        }
        p.queued = true;
        let weak = weak.clone();
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(p) = weak.upgrade() {
                let mut p = p.borrow_mut();
                p.queued = false;
                p.relayout();
            }
        });
    }

    /// Shows these folders (their places are filled in here).
    pub fn set(&mut self, mut dirs: Vec<LibDir>) {
        if dirs.len() != self.model.row_count() {
            self.widths.clear();
            self.place(&mut dirs);
            self.model.set_vec(dirs);
            return;
        }
        self.place(&mut dirs);
        for (i, d) in dirs.into_iter().enumerate() {
            if self.model.row_data(i).as_ref() != Some(&d) {
                self.model.set_row_data(i, d);
            }
        }
    }

    /// Marks the folder waited on (None: none).
    pub fn set_waiting(&mut self, i: Option<usize>) {
        for r in 0..self.model.row_count() {
            if let Some(mut d) = self.model.row_data(r) {
                if d.waiting != (Some(r) == i) {
                    d.waiting = Some(r) == i;
                    self.model.set_row_data(r, d);
                }
            }
        }
    }

    fn place(&self, dirs: &mut [LibDir]) {
        let widths: Vec<f32> = (0..dirs.len())
            .map(|i| self.widths.get(i).copied().unwrap_or(0.0))
            .collect();
        let groups: Vec<u8> = dirs.iter().map(|d| d.remote as u8).collect();
        let l = layout(&widths, &groups, self.room, GAP, MAX_LINES);
        for (d, p) in dirs.iter_mut().zip(&l.places) {
            d.x = p.x;
            d.line = p.line as i32;
        }
        if let Some(ui) = self.ui.upgrade() {
            let b = ui.global::<Browser>();
            b.set_pill_lines(l.lines.max(1) as i32);
            b.set_pills_width(l.width);
        }
    }

    fn relayout(&mut self) {
        let dirs: Vec<LibDir> = self.model.iter().collect();
        self.set(dirs);
    }
}

/// Where one pill goes: its left edge, and the line it is on (from 0).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub x: f32,
    pub line: usize,
}

/// The pills laid out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    /// One for each pill, in the order given.
    pub places: Vec<Place>,
    /// How many lines there are.
    pub lines: usize,
    /// How wide the longest line is (more than the room when they scroll).
    pub width: f32,
}

/// Lays out pills `widths` wide, of groups `groups` (the same length), in
/// a room `room` wide, `gap` apart. Each group starts a new line, and
/// keeps its pills in the order given, the groups in the order they first
/// appear.
pub fn layout(widths: &[f32], groups: &[u8], room: f32, gap: f32, max_lines: usize) -> Layout {
    let n = widths.len().min(groups.len());
    if n == 0 {
        return Layout::default();
    }
    // The groups in order of first appearance, and the pills in that order.
    let mut order_of_groups: Vec<u8> = Vec::new();
    for &g in &groups[..n] {
        if !order_of_groups.contains(&g) {
            order_of_groups.push(g);
        }
    }
    let order: Vec<usize> = order_of_groups
        .iter()
        .flat_map(|&g| (0..n).filter(move |&i| groups[i] == g))
        .collect();
    let max_lines = max_lines.max(order_of_groups.len());
    let fit = |limit: f32| -> Layout {
        let mut places = vec![Place::default(); n];
        let (mut line, mut end, mut width) = (0usize, 0f32, 0f32);
        let mut prev: Option<usize> = None;
        for &i in &order {
            let w = widths[i].max(0.0);
            let x = match prev {
                None => 0.0,
                Some(p) if groups[p] != groups[i] || end + gap + w > limit => {
                    line += 1;
                    0.0
                }
                Some(_) => end + gap,
            };
            places[i] = Place { x, line };
            end = x + w;
            width = width.max(end);
            prev = Some(i);
        }
        Layout {
            places,
            lines: line + 1,
            width,
        }
    };
    let first = fit(room);
    if first.lines <= max_lines {
        return first;
    }
    // Too many lines: find the narrowest lines that make few enough. With
    // every group on one line each, the count is the number of groups.
    let mut lo = room.max(0.0);
    let mut hi = widths[..n].iter().map(|w| w.max(0.0) + gap).sum::<f32>();
    for _ in 0..40 {
        if hi - lo < 0.5 {
            break;
        }
        let mid = (lo + hi) / 2.0;
        if fit(mid).lines <= max_lines {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    fit(hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(l: &Layout) -> Vec<usize> {
        l.places.iter().map(|p| p.line).collect()
    }

    #[test]
    fn fits_on_one_line() {
        let l = layout(&[50.0, 60.0, 40.0], &[0, 0, 0], 300.0, 6.0, 3);
        assert_eq!(l.lines, 1);
        assert_eq!(
            l.places.iter().map(|p| p.x).collect::<Vec<_>>(),
            [0.0, 56.0, 122.0]
        );
        assert_eq!(l.width, 162.0);
    }

    #[test]
    fn wraps_at_the_edge() {
        let l = layout(&[100.0, 100.0, 100.0], &[0, 0, 0], 210.0, 6.0, 3);
        assert_eq!(lines(&l), [0, 0, 1]);
        assert_eq!(l.places[2].x, 0.0);
        assert_eq!(l.lines, 2);
    }

    #[test]
    fn each_group_starts_a_line() {
        // Shares (1) listed between local folders (0): locals come first.
        let l = layout(&[40.0, 40.0, 40.0, 40.0], &[0, 1, 0, 1], 500.0, 6.0, 3);
        assert_eq!(lines(&l), [0, 1, 0, 1]);
        assert_eq!(l.places[0].x, 0.0);
        assert_eq!(l.places[2].x, 46.0);
        assert_eq!(l.places[1].x, 0.0);
        assert_eq!(l.places[3].x, 46.0);
    }

    #[test]
    fn too_many_lines_scroll_sideways() {
        let l = layout(&[100.0; 10], &[0; 10], 210.0, 6.0, 3);
        assert_eq!(l.lines, 3);
        assert!(l.width > 210.0);
        // As narrow as three lines allow: four pills on the longest.
        assert!((l.width - 418.0).abs() < 1.0, "{}", l.width);
    }

    #[test]
    fn every_group_gets_a_line() {
        let l = layout(&[50.0, 50.0, 50.0], &[0, 1, 2], 1000.0, 6.0, 2);
        assert_eq!(l.lines, 3);
    }

    #[test]
    fn nothing_to_lay_out() {
        assert_eq!(layout(&[], &[], 100.0, 6.0, 3), Layout::default());
    }
}
