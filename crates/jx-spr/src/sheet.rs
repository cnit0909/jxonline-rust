//! A sprite from one picture with all frames in a grid, and a RON file that describes it.

use crate::{Sharp, Spr, SprFrame};

/// The RON file beside the picture. Lengths are in pixels of the picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// Width and height of one frame.
    pub frame: (u32, u32),
    /// Frames in one row of the picture.
    pub columns: u32,
    /// Frames of all directions. The frames of one direction follow each other.
    pub frames: u32,
    pub directions: u16,
    /// Time of one frame. With 0 the picture is not an animation of the map.
    pub frame_ms: u16,
    /// The point of a frame that stands on the place of the object.
    pub anchor: (i32, i32),
    /// Size on the screen of one pixel. With 0.5 the picture has twice the detail.
    pub scale: f32,
}

impl Sheet {
    /// Reads a RON struct with numbers and pairs of numbers, for example
    /// `(frame: (64, 96), columns: 8, frames: 16, directions: 8, frame_ms: 90, anchor: (32, 90), scale: 0.5)`.
    /// Only `frame` must be there.
    pub fn parse(ron: &str) -> Result<Self, String> {
        let mut text = Text::new(ron)?;
        let mut sheet = Sheet {
            frame: (0, 0),
            columns: 1,
            frames: 1,
            directions: 1,
            frame_ms: 0,
            anchor: (0, 0),
            scale: 1.0,
        };
        let mut seen = Vec::new();
        text.take("(")?;
        while !text.next_is(")") {
            let name = text.next()?;
            text.take(":")?;
            match name.as_str() {
                "frame" => sheet.frame = text.pair()?,
                "columns" => sheet.columns = text.number()?,
                "frames" => sheet.frames = text.number()?,
                "directions" => sheet.directions = text.number()?,
                "frame_ms" => sheet.frame_ms = text.number()?,
                "anchor" => sheet.anchor = text.pair()?,
                "scale" => sheet.scale = text.number()?,
                _ => return Err(format!("{name}: unknown field")),
            }
            if seen.contains(&name) {
                return Err(format!("{name}: is there twice"));
            }
            seen.push(name);
            if !text.next_is(")") {
                text.take(",")?;
            }
        }
        text.take(")")?;
        if let Some(more) = text.0.pop() {
            return Err(format!("{more}: is after the end"));
        }
        sheet.check()?;
        Ok(sheet)
    }

    fn check(&self) -> Result<(), String> {
        let must = |ok: bool, text: &str| if ok { Ok(()) } else { Err(text.to_string()) };
        must(self.frame.0 > 0 && self.frame.1 > 0, "frame: missing or empty")?;
        must(self.columns > 0, "columns: must be more than 0")?;
        must(self.frames > 0, "frames: must be more than 0")?;
        must(self.directions > 0, "directions: must be more than 0")?;
        must(self.frames % u32::from(self.directions) == 0, "frames: each direction needs the same number")?;
        must(self.scale.is_finite() && self.scale > 0.0, "scale: must be more than 0")?;
        let (w, h) = self.size();
        must(w <= i16::MAX as u32 && h <= i16::MAX as u32, "frame: too large on the screen")
    }

    /// Size of a frame on the screen.
    fn size(&self) -> (u32, u32) {
        let size = |pixels: u32| ((pixels as f32 * self.scale).round() as u32).max(1);
        (size(self.frame.0), size(self.frame.1))
    }

    /// Cuts the picture (RGBA8) into the frames.
    pub fn cut(&self, width: u32, height: u32, rgba: &[u8]) -> Result<Spr, String> {
        let (fw, fh) = self.frame;
        let rows = self.frames.div_ceil(self.columns);
        let fits = |count: u32, size: u32, room: u32| u64::from(count) * u64::from(size) <= u64::from(room);
        if !fits(self.columns.min(self.frames), fw, width) || !fits(rows, fh, height) {
            return Err(format!("the picture of {width}x{height} is too small for the frames"));
        }
        if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
            return Err("the picture is not complete".into());
        }
        let (w, h) = self.size();
        let row_len = fw as usize * 4;
        let frames = (0..self.frames)
            .map(|index| {
                let (left, top) = ((index % self.columns * fw) as usize, (index / self.columns * fh) as usize);
                let mut full = Vec::with_capacity(row_len * fh as usize);
                for y in 0..fh as usize {
                    let from = ((top + y) * width as usize + left) * 4;
                    full.extend_from_slice(&rgba[from..from + row_len]);
                }
                let frame = |rgba, sharp| SprFrame {
                    width: w as u16,
                    height: h as u16,
                    offset_x: 0,
                    offset_y: 0,
                    rgba,
                    sharp,
                };
                if (w, h) == (fw, fh) {
                    frame(full, None)
                } else {
                    let small = resize(&full, (fw, fh), (w, h));
                    frame(small, Some(Sharp { width: fw, height: fh, rgba: full }))
                }
            })
            .collect();
        let on_screen = |pixels: i32| (pixels as f32 * self.scale).round() as i16;
        Ok(Spr {
            width: w as u16,
            height: h as u16,
            center_x: on_screen(self.anchor.0),
            center_y: on_screen(self.anchor.1),
            anchored: true,
            directions: self.directions,
            interval: self.frame_ms,
            frames,
        })
    }
}

/// Each new pixel is the mean of the pixels that it covers. A clear pixel gives no color.
fn resize(rgba: &[u8], (fw, fh): (u32, u32), (w, h): (u32, u32)) -> Vec<u8> {
    let covered = |at: u32, from: u32, to: u32| {
        let first = (u64::from(at) * u64::from(from) / u64::from(to)) as u32;
        let end = (u64::from(at + 1) * u64::from(from)).div_ceil(u64::from(to)) as u32;
        first..end.clamp(first + 1, from.max(first + 1))
    };
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        for x in 0..w {
            let (mut color, mut alpha, mut count) = ([0u32; 3], 0u32, 0u32);
            for sy in covered(y, fh, h) {
                for sx in covered(x, fw, w) {
                    let at = (sy as usize * fw as usize + sx as usize) * 4;
                    let a = u32::from(rgba[at + 3]);
                    for (sum, &value) in color.iter_mut().zip(&rgba[at..at + 3]) {
                        *sum += u32::from(value) * a;
                    }
                    alpha += a;
                    count += 1;
                }
            }
            out.extend(color.map(|sum| (sum / alpha.max(1)) as u8));
            out.push((alpha / count) as u8);
        }
    }
    out
}

/// The words and signs of a RON file, the last one first.
struct Text(Vec<String>);

impl Text {
    fn new(ron: &str) -> Result<Self, String> {
        let mut words = Vec::new();
        for line in ron.trim_start_matches('\u{feff}').lines() {
            let line = line.split("//").next().unwrap_or_default();
            let mut word = String::new();
            for c in line.chars().chain([' ']) {
                if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '+') {
                    word.push(c);
                    continue;
                }
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                match c {
                    '(' | ')' | ':' | ',' => words.push(c.to_string()),
                    c if c.is_whitespace() => {}
                    c => return Err(format!("{c}: is not expected")),
                }
            }
        }
        words.reverse();
        Ok(Self(words))
    }

    fn next(&mut self) -> Result<String, String> {
        self.0.pop().ok_or_else(|| "the end is missing".to_string())
    }

    fn next_is(&self, sign: &str) -> bool {
        self.0.last().is_some_and(|word| word == sign)
    }

    fn take(&mut self, sign: &str) -> Result<(), String> {
        let word = self.next()?;
        if word == sign { Ok(()) } else { Err(format!("{word}: expected {sign}")) }
    }

    fn number<T: std::str::FromStr>(&mut self) -> Result<T, String> {
        let word = self.next()?;
        word.parse().map_err(|_| format!("{word}: is not a valid number here"))
    }

    fn pair<T: std::str::FromStr>(&mut self) -> Result<(T, T), String> {
        self.take("(")?;
        let first = self.number()?;
        self.take(",")?;
        let second = self.number()?;
        if self.next_is(",") {
            self.take(",")?;
        }
        self.take(")")?;
        Ok((first, second))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [200, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 100, 255];
    const CLEAR: [u8; 4] = [90, 90, 90, 0];

    #[test]
    fn reads_all_fields_of_the_ron_file() {
        let ron = "// a wolf\n(\n  frame: (64, 96), columns: 8,\n  frames: 16, directions: 8, frame_ms: 90,\n  anchor: (32, -4,), scale: 0.5,\n)\n";
        let sheet = Sheet {
            frame: (64, 96),
            columns: 8,
            frames: 16,
            directions: 8,
            frame_ms: 90,
            anchor: (32, -4),
            scale: 0.5,
        };
        assert_eq!(Sheet::parse(ron), Ok(sheet));
        let short = Sheet::parse("(frame: (2, 1))").unwrap();
        assert_eq!((short.columns, short.frames, short.directions, short.scale), (1, 1, 1, 1.0));
    }

    #[test]
    fn a_wrong_file_says_which_field_is_wrong() {
        for (ron, text) in [
            ("()", "frame"),
            ("(frame: (2, 2), size: 1)", "size"),
            ("(frame: (2, 2), frame: (2, 2))", "twice"),
            ("(frame: (2, x))", "x"),
            ("(frame: (2, 2), frames: 5, directions: 2)", "direction"),
            ("(frame: (2, 2), scale: 0)", "scale"),
            ("(frame: (2, 2), columns: 0)", "columns"),
            ("(frame: (2, 2)", "end"),
            ("(frame: (2, 2)) 5", "after the end"),
            ("(frame: [2, 2])", "["),
        ] {
            let err = Sheet::parse(ron).unwrap_err();
            assert!(err.contains(text), "{ron}: {err}");
        }
    }

    #[test]
    fn cuts_the_frames_row_after_row() {
        // Two columns, and the last place of the second row stays empty.
        let picture = [RED, BLUE, BLUE, CLEAR].concat();
        let spr = Sheet::parse("(frame: (1, 1), columns: 2, frames: 3, frame_ms: 80)").unwrap().cut(2, 2, &picture).unwrap();
        assert_eq!(spr.frames.iter().map(|f| f.rgba.as_slice()).collect::<Vec<_>>(), [RED, BLUE, BLUE]);
        assert_eq!((spr.width, spr.height, spr.interval, spr.directions), (1, 1, 80, 1));
        assert!(spr.frames[0].sharp.is_none());

        let err = Sheet::parse("(frame: (1, 1), columns: 2, frames: 5)").unwrap().cut(2, 2, &picture);
        assert!(err.is_err_and(|err| err.contains("too small")));
    }

    #[test]
    fn a_scaled_picture_keeps_its_detail_and_takes_less_room() {
        let picture = [RED, RED, CLEAR, BLUE, RED, RED, CLEAR, BLUE].concat();
        let spr = Sheet::parse("(frame: (4, 2), anchor: (2, 2), scale: 0.5)").unwrap().cut(4, 2, &picture).unwrap();
        let f = &spr.frames[0];
        assert_eq!((spr.width, spr.height, f.width, f.height), (2, 1, 2, 1));
        assert_eq!(spr.ref_spot(), (1, 1));
        // The clear pixels do not make the blue ones grey.
        assert_eq!(f.rgba, [200, 0, 0, 255, 0, 0, 100, 127]);
        let sharp = f.sharp.as_ref().unwrap();
        assert_eq!((sharp.width, sharp.height, sharp.rgba.as_slice()), (4, 2, picture.as_slice()));
    }

    /// Without an anchor, a large `.spr` stands on (160, 192). A sheet always says its anchor.
    #[test]
    fn the_anchor_of_a_large_sheet_can_be_its_corner() {
        let picture = vec![0; 200 * 4];
        let spr = Sheet::parse("(frame: (200, 1))").unwrap().cut(200, 1, &picture).unwrap();
        assert_eq!(spr.ref_spot(), (0, 0));
    }
}
