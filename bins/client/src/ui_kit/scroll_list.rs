//! Reusable scroll-list state (`ScrollListState`) and mouse-wheel line converter.
//!
//! Shared across party, guild, friend, quest, rank, nearby, and chat lists so every
//! list clamps offsets, tracks selection, and computes scrollbar thumb geometry identically.

use std::ops::Range;

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::MessageReader;

/// Pure scroll-list state managing viewport offset, selection, and scrollbar thumb ratio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrollListState {
    pub offset: usize,
    pub selected: Option<usize>,
    pub visible_rows: usize,
    pub total_items: usize,
}

impl Default for ScrollListState {
    fn default() -> Self {
        Self::new(8)
    }
}

impl ScrollListState {
    pub fn new(visible_rows: usize) -> Self {
        Self {
            offset: 0,
            selected: None,
            visible_rows: visible_rows.max(1),
            total_items: 0,
        }
    }

    pub fn set_total(&mut self, total: usize) {
        self.total_items = total;
        self.clamp();
    }

    pub fn set_visible_rows(&mut self, rows: usize) {
        self.visible_rows = rows.max(1);
        self.clamp();
    }

    /// Maximum valid scroll offset.
    pub fn max_offset(&self) -> usize {
        self.total_items.saturating_sub(self.visible_rows)
    }

    /// Clamp `offset` to `0..=max_offset()` and drop `selected` if out of bounds.
    pub fn clamp(&mut self) {
        let max = self.max_offset();
        if self.offset > max {
            self.offset = max;
        }
        if self.selected.is_some_and(|idx| idx >= self.total_items) {
            self.selected = None;
        }
    }

    /// Shift `offset` by `delta` rows (`+` scrolls down, `-` scrolls up).
    /// Returns `true` when `offset` changed.
    pub fn scroll_by(&mut self, delta: isize) -> bool {
        let prev = self.offset;
        let max = self.max_offset();
        let next = if delta >= 0 {
            prev.saturating_add(delta as usize).min(max)
        } else {
            prev.saturating_sub(delta.unsigned_abs())
        };
        self.offset = next;
        next != prev
    }

    /// Apply a mouse-wheel Y delta (`> 0.0` scrolls up, `< 0.0` scrolls down).
    pub fn scroll_wheel(&mut self, wheel_y: f32) -> bool {
        if wheel_y.abs() < f32::EPSILON {
            return false;
        }
        let step = wheel_y.abs().ceil().max(1.0) as isize;
        if wheel_y > 0.0 {
            self.scroll_by(-step)
        } else {
            self.scroll_by(step)
        }
    }

    /// Slice range of items currently visible in the list viewport.
    pub fn visible_range(&self) -> Range<usize> {
        let start = self.offset.min(self.total_items);
        let end = start.saturating_add(self.visible_rows).min(self.total_items);
        start..end
    }

    /// Select an absolute item index (ignored if out of range).
    pub fn select(&mut self, idx: Option<usize>) {
        self.selected = idx.filter(|&i| i < self.total_items);
    }

    /// Select the item at visible row `row` (`0..visible_rows`), returning its absolute index.
    pub fn select_visible_row(&mut self, row: usize) -> Option<usize> {
        if row >= self.visible_rows {
            return None;
        }
        let abs = self.offset.saturating_add(row);
        if abs < self.total_items {
            self.selected = Some(abs);
            Some(abs)
        } else {
            None
        }
    }

    /// Adjust `offset` minimally so the currently selected item lies inside `visible_range()`.
    pub fn ensure_selected_visible(&mut self) {
        let Some(sel) = self.selected else {
            return;
        };
        if sel < self.offset {
            self.offset = sel;
        } else if sel >= self.offset.saturating_add(self.visible_rows) {
            self.offset = sel.saturating_add(1).saturating_sub(self.visible_rows);
        }
        self.clamp();
    }

    /// Normalized `(start_frac, size_frac)` in `0.0..=1.0` for positioning a `.spr` scrollbar thumb.
    pub fn thumb_ratio(&self) -> (f32, f32) {
        if self.total_items <= self.visible_rows || self.total_items == 0 {
            return (0.0, 1.0);
        }
        let size = (self.visible_rows as f32 / self.total_items as f32).clamp(0.1, 1.0);
        let max = self.max_offset() as f32;
        let progress = (self.offset as f32 / max).clamp(0.0, 1.0);
        let start = progress * (1.0 - size);
        (start, size)
    }
}

/// Convert pending Bevy [`MouseWheel`] events into a unified line-scroll delta.
pub fn wheel_line_delta(wheel: &mut MessageReader<MouseWheel>) -> f32 {
    wheel
        .read()
        .map(|w| match w.unit {
            MouseScrollUnit::Line => w.y,
            MouseScrollUnit::Pixel => w.y / 20.0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_list_clamps_selects_and_computes_thumb_ratio() {
        let mut list = ScrollListState::new(4);
        assert_eq!(list.visible_range(), 0..0);
        assert_eq!(list.thumb_ratio(), (0.0, 1.0));

        list.set_total(10);
        assert_eq!(list.max_offset(), 6);
        assert_eq!(list.visible_range(), 0..4);
        assert_eq!(list.thumb_ratio(), (0.0, 0.4));

        // Scroll down 3 rows
        assert!(list.scroll_by(3));
        assert_eq!(list.visible_range(), 3..7);
        assert_eq!(list.select_visible_row(2), Some(5));
        assert_eq!(list.selected, Some(5));

        // Scroll past end clamps to max_offset (6)
        assert!(list.scroll_by(50));
        assert_eq!(list.offset, 6);
        assert_eq!(list.visible_range(), 6..10);
        let (start, size) = list.thumb_ratio();
        assert!((start - 0.6).abs() < 1e-5 && (size - 0.4).abs() < 1e-5);

        // Ensure selected (5) scrolls back into view
        list.ensure_selected_visible();
        assert_eq!(list.offset, 5);

        // Wheel up (+1.0) decreases offset, wheel down (-2.0) increases offset
        assert!(list.scroll_wheel(1.0));
        assert_eq!(list.offset, 4);
        assert!(list.scroll_wheel(-2.0));
        assert_eq!(list.offset, 6);

        // Shrinking total_items clamps offset and drops out-of-range selection
        list.set_total(3);
        assert_eq!(list.offset, 0);
        assert_eq!(list.selected, None);
        assert_eq!(list.visible_range(), 0..3);
        assert_eq!(list.thumb_ratio(), (0.0, 1.0));
    }
}
