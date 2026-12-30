//! Reusable single-line text (`TextField`) and bounded integer (`NumberField`) input buffers.
//!
//! Pure data structures independent of Bevy UI nodes, usable inside both `ModalPrompt`
//! and inline UI fields (shop quantities, trade silver, KTC cart, minimap coordinates).

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;

/// Result of feeding one [`KeyboardInput`] event into [`TextField`] or [`NumberField`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputOutcome {
    Unchanged,
    Changed,
    Submit,
    Cancel,
}

/// Truncate a single-line string cleanly on a UTF-8 character boundary to at most `max_bytes`.
/// Replaces `\r`/`\n` with spaces and trims outer whitespace.
pub fn truncate_utf8_bytes(input: &str, max_bytes: usize) -> String {
    let cleaned = input.replace(['\r', '\n'], " ");
    let trimmed = cleaned.trim();
    if trimmed.len() <= max_bytes {
        return trimmed.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    trimmed[..end].to_string()
}

/// Single-line UTF-8 text input buffer with byte/character limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextField {
    pub value: String,
    pub max_bytes: usize,
    pub max_chars: usize,
    pub allow_spaces: bool,
}

impl Default for TextField {
    fn default() -> Self {
        Self::new()
    }
}

impl TextField {
    pub fn new() -> Self {
        Self {
            value: String::new(),
            max_bytes: usize::MAX,
            max_chars: usize::MAX,
            allow_spaces: true,
        }
    }

    pub fn with_initial(mut self, text: impl Into<String>) -> Self {
        self.value.clear();
        self.push_str(&text.into());
        self
    }

    pub fn with_max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_bytes = max_bytes;
        self.enforce_limits();
        self
    }

    pub fn with_max_chars(mut self, max_chars: usize) -> Self {
        self.max_chars = max_chars;
        self.enforce_limits();
        self
    }

    pub fn with_allow_spaces(mut self, allow_spaces: bool) -> Self {
        self.allow_spaces = allow_spaces;
        if !allow_spaces {
            self.value.retain(|c| !c.is_whitespace());
        }
        self
    }

    fn enforce_limits(&mut self) {
        let mut kept = String::with_capacity(self.value.len().min(self.max_bytes));
        let mut chars = 0usize;
        for ch in self.value.chars() {
            if ch.is_control() || (!self.allow_spaces && ch.is_whitespace()) {
                continue;
            }
            if chars + 1 > self.max_chars || kept.len() + ch.len_utf8() > self.max_bytes {
                break;
            }
            kept.push(ch);
            chars += 1;
        }
        self.value = kept;
    }

    pub fn push_char(&mut self, ch: char) -> bool {
        if ch.is_control() || (!self.allow_spaces && ch.is_whitespace()) {
            return false;
        }
        if self.value.chars().count() >= self.max_chars {
            return false;
        }
        if self.value.len().saturating_add(ch.len_utf8()) > self.max_bytes {
            return false;
        }
        self.value.push(ch);
        true
    }

    pub fn push_str(&mut self, s: &str) -> bool {
        let mut changed = false;
        for ch in s.chars() {
            if self.push_char(ch) {
                changed = true;
            }
        }
        changed
    }

    pub fn pop(&mut self) -> bool {
        self.value.pop().is_some()
    }

    pub fn clear(&mut self) {
        self.value.clear();
    }

    pub fn trimmed(&self) -> &str {
        self.value.trim()
    }

    pub fn display_with_caret(&self, focused: bool) -> String {
        if focused {
            format!("{}_", self.value)
        } else {
            self.value.clone()
        }
    }

    pub fn handle_key(&mut self, ev: &KeyboardInput) -> InputOutcome {
        if ev.state != ButtonState::Pressed {
            return InputOutcome::Unchanged;
        }
        match &ev.logical_key {
            Key::Enter => InputOutcome::Submit,
            Key::Escape => InputOutcome::Cancel,
            Key::Backspace => {
                if self.pop() {
                    InputOutcome::Changed
                } else {
                    InputOutcome::Unchanged
                }
            }
            Key::Space => {
                if self.push_char(' ') {
                    InputOutcome::Changed
                } else {
                    InputOutcome::Unchanged
                }
            }
            Key::Character(s) => {
                if self.push_str(s.as_str()) {
                    InputOutcome::Changed
                } else {
                    InputOutcome::Unchanged
                }
            }
            _ => InputOutcome::Unchanged,
        }
    }
}

/// Bounded non-negative integer input buffer (`[min, max]`).
///
/// Tracks `pristine` so typing a digit immediately after opening replaces a default/initial
/// value (e.g. typing `25` into a `1..=500` box yields `25`, not `125`), while `Enter`
/// submits the initial value as-is and `Backspace` edits digit-by-digit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberField {
    pub min: i64,
    pub max: i64,
    pub raw: String,
    pristine: bool,
}

impl NumberField {
    pub fn new(min: i64, max: i64) -> Self {
        let (min, max) = if min <= max { (min, max) } else { (max, min) };
        Self {
            min,
            max,
            raw: String::new(),
            pristine: true,
        }
    }

    pub fn with_initial(mut self, value: i64) -> Self {
        self.set_value(value);
        self.pristine = true;
        self
    }

    pub fn value(&self) -> i64 {
        if self.raw.is_empty() {
            return 0i64.clamp(self.min, self.max);
        }
        self.raw
            .parse::<i64>()
            .unwrap_or(self.max)
            .clamp(self.min, self.max)
    }

    pub fn set_value(&mut self, value: i64) {
        let v = value.clamp(self.min, self.max);
        self.raw = v.to_string();
        self.pristine = false;
    }

    pub fn step(&mut self, delta: i64) -> bool {
        let prev = self.value();
        let next = prev.saturating_add(delta).clamp(self.min, self.max);
        self.set_value(next);
        next != prev
    }

    pub fn set_min(&mut self) -> bool {
        let prev = self.value();
        self.set_value(self.min);
        self.value() != prev
    }

    pub fn set_max(&mut self) -> bool {
        let prev = self.value();
        self.set_value(self.max);
        self.value() != prev
    }

    pub fn push_digit(&mut self, ch: char) -> bool {
        if !ch.is_ascii_digit() {
            return false;
        }
        let digit = (ch as u8 - b'0') as i64;
        let current = if self.pristine || self.raw.is_empty() {
            0i64
        } else {
            self.raw.parse::<i64>().unwrap_or(self.max)
        };
        let next = current
            .saturating_mul(10)
            .saturating_add(digit)
            .min(self.max);
        let next_raw = next.to_string();
        let changed = self.pristine || self.raw != next_raw;
        self.pristine = false;
        self.raw = next_raw;
        changed
    }

    pub fn pop(&mut self) -> bool {
        self.pristine = false;
        self.raw.pop().is_some()
    }

    pub fn display_with_caret(&self, focused: bool) -> String {
        let text = if self.raw.is_empty() {
            self.value().to_string()
        } else {
            self.raw.clone()
        };
        if focused {
            format!("{text}_")
        } else {
            text
        }
    }

    pub fn handle_key(&mut self, ev: &KeyboardInput) -> InputOutcome {
        if ev.state != ButtonState::Pressed {
            return InputOutcome::Unchanged;
        }
        match &ev.logical_key {
            Key::Enter => InputOutcome::Submit,
            Key::Escape => InputOutcome::Cancel,
            Key::Backspace => {
                if self.pop() {
                    InputOutcome::Changed
                } else {
                    InputOutcome::Unchanged
                }
            }
            Key::ArrowUp => {
                if self.step(1) {
                    InputOutcome::Changed
                } else {
                    InputOutcome::Unchanged
                }
            }
            Key::ArrowDown => {
                if self.step(-1) {
                    InputOutcome::Changed
                } else {
                    InputOutcome::Unchanged
                }
            }
            Key::Character(s) => {
                let mut changed = false;
                for ch in s.chars() {
                    if self.push_digit(ch) {
                        changed = true;
                    }
                }
                if changed {
                    InputOutcome::Changed
                } else {
                    InputOutcome::Unchanged
                }
            }
            _ => InputOutcome::Unchanged,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::Entity;
    use bevy::prelude::KeyCode;

    fn key_event(logical_key: Key) -> KeyboardInput {
        KeyboardInput {
            key_code: KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified),
            logical_key,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }

    #[test]
    fn text_field_handles_vietnamese_utf8_limits_and_keys() {
        let mut tf = TextField::new().with_max_bytes(10).with_max_chars(6);
        assert_eq!(tf.handle_key(&key_event(Key::Character("Đ".into()))), InputOutcome::Changed);
        assert_eq!(tf.handle_key(&key_event(Key::Character("ồ".into()))), InputOutcome::Changed);
        assert_eq!(tf.handle_key(&key_event(Key::Space)), InputOutcome::Changed);
        assert_eq!(tf.handle_key(&key_event(Key::Character("HK".into()))), InputOutcome::Changed);
        assert_eq!(tf.value, "Đồ HK"); // bytes: 2 + 3 + 1 + 2 = 8 bytes, 5 chars

        // Multi-byte Vietnamese char (3 bytes) would exceed 10 bytes -> rejected cleanly.
        assert_eq!(tf.handle_key(&key_event(Key::Character("ệ".into()))), InputOutcome::Unchanged);
        // 1-byte ASCII char fits within both 10 bytes and 6 chars.
        assert_eq!(tf.handle_key(&key_event(Key::Character("1".into()))), InputOutcome::Changed);
        assert_eq!(tf.value, "Đồ HK1");
        // Now at 6 chars -> another char rejected.
        assert_eq!(tf.handle_key(&key_event(Key::Character("2".into()))), InputOutcome::Unchanged);

        // Backspace, Enter, Escape
        assert_eq!(tf.handle_key(&key_event(Key::Backspace)), InputOutcome::Changed);
        assert_eq!(tf.value, "Đồ HK");
        assert_eq!(tf.handle_key(&key_event(Key::Enter)), InputOutcome::Submit);
        assert_eq!(tf.handle_key(&key_event(Key::Escape)), InputOutcome::Cancel);
    }

    #[test]
    fn truncate_utf8_bytes_preserves_valid_vietnamese_boundaries() {
        let s = "đ".repeat(200); // 400 bytes
        let cut = truncate_utf8_bytes(&s, 255);
        assert!(cut.len() <= 255);
        assert_eq!(cut.len(), 254);
        assert!(std::str::from_utf8(cut.as_bytes()).is_ok());

        assert_eq!(truncate_utf8_bytes("  Ban\nkiem\r\nvang  ", 255), "Ban kiem  vang");
    }

    #[test]
    fn number_field_clamps_steps_and_ignores_non_digits() {
        let mut nf = NumberField::new(1, 500);
        assert_eq!(nf.value(), 1);

        // Non-digit ignored
        assert_eq!(nf.handle_key(&key_event(Key::Character("a".into()))), InputOutcome::Unchanged);
        // Type 25
        assert_eq!(nf.handle_key(&key_event(Key::Character("2".into()))), InputOutcome::Changed);
        assert_eq!(nf.handle_key(&key_event(Key::Character("5".into()))), InputOutcome::Changed);
        assert_eq!(nf.value(), 25);

        // Typing another '9' -> 259; another '9' -> clamped to 500
        assert_eq!(nf.handle_key(&key_event(Key::Character("9".into()))), InputOutcome::Changed);
        assert_eq!(nf.value(), 259);
        assert_eq!(nf.handle_key(&key_event(Key::Character("9".into()))), InputOutcome::Changed);
        assert_eq!(nf.value(), 500);

        // Step down/up and min/max
        assert_eq!(nf.handle_key(&key_event(Key::ArrowDown)), InputOutcome::Changed);
        assert_eq!(nf.value(), 499);
        assert!(nf.set_max());
        assert_eq!(nf.value(), 500);
        assert!(nf.set_min());
        assert_eq!(nf.value(), 1);

        // Backspace to empty falls back to min (1)
        assert_eq!(nf.handle_key(&key_event(Key::Backspace)), InputOutcome::Changed);
        assert_eq!(nf.value(), 1);
        assert_eq!(nf.handle_key(&key_event(Key::Enter)), InputOutcome::Submit);
        assert_eq!(nf.handle_key(&key_event(Key::Escape)), InputOutcome::Cancel);
    }
}
