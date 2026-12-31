// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Rasterization: a `blueice_paint::Frame` (a display list) -> actual
//! RGBA8 pixels, per `phase-4-human-rendering-path/PLAN.md` (the step
//! `research/paint.md` explicitly left for later, since both reference
//! engines keep it a distinct stage from paint itself).
//!
//! Font loading/parsing lives in `blueice-font`, shared with
//! `blueice-layout` so both stages agree on exactly how wide a given
//! run of text is (see that crate's module docs for the real bug this
//! fixed -- layout used to approximate widths independently of what
//! got rasterized here, and the two disagreed visibly for bold text).
//! This crate only rasterizes: given the font `blueice-font` loaded,
//! walk each glyph's bitmap into the pixel buffer. Text positioning
//! still has one approximation of its own: layout doesn't compute real
//! ascent/descent metrics (see `blueice-layout::text`'s module docs),
//! so this module assumes a fixed ascent ratio (`ASSUMED_ASCENT_RATIO`)
//! for baseline placement rather than per-font-file real metrics.
//! Colors are composited assuming everything drawn is either fully
//! opaque or blended with simple linear alpha -- `blueice-css`'s color
//! parsing never actually produces a non-255 alpha today (no
//! `rgba()`/`hsla()` functions are in the MVP CSS value scope), so this
//! is forward-looking correctness, not yet exercised by real content.

mod shapes;

use blueice_font::{font_for_char_in, web::WebFontId};
use blueice_paint::{Color, Frame, PaintCommand};
use std::cell::RefCell;
use std::collections::VecDeque;

/// Where an upright character's baseline is in its cell, as a fraction of the font size: the
/// em box of an ideograph hangs from the top of the cell.
const UPRIGHT_ASCENT_RATIO: f64 = 0.86;
#[derive(Clone, Copy, Eq, PartialEq)]
struct PixelClip {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl PixelClip {
    fn overlap(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    fn expanded(self, radius: i64) -> Self {
        Self {
            left: self.left - radius,
            top: self.top - radius,
            right: self.right + radius,
            bottom: self.bottom + radius,
        }
    }

    fn empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    fn intersect(self, rect: blueice_paint::Rect) -> Self {
        if ![rect.x, rect.y, rect.width, rect.height]
            .iter()
            .all(|value| value.is_finite())
            || rect.width <= 0.0
            || rect.height <= 0.0
        {
            return Self {
                right: self.left,
                bottom: self.top,
                ..self
            };
        }
        let left = self.left.max(rect.x.ceil() as i64);
        let top = self.top.max(rect.y.ceil() as i64);
        Self {
            left,
            top,
            right: self
                .right
                .min((rect.x + rect.width).ceil() as i64)
                .max(left),
            bottom: self
                .bottom
                .min((rect.y + rect.height).ceil() as i64)
                .max(top),
        }
    }
}

mod round_clip;

const BACKGROUND: [u8; 4] = [255, 255, 255, 255];

struct TextRun<'a> {
    x: f64,
    y: f64,
    text: &'a str,
    color: Color,
    font_size_px: f64,
    bold: bool,
    italic: bool,
    face: Option<WebFontId>,
    rtl: bool,
    orient: blueice_paint::TextOrient,
    breadth: f64,
    features: blueice_font::FeaturesId,
}

impl TextRun<'_> {
    /// How far to smear and slant a glyph of `font` to give the run the weight and slant it asks
    /// for: a page's own face is made bold and slanted when the run asks, and so is a bundled face
    /// that exists in Regular only (the CJK and script faces). Bundled DejaVu has its own.
    fn synthesized_style(&self, font: blueice_font::Glyphs) -> (i64, f64) {
        let synthesize = self.face.is_some() || blueice_font::is_regular_only_fallback(font);
        let smear = if synthesize && self.bold {
            (self.font_size_px / 20.0).max(1.0).round() as i64
        } else {
            0
        };
        (smear, if synthesize && self.italic { 0.2 } else { 0.0 })
    }
}

/// An RGBA8, row-major pixel buffer -- the engine's final rendered
/// output for one frame, ready to hand to a frontend's presentation
/// surface (a `softbuffer` window for the reference frontend; a
/// platform-native texture import for a later real frontend, per
/// `research/frontend-ipc.md`).
#[derive(Debug, Clone, PartialEq)]
pub struct Pixmap {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl From<PixelClip> for shapes::Clip {
    fn from(c: PixelClip) -> Self {
        shapes::Clip {
            left: c.left,
            top: c.top,
            right: c.right,
            bottom: c.bottom,
        }
    }
}

impl Pixmap {
    fn canvas(&mut self) -> shapes::Canvas<'_> {
        shapes::Canvas {
            width: self.width,
            height: self.height,
            pixels: &mut self.pixels,
        }
    }

    fn filled(width: u32, height: u32, color: [u8; 4]) -> Self {
        Pixmap {
            width,
            height,
            pixels: vec![color; width as usize * height as usize].into_flattened(),
        }
    }

    fn blank(width: u32, height: u32) -> Self {
        Self::filled(width, height, BACKGROUND)
    }

    pub fn get_pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let idx = ((y * self.width + x) * 4) as usize;
        [
            self.pixels[idx],
            self.pixels[idx + 1],
            self.pixels[idx + 2],
            self.pixels[idx + 3],
        ]
    }

    fn set_pixel_blended(&mut self, x: i64, y: i64, color: [u8; 4], clip: PixelClip) {
        let [r, g, b, a] = color;
        if x < clip.left || y < clip.top || x >= clip.right || y >= clip.bottom || a == 0 {
            return;
        }
        let idx = ((y as u32 * self.width + x as u32) * 4) as usize;
        if a == 255 {
            self.pixels[idx..idx + 4].copy_from_slice(&[r, g, b, 255]);
            return;
        }
        let a = a as u32;
        let inv = 255 - a;
        for (i, channel) in [r, g, b].into_iter().enumerate() {
            let existing = self.pixels[idx + i] as u32;
            self.pixels[idx + i] = ((channel as u32 * a + existing * inv) / 255) as u8;
        }
    }

    fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: Color, clip: PixelClip) {
        let Color::Rgba(r, g, b, a) = color else {
            return;
        };
        let (x0, y0) = (
            (x.round() as i64).max(clip.left),
            (y.round() as i64).max(clip.top),
        );
        let (x1, y1) = (
            ((x + w).round() as i64).min(clip.right),
            ((y + h).round() as i64).min(clip.bottom),
        );
        for py in y0..y1 {
            for px in x0..x1 {
                self.set_pixel_blended(px, py, [r, g, b, a], clip);
            }
        }
    }

    fn draw_text(&mut self, run: TextRun<'_>, clip: PixelClip) {
        let Color::Rgba(r, g, b, a) = run.color else {
            return;
        };
        // A page's own face puts the baseline where its own ascent says (layout aligned the
        // line with the same figure); the bundled fonts keep the assumed ratio.
        let ascent =
            blueice_font::baseline_offset(run.font_size_px, run.bold, run.italic, run.face);
        let baseline_y = run.y + ascent;
        // The glyphs themselves are drawn at the size the face's `size-adjust` makes of it.
        let mut run = run;
        run.font_size_px = blueice_font::adjusted_size(run.font_size_px, run.face);
        // A page face that lacks the weight or slant asked for is made bold by smearing each
        // glyph sideways and slanted by shearing it about the baseline.
        if run.orient != blueice_paint::TextOrient::Horizontal {
            self.draw_vertical_text(&run, ascent, clip, (r, g, b, a));
            return;
        }
        // Arabic and Hebrew are shaped with the font's own tables: joining forms, ligatures,
        // kerning and marks put on their letters. The glyphs come out in screen order.
        if let Some(glyphs) = blueice_font::shape_text(
            run.text,
            run.bold,
            run.italic,
            run.face,
            run.features,
            run.font_size_px as f32,
            run.rtl,
        ) {
            let mut pen_x = run.x;
            for glyph in glyphs {
                let (smear, slant) = run.synthesized_style(glyph.font);
                let (metrics, bitmap) = glyph
                    .font
                    .rasterize_indexed(glyph.id, run.font_size_px as f32);
                let bitmap_top = baseline_y
                    - f64::from(glyph.dy)
                    - (metrics.ymin as f64 + metrics.height as f64);
                let bitmap_left = pen_x + f64::from(glyph.dx) + metrics.xmin as f64;
                for row in 0..metrics.height {
                    for col in 0..metrics.width {
                        let coverage = bitmap[row * metrics.width + col] as u32;
                        if coverage == 0 {
                            continue;
                        }
                        let py = (bitmap_top + row as f64).round() as i64;
                        let shear = (baseline_y - py as f64) * slant;
                        let px = (bitmap_left + col as f64 + shear).round() as i64;
                        for extra in 0..=smear {
                            self.set_pixel_blended(
                                px + extra,
                                py,
                                [r, g, b, ((coverage * a as u32) / 255) as u8],
                                clip,
                            );
                        }
                    }
                }
                pen_x += f64::from(glyph.advance);
            }
            return;
        }
        let mut pen_x = run.x;
        // Characters of other scripts are drawn one at a time; a right-to-left run is drawn
        // backwards, from its last character to its first, brackets mirrored.
        let shaped = blueice_font::shape_in(run.text, run.bold, run.italic, run.face);
        let drawn = if run.rtl {
            std::borrow::Cow::Owned(blueice_font::visual_order(&shaped))
        } else {
            shaped
        };
        for ch in drawn.chars() {
            // Per-character, not once for the whole run: a run can mix
            // scripts (e.g. a CJK sentence with an English word in it),
            // and `blueice-font`'s CJK fallback only kicks in for the
            // specific characters the primary face can't cover.
            let f = font_for_char_in(ch, run.bold, run.italic, run.face);
            let (smear, slant) = run.synthesized_style(f);
            let (metrics, bitmap) = f.rasterize(ch, run.font_size_px as f32);
            let bitmap_top = baseline_y - (metrics.ymin as f64 + metrics.height as f64);
            let bitmap_left = pen_x + metrics.xmin as f64;
            for row in 0..metrics.height {
                for col in 0..metrics.width {
                    let coverage = bitmap[row * metrics.width + col] as u32;
                    if coverage == 0 {
                        continue;
                    }
                    let py = (bitmap_top + row as f64).round() as i64;
                    let shear = (baseline_y - py as f64) * slant;
                    let px = (bitmap_left + col as f64 + shear).round() as i64;
                    for extra in 0..=smear {
                        self.set_pixel_blended(
                            px + extra,
                            py,
                            [r, g, b, ((coverage * a as u32) / 255) as u8],
                            clip,
                        );
                    }
                }
            }
            pen_x += metrics.advance_width as f64;
        }
    }

    /// A few characters set side by side in the room of one upright character (`text-combine-
    /// upright`): the run is drawn horizontally, squeezed sideways to one em when it is wider
    /// (the glyphs keep their height), and centred in the box across the line and in the em-high
    /// cell at its top.
    fn draw_combined_text(
        &mut self,
        run: &TextRun<'_>,
        clip: PixelClip,
        (r, g, b, a): (u8, u8, u8, u8),
    ) {
        let em = run.font_size_px;
        let shaped = blueice_font::shape_in(run.text, run.bold, run.italic, run.face);
        let natural: f64 = shaped
            .chars()
            .map(|c| {
                font_for_char_in(c, run.bold, run.italic, run.face)
                    .metrics(c, em as f32)
                    .advance_width as f64
            })
            .sum();
        let squeeze = if natural > em { em / natural } else { 1.0 };
        let mut pen_x = run.x + run.breadth / 2.0 - natural * squeeze / 2.0;
        let baseline = run.y + em * UPRIGHT_ASCENT_RATIO;
        for ch in shaped.chars() {
            let f = font_for_char_in(ch, run.bold, run.italic, run.face);
            let (smear, _) = run.synthesized_style(f);
            let (metrics, bitmap) = f.rasterize(ch, em as f32);
            if metrics.width > 0 && metrics.height > 0 {
                // Each destination column is the mean of the source columns it covers.
                let dest_width = ((metrics.width as f64 * squeeze).round() as usize).max(1);
                let left = pen_x + metrics.xmin as f64 * squeeze;
                for row in 0..metrics.height {
                    for dc in 0..dest_width {
                        let from = dc as f64 * metrics.width as f64 / dest_width as f64;
                        let to = (dc + 1) as f64 * metrics.width as f64 / dest_width as f64;
                        let (first, last) = (
                            from.floor() as usize,
                            (to.ceil() as usize).min(metrics.width),
                        );
                        let mut sum = 0.0;
                        for col in first..last {
                            let overlap =
                                (to.min((col + 1) as f64) - from.max(col as f64)).max(0.0);
                            sum += overlap * f64::from(bitmap[row * metrics.width + col]);
                        }
                        let coverage = (sum / (to - from)).round() as u32;
                        if coverage == 0 {
                            continue;
                        }
                        let px = (left + dc as f64).round() as i64;
                        let py = (baseline - (metrics.ymin as f64 + metrics.height as f64)
                            + row as f64)
                            .round() as i64;
                        for extra in 0..=smear {
                            self.set_pixel_blended(
                                px + extra,
                                py,
                                [r, g, b, ((coverage * a as u32) / 255) as u8],
                                clip,
                            );
                        }
                    }
                }
            }
            pen_x += metrics.advance_width as f64 * squeeze;
        }
    }

    /// Text in a vertical line. Sideways, the run is the horizontal text turned a quarter
    /// clockwise: its baseline is a vertical line `ascent` inside the right edge of the run's
    /// box, the letters' tops face right and the text runs down from the box's top. Upright, each
    /// character is drawn as it is on a horizontal line, one below the other, centred across the
    /// box, in its vertical presentation form where it has one.
    fn draw_vertical_text(
        &mut self,
        run: &TextRun<'_>,
        ascent: f64,
        clip: PixelClip,
        (r, g, b, a): (u8, u8, u8, u8),
    ) {
        if run.orient == blueice_paint::TextOrient::Combined {
            self.draw_combined_text(run, clip, (r, g, b, a));
            return;
        }
        let ccw = run.orient == blueice_paint::TextOrient::SidewaysCcw;
        let sideways = run.orient != blueice_paint::TextOrient::Upright;
        let shaped = blueice_font::shape_in(run.text, run.bold, run.italic, run.face);
        // Turned clockwise the letters' tops face right, so the baseline is `ascent` inside the
        // right edge and the text runs down from the top of the box; turned the other way the
        // tops face left, the baseline is `ascent` inside the left edge and the text climbs from
        // the bottom (`run.y`).
        let baseline_x = if ccw {
            run.x + ascent
        } else {
            run.x + run.breadth - ascent
        };
        // Upright text is set as a whole from the font's vertical layout: its `vert` alternates,
        // pair kerning (`vkrn`), proportional widths (`vpal`) and per-glyph offsets.
        if !sideways {
            let size = run.font_size_px as f32;
            if let Some(glyphs) = blueice_font::vertical_glyphs(
                run.text,
                run.bold,
                run.italic,
                run.face,
                run.features,
                size,
            ) {
                let mut pen = run.y;
                for glyph in glyphs {
                    let (smear, _) = run.synthesized_style(glyph.font);
                    let (metrics, bitmap) = glyph.font.rasterize_indexed(glyph.id, size);
                    let origin_x = run.x + run.breadth / 2.0 + f64::from(glyph.dx);
                    let origin_y = pen + f64::from(glyph.dy);
                    for row in 0..metrics.height {
                        for col in 0..metrics.width {
                            let coverage = bitmap[row * metrics.width + col] as u32;
                            if coverage == 0 {
                                continue;
                            }
                            let dx = metrics.xmin as f64 + col as f64;
                            let up = (metrics.ymin as f64 + metrics.height as f64) - row as f64;
                            let (px, py) = (
                                (origin_x + dx).round() as i64,
                                (origin_y - up).round() as i64,
                            );
                            for extra in 0..=smear {
                                self.set_pixel_blended(
                                    px + extra,
                                    py,
                                    [r, g, b, ((coverage * a as u32) / 255) as u8],
                                    clip,
                                );
                            }
                        }
                    }
                    pen += f64::from(glyph.advance);
                }
                return;
            }
        }
        let mut pen = run.y;
        for original in shaped.chars() {
            let size = run.font_size_px as f32;
            let f = font_for_char_in(original, run.bold, run.italic, run.face);
            let (smear, _) = run.synthesized_style(f);
            // An upright character is set from the font's own vertical layout (`vmtx`, `VORG`,
            // `vert`): the glyph it has for a vertical line, how far the pen moves, and where the
            // glyph hangs from the pen.
            let cell = match f {
                blueice_font::Glyphs::Static(font) if !sideways => {
                    blueice_font::vertical_cell(font, original).map(|cell| (font, cell))
                }
                _ => None,
            };
            // Without an alternate in the font, a presentation form of the character, if some
            // face has it.
            let form = blueice_font::vertical_form(original);
            let use_form = !sideways
                && form != original
                && !cell.is_some_and(|(_, c)| c.alternate)
                && font_for_char_in(form, run.bold, run.italic, run.face).has_glyph(form);
            let (metrics, bitmap, advance, origin_x, origin_y) = match cell {
                Some((font, cell)) if !use_form => {
                    let (metrics, bitmap) = font.rasterize_indexed(cell.id, size);
                    (
                        metrics,
                        bitmap,
                        f64::from(cell.advance * size),
                        run.x + run.breadth / 2.0 + f64::from(cell.dx * size),
                        pen + f64::from(cell.dy * size),
                    )
                }
                _ => {
                    let ch = if use_form { form } else { original };
                    let glyphs = font_for_char_in(ch, run.bold, run.italic, run.face);
                    let (metrics, bitmap) = glyphs.rasterize(ch, size);
                    let advance = metrics.advance_width as f64;
                    // Where this character's origin (on its baseline) is.
                    let (origin_x, origin_y) = if sideways {
                        (baseline_x, pen)
                    } else {
                        (
                            run.x + run.breadth / 2.0 - advance / 2.0,
                            pen + run.font_size_px * UPRIGHT_ASCENT_RATIO,
                        )
                    };
                    (metrics, bitmap, advance, origin_x, origin_y)
                }
            };
            for row in 0..metrics.height {
                for col in 0..metrics.width {
                    let coverage = bitmap[row * metrics.width + col] as u32;
                    if coverage == 0 {
                        continue;
                    }
                    let dx = metrics.xmin as f64 + col as f64;
                    let up = (metrics.ymin as f64 + metrics.height as f64) - row as f64;
                    let (px, py) = if ccw {
                        (
                            (origin_x - up).round() as i64,
                            (origin_y - dx - 1.0).round() as i64,
                        )
                    } else if sideways {
                        (
                            (origin_x + up - 1.0).round() as i64,
                            (origin_y + dx).round() as i64,
                        )
                    } else {
                        (
                            (origin_x + dx).round() as i64,
                            (origin_y - up).round() as i64,
                        )
                    };
                    for extra in 0..=smear {
                        self.set_pixel_blended(
                            px + extra,
                            py,
                            [r, g, b, ((coverage * a as u32) / 255) as u8],
                            clip,
                        );
                    }
                }
            }
            if ccw {
                pen -= advance;
            } else {
                pen += advance;
            }
        }
    }

    /// Encodes this pixmap as PNG bytes in memory -- the shared
    /// implementation behind [`Pixmap::save_png`] and used directly by
    /// callers with no reason to touch the filesystem at all, e.g.
    /// `blueice_engine::automation_service`'s `Screenshot` command
    /// (base64-encoded onto a JSON wire reply) and `blueice-mcp-server`'s
    /// own `screenshot` tool, which previously round-tripped through a
    /// temp file for the same in-memory bytes this returns directly.
    pub fn encode_png(&self) -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
            writer
                .write_image_data(&self.pixels)
                .map_err(std::io::Error::other)?;
        }
        Ok(bytes)
    }

    /// Encodes this pixmap as a PNG file -- not needed by the reference
    /// frontend itself (it blits straight from `pixels`), but a
    /// deliberately-kept public capability: it's how this crate's own
    /// correctness can be checked by actually looking at the image
    /// (during development, or for a future automated screenshot
    /// comparison) rather than only by per-pixel assertions.
    pub fn save_png(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path, self.encode_png()?)
    }
}

/// Rasterizes `frame`'s paint commands, in order, onto a white
/// `frame.width` x `frame.height` canvas.
pub fn rasterize(frame: &Frame) -> Pixmap {
    let mut pixmap = Pixmap::blank(frame.width.ceil() as u32, frame.height.ceil() as u32);
    draw_commands(&mut pixmap, &frame.commands);
    pixmap
}

/// `a` applied after `b`, for `[a, b, c, d, e, f]` affine matrices.
fn multiply(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

/// The index of the command closing the group opened at `open`, for nested `is_open`/`is_close` pairs.
fn matching_pop(
    commands: &[PaintCommand],
    open: usize,
    is_open: impl Fn(&PaintCommand) -> bool,
    is_close: impl Fn(&PaintCommand) -> bool,
) -> usize {
    let mut depth = 0usize;
    for (i, command) in commands.iter().enumerate().skip(open) {
        if is_open(command) {
            depth += 1;
        } else if is_close(command) {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
    }
    commands.len()
}

/// The index of the `PopBlur` that closes the `PushBlur` at `open`.
fn matching_pop_blur(commands: &[PaintCommand], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, command) in commands.iter().enumerate().skip(open) {
        match command {
            PaintCommand::PushBlur { .. } => depth += 1,
            PaintCommand::PopBlur => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    commands.len()
}

/// The index of the `PopTransform` that closes the `PushTransform` at `open`.
fn matching_pop_transform(commands: &[PaintCommand], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, command) in commands.iter().enumerate().skip(open) {
        match command {
            PaintCommand::PushTransform { .. } => depth += 1,
            PaintCommand::PopTransform => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    commands.len()
}

/// A group drawn on its own: premultiplied colour and coverage per pixel, 0 to 1. The group is
/// drawn twice, over black and over white; what shows through of each recovers both (over
/// black a pixel is colour * alpha, over white it is that plus 1 - alpha).
struct Layer {
    width: usize,
    height: usize,
    coverage: PixelClip,
    /// `r, g, b, a` per pixel, colour premultiplied by `a`.
    data: Vec<f32>,
}

impl Layer {
    fn render(width: u32, height: u32, group: &[PaintCommand]) -> Layer {
        let mut over_black = Pixmap::filled(width, height, [0, 0, 0, 255]);
        let mut over_white = Pixmap::filled(width, height, [255, 255, 255, 255]);
        draw_commands(&mut over_black, group);
        draw_commands(&mut over_white, group);
        let mut data = vec![0.0; width as usize * height as usize * 4];
        let mut coverage = PixelClip {
            left: i64::from(width),
            top: i64::from(height),
            right: 0,
            bottom: 0,
        };
        // Most effect layers cover only a small part of the viewport. A block
        // that retained both backing colors is transparent without per-pixel blending.
        const BLOCK_PIXELS: usize = 64;
        const BLOCK_BYTES: usize = BLOCK_PIXELS * 4;
        const BLACK: [[u8; 4]; BLOCK_PIXELS] = [[0, 0, 0, 255]; BLOCK_PIXELS];
        const WHITE: [u8; BLOCK_BYTES] = [255; BLOCK_BYTES];
        let blocks = over_black
            .pixels
            .chunks(BLOCK_BYTES)
            .zip(over_white.pixels.chunks(BLOCK_BYTES));
        for (block, (black, white)) in blocks.enumerate() {
            if black == &BLACK.as_flattened()[..black.len()] && white == &WHITE[..white.len()] {
                continue;
            }
            let pixels = black.chunks_exact(4).zip(white.chunks_exact(4));
            for (offset, (black, white)) in pixels.enumerate() {
                let index = block * BLOCK_PIXELS + offset;
                let spread = (f32::from(white[0]) - f32::from(black[0])
                    + (f32::from(white[1]) - f32::from(black[1]))
                    + (f32::from(white[2]) - f32::from(black[2])))
                    / (3.0 * 255.0);
                let alpha = (1.0 - spread).clamp(0.0, 1.0);
                if alpha > 0.0 {
                    let x = (index % width as usize) as i64;
                    let y = (index / width as usize) as i64;
                    coverage.left = coverage.left.min(x);
                    coverage.top = coverage.top.min(y);
                    coverage.right = coverage.right.max(x + 1);
                    coverage.bottom = coverage.bottom.max(y + 1);
                }
                data[index * 4..index * 4 + 4].copy_from_slice(&[
                    f32::from(black[0]) / 255.0,
                    f32::from(black[1]) / 255.0,
                    f32::from(black[2]) / 255.0,
                    alpha,
                ]);
            }
        }
        Layer {
            width: width as usize,
            height: height as usize,
            coverage,
            data,
        }
    }

    /// A Gaussian blur of standard deviation `sigma` pixels, over all four channels.
    fn blur(&mut self, sigma: f64, clip: PixelClip) {
        let source = self.coverage;
        if source.empty() {
            return;
        }
        let radius = (sigma * 3.0).ceil().max(1.0) as i64;
        let viewport = PixelClip {
            left: 0,
            top: 0,
            right: self.width as i64,
            bottom: self.height as i64,
        };
        let destination = clip.overlap(viewport).overlap(source.expanded(radius));
        if destination.empty() {
            self.coverage = destination;
            return;
        }
        let mut kernel: Vec<f32> = (-radius..=radius)
            .map(|offset| (-(offset as f64).powi(2) / (2.0 * sigma * sigma)).exp() as f32)
            .collect();
        let total: f32 = kernel.iter().sum();
        kernel.iter_mut().for_each(|weight| *weight /= total);

        let rows = destination.expanded(radius).overlap(source);
        let row_width = (destination.right - destination.left) as usize;
        let mut scratch = vec![[0.0f32; 4]; (rows.bottom - rows.top) as usize * row_width];
        // Compute the overlapping kernel ranges once per column. The hot loop
        // can then accumulate contiguous RGBA samples without testing bounds.
        let columns: Vec<_> = (destination.left..destination.right)
            .map(|x| {
                let start = x - radius;
                let left = start.max(source.left);
                let right = (x + radius + 1).min(source.right);
                (left as usize..right as usize, (left - start) as usize)
            })
            .collect();
        let input = self.data.as_chunks::<4>().0;
        for (y, scratch_row) in (rows.top..rows.bottom).zip(scratch.chunks_exact_mut(row_width)) {
            let offset = y as usize * self.width;
            let row = &input[offset..offset + self.width];
            for (sample, (columns, start)) in scratch_row.iter_mut().zip(&columns) {
                let weights = &kernel[*start..*start + columns.len()];
                let mut sum = [0.0; 4];
                for (&[r, g, b, a], &weight) in row[columns.clone()].iter().zip(weights) {
                    sum[0] += r * weight;
                    sum[1] += g * weight;
                    sum[2] += b * weight;
                    sum[3] += a * weight;
                }
                *sample = sum;
            }
        }

        // The vertical pass accumulates whole contiguous rows in the same
        // kernel order as a per-pixel convolution.
        let scratch = scratch.as_flattened();
        let scratch_stride = row_width * 4;
        for y in destination.top..destination.bottom {
            let first_row = (y - radius).max(rows.top);
            let last_row = (y + radius + 1).min(rows.bottom);
            let offset = (y as usize * self.width + destination.left as usize) * 4;
            let out = &mut self.data[offset..offset + scratch_stride];
            out.fill(0.0);
            for source_y in first_row..last_row {
                let weight = kernel[(source_y - y + radius) as usize];
                let offset = (source_y - rows.top) as usize * scratch_stride;
                let source_row = &scratch[offset..offset + scratch_stride];
                for (output, &value) in out.iter_mut().zip(source_row) {
                    *output += value * weight;
                }
            }
        }
        self.coverage = destination;
    }

    /// The layer's pixel at `(x, y)` as `[premultiplied rgb in 0..255, alpha]`.
    fn texel(&self, x: i64, y: i64) -> Option<[f64; 4]> {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return None;
        }
        let i = (y as usize * self.width + x as usize) * 4;
        Some([
            f64::from(self.data[i]) * 255.0,
            f64::from(self.data[i + 1]) * 255.0,
            f64::from(self.data[i + 2]) * 255.0,
            f64::from(self.data[i + 3]),
        ])
    }
}

/// Blends a premultiplied colour of coverage `alpha` over pixel `(x, y)`.
fn blend_premultiplied(pixmap: &mut Pixmap, x: i64, y: i64, color: [f64; 3], alpha: f64) {
    if alpha <= 0.002 {
        return;
    }
    let i = ((y as u32 * pixmap.width + x as u32) * 4) as usize;
    for (k, c) in color.iter().enumerate() {
        let blended = c + f64::from(pixmap.pixels[i + k]) * (1.0 - alpha);
        pixmap.pixels[i + k] = blended.round().clamp(0.0, 255.0) as u8;
    }
}

struct CachedBlur {
    group: Vec<PaintCommand>,
    sigma: f64,
    clip: PixelClip,
    layer: Layer,
}

thread_local! {
    // A popup can change the viewport without changing an expensive blur behind it.
    static BLUR_CACHE: RefCell<VecDeque<CachedBlur>> = const { RefCell::new(VecDeque::new()) };
}

fn composite_blur(pixmap: &mut Pixmap, layer: &Layer) {
    let draw = layer.coverage;
    for y in draw.top..draw.bottom {
        for x in draw.left..draw.right {
            if let Some([r, g, b, a]) = layer.texel(x, y) {
                blend_premultiplied(pixmap, x, y, [r, g, b], a);
            }
        }
    }
}

/// Draws `group` blurred by a Gaussian of standard deviation `sigma`.
fn draw_blurred(pixmap: &mut Pixmap, group: &[PaintCommand], sigma: f64, clip: PixelClip) {
    if group.is_empty() || !(sigma.is_finite() && sigma > 0.0) {
        return draw_commands_clipped(pixmap, group, clip);
    }
    const MAX_CACHE_BYTES: usize = 96 * 1024 * 1024;
    const MIN_CACHE_WORK: f64 = 20_000_000.0;
    let cacheable = (clip.right - clip.left) as f64 * (clip.bottom - clip.top) as f64 * sigma
        >= MIN_CACHE_WORK
        && pixmap.width as usize * pixmap.height as usize * size_of::<[f32; 4]>()
            <= MAX_CACHE_BYTES;
    if cacheable {
        let cached = BLUR_CACHE.with(|slot| {
            let mut cache = slot.borrow_mut();
            let index = cache.iter().position(|entry| {
                entry.layer.width == pixmap.width as usize
                    && entry.layer.height == pixmap.height as usize
                    && entry.clip == clip
                    && entry.sigma == sigma
                    && entry.group == group
            })?;
            cache.remove(index)
        });
        if let Some(entry) = cached {
            composite_blur(pixmap, &entry.layer);
            BLUR_CACHE.with(|slot| slot.borrow_mut().push_front(entry));
            return;
        }
    }

    let mut layer = Layer::render(pixmap.width, pixmap.height, group);
    layer.blur(sigma, clip);
    composite_blur(pixmap, &layer);
    if cacheable && !layer.coverage.empty() {
        BLUR_CACHE.with(|slot| {
            let mut cache = slot.borrow_mut();
            let bytes = |layer: &Layer| layer.data.len() * size_of::<f32>();
            while cache.len() >= 2
                || bytes(&layer) + cache.iter().map(|entry| bytes(&entry.layer)).sum::<usize>()
                    > MAX_CACHE_BYTES
            {
                cache.pop_back();
            }
            cache.push_front(CachedBlur {
                group: group.to_vec(),
                sigma,
                clip,
                layer,
            });
        });
    }
}

/// Draws `group` with its coverage multiplied by the gradients in `layers` over `rect`.
fn draw_masked(
    pixmap: &mut Pixmap,
    group: &[PaintCommand],
    rect: blueice_paint::Rect,
    layers: &[blueice_css::Gradient],
    intersect: bool,
    clip: PixelClip,
) {
    if group.is_empty() {
        return;
    }
    let (w, h) = (pixmap.width, pixmap.height);
    let mut layer = Layer::render(w, h, group);
    let draw = clip.overlap(layer.coverage);
    if draw.empty() {
        return;
    }
    // Each mask layer is a gradient drawn on a transparent picture; its alpha is the mask.
    let mut combined: Option<Vec<f32>> = None;
    for gradient in layers {
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        shapes::Canvas {
            width: w,
            height: h,
            pixels: &mut pixels,
        }
        .gradient(
            rect,
            &[(0.0, 0.0); 4],
            gradient,
            shapes::Clip {
                left: 0,
                top: 0,
                right: i64::from(w),
                bottom: i64::from(h),
            },
        );
        let alpha: Vec<f32> = pixels
            .chunks_exact(4)
            .map(|p| f32::from(p[3]) / 255.0)
            .collect();
        combined = Some(match combined {
            None => alpha,
            Some(below) => below
                .iter()
                .zip(&alpha)
                .map(|(b, a)| if intersect { b * a } else { a + b * (1.0 - a) })
                .collect(),
        });
    }
    if let Some(mask) = combined {
        for (pixel, m) in layer.data.chunks_exact_mut(4).zip(mask) {
            pixel.iter_mut().for_each(|c| *c *= m);
        }
    }
    for y in draw.top..draw.bottom {
        for x in draw.left..draw.right {
            if let Some([r, g, b, a]) = layer.texel(x, y) {
                blend_premultiplied(pixmap, x, y, [r, g, b], a);
            }
        }
    }
}

/// An unblurred, untransformed group: just draws it, within `clip`.
fn draw_commands_clipped(pixmap: &mut Pixmap, group: &[PaintCommand], clip: PixelClip) {
    let mut with_clip = vec![PaintCommand::PushClip {
        rect: blueice_paint::Rect {
            x: clip.left as f64,
            y: clip.top as f64,
            width: (clip.right - clip.left) as f64,
            height: (clip.bottom - clip.top) as f64,
        },
    }];
    with_clip.extend(group.iter().cloned());
    with_clip.push(PaintCommand::PopClip);
    draw_commands(pixmap, &with_clip);
}

/// Draws `group` through `matrix` onto `pixmap`, carrying its pixels across with a bilinear
/// sample (see [`Layer`]).
fn draw_transformed(
    pixmap: &mut Pixmap,
    group: &[PaintCommand],
    matrix: [f64; 6],
    clip: PixelClip,
) {
    let [a, b, c, d, e, f] = matrix;
    let det = a * d - b * c;
    if group.is_empty()
        || !det.is_finite()
        || det.abs() < 1e-9
        || clip.right <= clip.left
        || clip.bottom <= clip.top
    {
        return;
    }
    let layer = Layer::render(pixmap.width, pixmap.height, group);
    if layer.coverage.empty() {
        return;
    }
    let transform_bounds = |bounds: PixelClip| {
        let (left, top, right, bottom) = (
            bounds.left as f64,
            bounds.top as f64,
            bounds.right as f64,
            bounds.bottom as f64,
        );
        let corners = [(left, top), (right, top), (left, bottom), (right, bottom)]
            .map(|(x, y)| (a * x + c * y + e, b * x + d * y + f));
        PixelClip {
            left: corners
                .iter()
                .map(|p| p.0)
                .fold(f64::INFINITY, f64::min)
                .floor() as i64,
            right: corners
                .iter()
                .map(|p| p.0)
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil() as i64,
            top: corners
                .iter()
                .map(|p| p.1)
                .fold(f64::INFINITY, f64::min)
                .floor() as i64,
            bottom: corners
                .iter()
                .map(|p| p.1)
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil() as i64,
        }
    };
    // Keep the bilinear edge pixels and the original transformed viewport clip.
    let draw = clip
        .overlap(transform_bounds(layer.coverage.expanded(1)))
        .overlap(transform_bounds(PixelClip {
            left: 0,
            top: 0,
            right: i64::from(pixmap.width),
            bottom: i64::from(pixmap.height),
        }));
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    let (ie, i_f) = (-(ia * e + ic * f), -(ib * e + id * f));
    for y in draw.top..draw.bottom {
        for x in draw.left..draw.right {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let (u, v) = (ia * px + ic * py + ie - 0.5, ib * px + id * py + i_f - 0.5);
            let (x0, y0) = (u.floor(), v.floor());
            let (fx, fy) = (u - x0, v - y0);
            // Outside the source rectangle counts as transparent, so edges fade.
            let mut sum = [0.0f64; 4];
            for (dx, dy, weight) in [
                (0, 0, (1.0 - fx) * (1.0 - fy)),
                (1, 0, fx * (1.0 - fy)),
                (0, 1, (1.0 - fx) * fy),
                (1, 1, fx * fy),
            ] {
                if let Some(t) = layer.texel(x0 as i64 + dx, y0 as i64 + dy) {
                    for (slot, value) in sum.iter_mut().zip(t) {
                        *slot += value * weight;
                    }
                }
            }
            blend_premultiplied(pixmap, x, y, [sum[0], sum[1], sum[2]], sum[3]);
        }
    }
}

fn draw_commands(pixmap: &mut Pixmap, commands: &[PaintCommand]) {
    let mut clip = PixelClip {
        left: 0,
        top: 0,
        right: i64::from(pixmap.width),
        bottom: i64::from(pixmap.height),
    };
    let mut clips = Vec::new();
    // One entry per open clip: what a rounded clip must restore when it closes.
    let mut rounds: Vec<Option<round_clip::Corners>> = Vec::new();
    let mut index = 0;
    while index < commands.len() {
        let command = &commands[index];
        index += 1;
        match command {
            PaintCommand::PushTransform { matrix } => {
                let end = matching_pop_transform(commands, index - 1);
                draw_transformed(pixmap, &commands[index..end], *matrix, clip);
                index = end + 1;
            }
            PaintCommand::PopTransform | PaintCommand::PopBlur | PaintCommand::PopMask => {}
            PaintCommand::PushMask {
                rect,
                layers,
                intersect,
            } => {
                let end = matching_pop(
                    commands,
                    index - 1,
                    |c| matches!(c, PaintCommand::PushMask { .. }),
                    |c| matches!(c, PaintCommand::PopMask),
                );
                draw_masked(
                    pixmap,
                    &commands[index..end],
                    *rect,
                    layers,
                    *intersect,
                    clip,
                );
                index = end + 1;
            }
            PaintCommand::PushBlur { radius } => {
                let end = matching_pop_blur(commands, index - 1);
                draw_blurred(pixmap, &commands[index..end], *radius, clip);
                index = end + 1;
            }
            PaintCommand::PushClip { rect } => {
                clips.push(clip);
                rounds.push(None);
                clip = clip.intersect(*rect);
            }
            PaintCommand::PushRoundClip { rect, radii } => {
                rounds.push(round_clip::Corners::save(pixmap, *rect, radii));
                clips.push(clip);
                clip = clip.intersect(*rect);
            }
            PaintCommand::PopClip => {
                if let Some(previous) = clips.pop() {
                    clip = previous;
                }
                if let Some(Some(corners)) = rounds.pop() {
                    corners.restore_outside_the_arcs(pixmap);
                }
            }
            PaintCommand::Rect { rect, color } => {
                pixmap.fill_rect(rect.x, rect.y, rect.width, rect.height, *color, clip)
            }
            PaintCommand::BorderEdge { rect, color } => {
                pixmap.fill_rect(rect.x, rect.y, rect.width, rect.height, *color, clip)
            }
            PaintCommand::RoundRect { rect, radii, color } => {
                pixmap
                    .canvas()
                    .fill_rrect(*rect, radii, *color, clip.into())
            }
            PaintCommand::RoundBorder {
                rect,
                radii,
                width,
                color,
            } => pixmap
                .canvas()
                .border_ring(*rect, radii, *width, *color, clip.into()),
            PaintCommand::Shadow {
                rect,
                radii,
                dx,
                dy,
                blur,
                spread,
                color,
            } => {
                pixmap
                    .canvas()
                    .shadow(*rect, radii, *dx, *dy, *blur, *spread, *color, clip.into())
            }
            PaintCommand::Gradient {
                rect,
                radii,
                gradient,
            } => pixmap
                .canvas()
                .gradient(*rect, radii, gradient, clip.into()),
            PaintCommand::Image { rect, image, alpha } => {
                pixmap.canvas().image(*rect, image, *alpha, clip.into())
            }
            PaintCommand::Text {
                x,
                y,
                text,
                color,
                font_size_px,
                bold,
                italic,
                face,
                rtl,
                orient,
                breadth,
                features,
            } => pixmap.draw_text(
                TextRun {
                    x: *x,
                    y: *y,
                    text,
                    color: *color,
                    font_size_px: *font_size_px,
                    bold: *bold,
                    italic: *italic,
                    face: face.map(WebFontId::from_u32),
                    rtl: *rtl,
                    orient: *orient,
                    breadth: *breadth,
                    features: blueice_font::FeaturesId::from_u32(*features),
                },
                clip,
            ),
        }
    }
}

fn scale_radii(radii: blueice_paint::Radii, scale: f64) -> blueice_paint::Radii {
    radii.map(|(x, y)| (x * scale, y * scale))
}

/// Rasterize a CSS viewport directly at the requested pixel density. Clipping
/// and glyph rasterization happen after the transform; no full-page bitmap or
/// enlarged low-resolution image is allocated. The caller supplies physical
/// edges separately from the CSS transform, so zoom division/multiplication
/// cannot change the advertised bitmap dimensions. Output is capped at 4096².
pub fn rasterize_viewport(
    frame: &Frame,
    scroll_y: f64,
    pixel_width: u32,
    pixel_height: u32,
    scale: f64,
) -> std::io::Result<Pixmap> {
    rasterize_viewport_culled(frame, scroll_y, pixel_width, pixel_height, scale, true)
}

struct CachedViewport {
    frame: Frame,
    scroll_y: f64,
    scale: f64,
    pixels: Pixmap,
}

thread_local! {
    // Retain one backing buffer on the rendering thread, even across many tabs.
    static VIEWPORT_CACHE: RefCell<Option<CachedViewport>> = const { RefCell::new(None) };
}

/// Reuses the document pixels while focus, caret, and selection overlays change.
/// A different paint command or viewport transform requires a new backing buffer.
pub fn rasterize_viewport_with_overlays(
    frame: Frame,
    overlays: &[PaintCommand],
    scroll_y: f64,
    pixel_width: u32,
    pixel_height: u32,
    scale: f64,
) -> std::io::Result<Pixmap> {
    let mut pixels = VIEWPORT_CACHE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(cached) = slot.as_ref() {
            if cached.scroll_y == scroll_y
                && cached.scale == scale
                && cached.pixels.width == pixel_width
                && cached.pixels.height == pixel_height
                && cached.frame == frame
            {
                return Ok(cached.pixels.clone());
            }
        }
        let pixels = rasterize_viewport(&frame, scroll_y, pixel_width, pixel_height, scale)?;
        *slot = Some(CachedViewport {
            frame,
            scroll_y,
            scale,
            pixels: pixels.clone(),
        });
        Ok::<_, std::io::Error>(pixels)
    })?;
    if !overlays.is_empty() {
        let overlays = viewport_commands(overlays, scroll_y, pixel_height, scale, true);
        draw_commands(&mut pixels, &overlays);
    }
    Ok(pixels)
}

fn rasterize_viewport_culled(
    frame: &Frame,
    scroll_y: f64,
    pixel_width: u32,
    pixel_height: u32,
    scale: f64,
    cull: bool,
) -> std::io::Result<Pixmap> {
    if ![scroll_y, scale].iter().all(|v| v.is_finite())
        || scroll_y < 0.0
        || scale <= 0.0
        || !(1..=4096).contains(&pixel_width)
        || !(1..=4096).contains(&pixel_height)
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Raster viewport exceeds finite pixel limits",
        ));
    }
    let commands = viewport_commands(&frame.commands, scroll_y, pixel_height, scale, cull);
    let mut pixels = Pixmap::blank(pixel_width, pixel_height);
    draw_commands(&mut pixels, &commands);
    Ok(pixels)
}

fn viewport_commands(
    commands: &[PaintCommand],
    scroll_y: f64,
    pixel_height: u32,
    scale: f64,
    cull: bool,
) -> Vec<PaintCommand> {
    let rect = |r: blueice_paint::Rect| blueice_paint::Rect {
        x: r.x * scale,
        y: (r.y - scroll_y) * scale,
        width: r.width * scale,
        height: r.height * scale,
    };
    // Only what can touch the visible band is translated and drawn; a page
    // thousands of pixels tall costs what one screenful does.
    let top = scroll_y;
    let bottom = scroll_y + f64::from(pixel_height) / scale;
    commands
        .iter()
        .filter(|command| !cull || may_reach_band(command, top, bottom))
        .cloned()
        .map(|command| match command {
            PaintCommand::PushClip { rect: r } => PaintCommand::PushClip { rect: rect(r) },
            PaintCommand::PushRoundClip { rect: r, radii } => PaintCommand::PushRoundClip {
                rect: rect(r),
                radii: scale_radii(radii, scale),
            },
            PaintCommand::PopClip => PaintCommand::PopClip,
            PaintCommand::PopTransform => PaintCommand::PopTransform,
            PaintCommand::PopBlur => PaintCommand::PopBlur,
            PaintCommand::PopMask => PaintCommand::PopMask,
            PaintCommand::PushMask {
                rect: r,
                layers,
                intersect,
            } => PaintCommand::PushMask {
                rect: rect(r),
                layers,
                intersect,
            },
            PaintCommand::PushBlur { radius } => PaintCommand::PushBlur {
                radius: radius * scale,
            },
            PaintCommand::PushTransform { matrix } => {
                // Page space -> viewport pixels is `p' = scale * (p - (0, scroll_y))`; the
                // matrix must act the same way on the already mapped points.
                let view = [scale, 0.0, 0.0, scale, 0.0, -scroll_y * scale];
                let unview = [1.0 / scale, 0.0, 0.0, 1.0 / scale, 0.0, scroll_y];
                PaintCommand::PushTransform {
                    matrix: multiply(multiply(view, matrix), unview),
                }
            }
            PaintCommand::Rect { rect: r, color } => PaintCommand::Rect {
                rect: rect(r),
                color,
            },
            PaintCommand::BorderEdge { rect: r, color } => PaintCommand::BorderEdge {
                rect: rect(r),
                color,
            },
            PaintCommand::RoundRect {
                rect: r,
                radii,
                color,
            } => PaintCommand::RoundRect {
                rect: rect(r),
                radii: scale_radii(radii, scale),
                color,
            },
            PaintCommand::RoundBorder {
                rect: r,
                radii,
                width,
                color,
            } => PaintCommand::RoundBorder {
                rect: rect(r),
                radii: scale_radii(radii, scale),
                width: width * scale,
                color,
            },
            PaintCommand::Shadow {
                rect: r,
                radii,
                dx,
                dy,
                blur,
                spread,
                color,
            } => PaintCommand::Shadow {
                rect: rect(r),
                radii: scale_radii(radii, scale),
                dx: dx * scale,
                dy: dy * scale,
                blur: blur * scale,
                spread: spread * scale,
                color,
            },
            PaintCommand::Image {
                rect: r,
                image,
                alpha,
            } => PaintCommand::Image {
                rect: rect(r),
                image,
                alpha,
            },
            PaintCommand::Gradient {
                rect: r,
                radii,
                gradient,
            } => PaintCommand::Gradient {
                rect: rect(r),
                radii: scale_radii(radii, scale),
                gradient,
            },
            PaintCommand::Text {
                x,
                y,
                text,
                color,
                font_size_px,
                bold,
                italic,
                face,
                rtl,
                orient,
                breadth,
                features,
            } => PaintCommand::Text {
                x: x * scale,
                y: (y - scroll_y) * scale,
                text,
                color,
                font_size_px: font_size_px * scale,
                bold,
                italic,
                face,
                rtl,
                orient,
                breadth: breadth * scale,
                features,
            },
        })
        .collect()
}

/// Whether `command` can change a pixel of the band `top..bottom` (in page
/// coordinates). Clip pushes and pops are always kept so they stay balanced;
/// everything else is judged by a deliberately generous vertical extent.
fn may_reach_band(command: &PaintCommand, top: f64, bottom: f64) -> bool {
    let overlaps =
        |y: f64, height: f64, margin: f64| y - margin <= bottom && y + height + margin >= top;
    match command {
        PaintCommand::PushClip { .. }
        | PaintCommand::PushRoundClip { .. }
        | PaintCommand::PopClip
        | PaintCommand::PushTransform { .. }
        | PaintCommand::PopTransform
        | PaintCommand::PushBlur { .. }
        | PaintCommand::PopBlur
        | PaintCommand::PushMask { .. }
        | PaintCommand::PopMask => true,
        PaintCommand::Rect { rect, .. }
        | PaintCommand::BorderEdge { rect, .. }
        | PaintCommand::RoundRect { rect, .. }
        | PaintCommand::RoundBorder { rect, .. }
        | PaintCommand::Image { rect, .. }
        | PaintCommand::Gradient { rect, .. } => overlaps(rect.y, rect.height, 1.0),
        PaintCommand::Shadow {
            rect,
            dy,
            blur,
            spread,
            ..
        } => overlaps(
            rect.y,
            rect.height,
            dy.abs() + blur.abs() * 2.0 + spread.abs() + 1.0,
        ),
        // The text origin may be a top or a baseline and glyphs can overhang
        // it: allow a few font heights either side.
        PaintCommand::Text {
            y, font_size_px, ..
        } => overlaps(*y - font_size_px * 2.0, font_size_px * 4.0, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blueice_paint::Rect;

    #[test]
    fn a_viewport_matches_the_same_rows_of_a_full_page_raster() {
        let rect = |x: f64, y: f64, width: f64, height: f64| Rect {
            x,
            y,
            width,
            height,
        };
        let color = Color::Rgba(30, 90, 200, 255);
        let mut commands = Vec::new();
        for i in 0..40 {
            let y = f64::from(i) * 25.0;
            commands.push(PaintCommand::Rect {
                rect: rect(10.0, y, 80.0, 12.0),
                color,
            });
            commands.push(PaintCommand::Text {
                x: 12.0,
                y: y + 2.0,
                text: format!("row {i}"),
                color: Color::Rgba(0, 0, 0, 255),
                font_size_px: 14.0,
                bold: false,
                italic: false,
                face: None,
                rtl: false,
                orient: blueice_paint::TextOrient::Horizontal,
                breadth: 0.0,
                features: 0,
            });
        }
        let page = frame(100.0, 1000.0, commands.clone());
        let full = rasterize(&page);
        for scroll in [0u32, 130, 333, 360, 700] {
            let view = rasterize_viewport(&page, f64::from(scroll), 100, 200, 1.0).unwrap();
            let start = (scroll * 100 * 4) as usize;
            let end = start + 200 * 100 * 4;
            assert_eq!(view.pixels, full.pixels[start..end], "scroll {scroll}");
        }
    }

    #[test]
    fn skipping_commands_outside_the_band_changes_no_pixel() {
        let mut commands = Vec::new();
        for i in 0..40 {
            let y = f64::from(i) * 25.0;
            commands.push(PaintCommand::Text {
                x: 12.0,
                y,
                text: format!("row {i}"),
                color: Color::Rgba(0, 0, 0, 255),
                font_size_px: 14.0,
                bold: false,
                italic: false,
                face: None,
                rtl: false,
                orient: blueice_paint::TextOrient::Horizontal,
                breadth: 0.0,
                features: 0,
            });
        }
        commands.push(PaintCommand::Shadow {
            rect: Rect {
                x: 20.0,
                y: 300.0,
                width: 60.0,
                height: 30.0,
            },
            radii: [(0.0, 0.0); 4],
            dx: 0.0,
            dy: 40.0,
            blur: 12.0,
            spread: 4.0,
            color: Color::Rgba(0, 0, 0, 200),
        });
        let page = frame(100.0, 1000.0, commands);
        for scroll in [0.0, 130.0, 333.5, 360.0, 700.0] {
            let culled = rasterize_viewport_culled(&page, scroll, 100, 200, 1.0, true).unwrap();
            let all = rasterize_viewport_culled(&page, scroll, 100, 200, 1.0, false).unwrap();
            assert_eq!(culled.pixels, all.pixels, "scroll {scroll}");
        }
    }

    fn frame(width: f64, height: f64, commands: Vec<PaintCommand>) -> Frame {
        Frame {
            width,
            height,
            commands,
        }
    }

    fn rect_cmd(x: f64, y: f64, w: f64, h: f64, color: Color) -> PaintCommand {
        PaintCommand::Rect {
            rect: Rect {
                x,
                y,
                width: w,
                height: h,
            },
            color,
        }
    }

    #[test]
    fn a_rotated_group_is_drawn_at_its_turned_position() {
        // A 40x10 red bar at (10, 20), turned 90 degrees about its own centre (30, 25), is
        // a 10x40 bar from (25, 5) to (35, 45).
        let (cx, cy) = (30.0, 25.0);
        let m = [0.0, 1.0, -1.0, 0.0, cx + cy, cy - cx];
        let f = frame(
            60.0,
            60.0,
            vec![
                PaintCommand::PushTransform { matrix: m },
                rect_cmd(10.0, 20.0, 40.0, 10.0, Color::Rgba(255, 0, 0, 255)),
                PaintCommand::PopTransform,
            ],
        );
        let p = rasterize(&f);
        assert_eq!(
            p.get_pixel(30, 10),
            [255, 0, 0, 255],
            "inside the turned bar"
        );
        assert_eq!(
            p.get_pixel(30, 40),
            [255, 0, 0, 255],
            "inside the turned bar"
        );
        assert_eq!(
            p.get_pixel(15, 25),
            BACKGROUND,
            "where the unturned bar was"
        );
        assert_eq!(
            p.get_pixel(45, 25),
            BACKGROUND,
            "where the unturned bar was"
        );
    }

    #[test]
    fn a_scaled_group_grows_and_keeps_its_colour() {
        let f = frame(
            40.0,
            40.0,
            vec![
                PaintCommand::PushTransform {
                    matrix: [2.0, 0.0, 0.0, 2.0, 0.0, 0.0],
                },
                rect_cmd(5.0, 5.0, 5.0, 5.0, Color::Rgba(0, 0, 255, 255)),
                PaintCommand::PopTransform,
            ],
        );
        let p = rasterize(&f);
        assert_eq!(p.get_pixel(15, 15), [0, 0, 255, 255]);
        assert_eq!(p.get_pixel(5, 5), BACKGROUND);
        assert_eq!(p.get_pixel(25, 25), BACKGROUND);
    }

    #[test]
    fn a_translucent_group_blends_with_what_is_behind_it() {
        let f = frame(
            20.0,
            20.0,
            vec![
                rect_cmd(0.0, 0.0, 20.0, 20.0, Color::Rgba(0, 0, 0, 255)),
                PaintCommand::PushTransform {
                    matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                },
                rect_cmd(5.0, 5.0, 10.0, 10.0, Color::Rgba(255, 255, 255, 128)),
                PaintCommand::PopTransform,
            ],
        );
        let p = rasterize(&f);
        let [r, ..] = p.get_pixel(10, 10);
        assert!(
            (120..=136).contains(&r),
            "half white over black is mid grey, got {r}"
        );
        assert_eq!(p.get_pixel(2, 2), [0, 0, 0, 255]);
    }

    #[test]
    fn a_viewport_raster_applies_a_transform_in_scrolled_scaled_space() {
        let m = [1.0, 0.0, 0.0, 1.0, 10.0, 0.0];
        let f = frame(
            100.0,
            200.0,
            vec![
                PaintCommand::PushTransform { matrix: m },
                rect_cmd(0.0, 100.0, 10.0, 10.0, Color::Rgba(0, 128, 0, 255)),
                PaintCommand::PopTransform,
            ],
        );
        let p = rasterize_viewport(&f, 100.0, 40, 20, 2.0).expect("a raster");
        // Page (10..20, 100..110) is viewport pixels (20..40, 0..20) at 2x.
        assert_eq!(p.get_pixel(30, 10), [0, 128, 0, 255]);
        assert_eq!(p.get_pixel(10, 10), BACKGROUND);
    }

    #[test]
    fn a_blurred_group_spreads_its_colour_beyond_its_edge() {
        let f = frame(
            60.0,
            60.0,
            vec![
                PaintCommand::PushBlur { radius: 3.0 },
                rect_cmd(20.0, 20.0, 20.0, 20.0, Color::Rgba(0, 0, 0, 255)),
                PaintCommand::PopBlur,
            ],
        );
        let p = rasterize(&f);
        let [centre, ..] = p.get_pixel(30, 30);
        let [outside, ..] = p.get_pixel(18, 30);
        let [far, ..] = p.get_pixel(5, 30);
        assert!(centre < 10, "the middle stays dark, got {centre}");
        assert!(
            outside < 250 && outside > 5,
            "the edge has bled outwards, got {outside}"
        );
        assert_eq!(far, 255, "far away is untouched");
        let [on_edge, ..] = p.get_pixel(20, 30);
        assert!(
            (100..=155).contains(&on_edge),
            "a blurred edge is half way, got {on_edge}"
        );
    }

    #[test]
    fn a_wide_blur_keeps_the_same_pixels_inside_the_clip() {
        let group = [
            rect_cmd(1.0, 6.0, 18.0, 9.0, Color::Rgba(255, 0, 25, 160)),
            rect_cmd(21.0, 18.0, 8.0, 19.0, Color::Rgba(0, 125, 255, 255)),
        ];
        let whole = PixelClip {
            left: 0,
            top: 0,
            right: 50,
            bottom: 45,
        };
        let clip = PixelClip {
            left: 11,
            top: 10,
            right: 36,
            bottom: 30,
        };
        let mut uncropped = Pixmap::filled(50, 45, BACKGROUND);
        let mut cropped = Pixmap::filled(50, 45, BACKGROUND);
        draw_blurred(&mut uncropped, &group, 24.0, whole);
        draw_blurred(&mut cropped, &group, 24.0, clip);
        for y in 0..45 {
            for x in 0..50 {
                let wanted = if (11..36).contains(&x) && (10..30).contains(&y) {
                    uncropped.get_pixel(x, y)
                } else {
                    BACKGROUND
                };
                assert_eq!(cropped.get_pixel(x, y), wanted, "({x}, {y})");
            }
        }
    }

    #[test]
    fn an_expensive_blur_is_reused_and_composited_over_the_current_background() {
        let group = [rect_cmd(
            200.0,
            150.0,
            100.0,
            100.0,
            Color::Rgba(255, 0, 0, 255),
        )];
        let clip = PixelClip {
            left: 0,
            top: 0,
            right: 600,
            bottom: 400,
        };
        let mut white = Pixmap::filled(600, 400, BACKGROUND);
        let mut black = Pixmap::filled(600, 400, [0, 0, 0, 255]);
        draw_blurred(&mut white, &group, 100.0, clip);
        let backing = BLUR_CACHE.with(|slot| slot.borrow()[0].layer.data.as_ptr());
        draw_blurred(&mut black, &group, 100.0, clip);
        assert_eq!(
            BLUR_CACHE.with(|slot| slot.borrow()[0].layer.data.as_ptr()),
            backing
        );
        assert_ne!(white.get_pixel(250, 200), black.get_pixel(250, 200));

        let blue = [rect_cmd(
            200.0,
            150.0,
            100.0,
            100.0,
            Color::Rgba(0, 0, 255, 255),
        )];
        let mut changed = Pixmap::filled(600, 400, [0, 0, 0, 255]);
        draw_blurred(&mut changed, &blue, 100.0, clip);
        let pixel = changed.get_pixel(250, 200);
        assert_eq!(pixel[0], 0);
        assert!(pixel[2] > 0);
    }

    #[test]
    fn a_zero_radius_blur_draws_the_group_unchanged() {
        let f = frame(
            20.0,
            20.0,
            vec![
                PaintCommand::PushBlur { radius: 0.0 },
                rect_cmd(5.0, 5.0, 10.0, 10.0, Color::Rgba(0, 0, 0, 255)),
                PaintCommand::PopBlur,
            ],
        );
        let p = rasterize(&f);
        assert_eq!(p.get_pixel(10, 10), [0, 0, 0, 255]);
        assert_eq!(p.get_pixel(4, 10), BACKGROUND);
    }

    #[test]
    fn a_conic_gradient_sweeps_its_colours_clockwise_from_the_top() {
        let stop = |r, g, b, at| blueice_css::ColorStop {
            color: Color::Rgba(r, g, b, 255),
            position: Some(blueice_css::StopPosition::Percent(at)),
        };
        let g = blueice_css::Gradient {
            kind: blueice_css::GradientKind::Conic {
                from: 0.0,
                x: 0.5,
                y: 0.5,
            },
            // Hard stops: each quarter is one colour.
            stops: vec![
                stop(255, 0, 0, 0.0),
                stop(255, 0, 0, 25.0),
                stop(0, 0, 255, 25.0),
                stop(0, 0, 255, 50.0),
                stop(0, 128, 0, 50.0),
                stop(0, 128, 0, 75.0),
                stop(255, 255, 0, 75.0),
                stop(255, 255, 0, 100.0),
            ],
        };
        let f = frame(
            40.0,
            40.0,
            vec![PaintCommand::Gradient {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 40.0,
                    height: 40.0,
                },
                radii: [(0.0, 0.0); 4],
                gradient: g,
            }],
        );
        let p = rasterize(&f);
        let dominant = |x, y| {
            let [r, g, b, _] = p.get_pixel(x, y);
            if r > 200 && g < 60 && b < 60 {
                "red"
            } else if b > 200 && r < 60 && g < 60 {
                "blue"
            } else if g > 100 && r < 60 && b < 60 {
                "green"
            } else if r > 200 && g > 200 && b < 80 {
                "yellow"
            } else {
                "other"
            }
        };
        assert_eq!(dominant(30, 8), "red", "top right quarter");
        assert_eq!(dominant(30, 30), "blue", "bottom right quarter");
        assert_eq!(dominant(8, 30), "green", "bottom left quarter");
        assert_eq!(dominant(8, 8), "yellow", "top left quarter");
    }

    #[test]
    fn a_gradient_mask_cuts_the_group_to_its_alpha() {
        // A black box masked by a left-to-right gradient from opaque to transparent: dark on
        // the left, fading out to the page on the right.
        let g = blueice_css::Gradient {
            kind: blueice_css::GradientKind::Linear(blueice_css::LinearDirection::Angle(90.0)),
            stops: vec![
                blueice_css::ColorStop {
                    color: Color::Rgba(0, 0, 0, 255),
                    position: None,
                },
                blueice_css::ColorStop {
                    color: Color::Rgba(0, 0, 0, 0),
                    position: None,
                },
            ],
        };
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 10.0,
        };
        let f = frame(
            100.0,
            10.0,
            vec![
                PaintCommand::PushMask {
                    rect,
                    layers: vec![g],
                    intersect: false,
                },
                rect_cmd(0.0, 0.0, 100.0, 10.0, Color::Rgba(0, 0, 0, 255)),
                PaintCommand::PopMask,
            ],
        );
        let p = rasterize(&f);
        let [left, ..] = p.get_pixel(2, 5);
        let [middle, ..] = p.get_pixel(50, 5);
        let [right, ..] = p.get_pixel(97, 5);
        assert!(left < 30, "opaque end stays dark, got {left}");
        assert!(
            (90..=165).contains(&middle),
            "half way is mid grey, got {middle}"
        );
        assert!(right > 225, "transparent end shows the page, got {right}");
    }

    #[test]
    fn intersecting_two_mask_layers_keeps_only_where_both_are_opaque() {
        let solid = |a| blueice_css::Gradient {
            kind: blueice_css::GradientKind::Linear(blueice_css::LinearDirection::Angle(90.0)),
            stops: vec![
                blueice_css::ColorStop {
                    color: Color::Rgba(0, 0, 0, a),
                    position: Some(blueice_css::StopPosition::Percent(0.0)),
                },
                blueice_css::ColorStop {
                    color: Color::Rgba(0, 0, 0, a),
                    position: Some(blueice_css::StopPosition::Percent(100.0)),
                },
            ],
        };
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            width: 20.0,
            height: 20.0,
        };
        let run = |intersect| {
            let f = frame(
                20.0,
                20.0,
                vec![
                    PaintCommand::PushMask {
                        rect,
                        layers: vec![solid(255), solid(0)],
                        intersect,
                    },
                    rect_cmd(0.0, 0.0, 20.0, 20.0, Color::Rgba(0, 0, 0, 255)),
                    PaintCommand::PopMask,
                ],
            );
            rasterize(&f).get_pixel(10, 10)
        };
        assert_eq!(
            run(false),
            [0, 0, 0, 255],
            "added: an opaque layer is enough"
        );
        assert_eq!(
            run(true),
            BACKGROUND,
            "intersected: a transparent layer removes everything"
        );
    }

    #[test]
    fn blank_frame_is_all_white() {
        let pixmap = rasterize(&frame(4.0, 4.0, vec![]));
        assert_eq!(pixmap.width, 4);
        assert_eq!(pixmap.height, 4);
        for y in 0..4 {
            for x in 0..4 {
                assert_eq!(pixmap.get_pixel(x, y), [255, 255, 255, 255]);
            }
        }
    }

    #[test]
    fn opaque_rect_fills_exactly_its_bounds() {
        let pixmap = rasterize(&frame(
            10.0,
            10.0,
            vec![PaintCommand::Rect {
                rect: Rect {
                    x: 2.0,
                    y: 3.0,
                    width: 4.0,
                    height: 2.0,
                },
                color: Color::Rgba(255, 0, 0, 255),
            }],
        ));
        assert_eq!(pixmap.get_pixel(2, 3), [255, 0, 0, 255]);
        assert_eq!(pixmap.get_pixel(5, 4), [255, 0, 0, 255]);
        assert_eq!(
            pixmap.get_pixel(6, 3),
            [255, 255, 255, 255],
            "one pixel past the right edge stays background"
        );
        assert_eq!(
            pixmap.get_pixel(2, 5),
            [255, 255, 255, 255],
            "one pixel past the bottom edge stays background"
        );
        assert_eq!(
            pixmap.get_pixel(1, 3),
            [255, 255, 255, 255],
            "one pixel before the left edge stays background"
        );
    }

    #[test]
    fn later_commands_paint_over_earlier_ones() {
        let pixmap = rasterize(&frame(
            10.0,
            10.0,
            vec![
                PaintCommand::Rect {
                    rect: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 10.0,
                        height: 10.0,
                    },
                    color: Color::Rgba(255, 0, 0, 255),
                },
                PaintCommand::Rect {
                    rect: Rect {
                        x: 2.0,
                        y: 2.0,
                        width: 2.0,
                        height: 2.0,
                    },
                    color: Color::Rgba(0, 0, 255, 255),
                },
            ],
        ));
        assert_eq!(pixmap.get_pixel(2, 2), [0, 0, 255, 255]);
        assert_eq!(pixmap.get_pixel(0, 0), [255, 0, 0, 255]);
    }

    #[test]
    fn semi_transparent_rect_blends_with_the_background() {
        let pixmap = rasterize(&frame(
            4.0,
            4.0,
            vec![PaintCommand::Rect {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 4.0,
                    height: 4.0,
                },
                color: Color::Rgba(0, 0, 0, 128),
            }],
        ));
        let [r, g, b, a] = pixmap.get_pixel(0, 0);
        assert!(
            r < 255 && r > 0,
            "blended halfway between black and white, not fully either"
        );
        assert_eq!(
            (r, g, b, a),
            (r, r, r, 255),
            "gray, and still fully opaque as far as the canvas is concerned"
        );
    }

    #[test]
    fn text_command_paints_some_non_background_pixels_in_its_line() {
        let pixmap = rasterize(&frame(
            200.0,
            30.0,
            vec![PaintCommand::Text {
                x: 0.0,
                y: 0.0,
                text: "Hi".to_string(),
                color: Color::Rgba(0, 0, 0, 255),
                font_size_px: 16.0,
                bold: false,
                italic: false,
                face: None,
                rtl: false,
                orient: blueice_paint::TextOrient::Horizontal,
                breadth: 0.0,
                features: 0,
            }],
        ));
        let has_ink = (0..pixmap.height)
            .any(|y| (0..pixmap.width).any(|x| pixmap.get_pixel(x, y) != [255, 255, 255, 255]));
        assert!(has_ink, "rendering \"Hi\" must actually darken some pixels");
    }

    #[test]
    fn empty_text_paints_nothing() {
        let pixmap = rasterize(&frame(
            20.0,
            20.0,
            vec![PaintCommand::Text {
                x: 0.0,
                y: 0.0,
                text: String::new(),
                color: Color::Rgba(0, 0, 0, 255),
                font_size_px: 16.0,
                bold: false,
                italic: false,
                face: None,
                rtl: false,
                orient: blueice_paint::TextOrient::Horizontal,
                breadth: 0.0,
                features: 0,
            }],
        ));
        for y in 0..pixmap.height {
            for x in 0..pixmap.width {
                assert_eq!(pixmap.get_pixel(x, y), [255, 255, 255, 255]);
            }
        }
    }

    #[test]
    fn different_characters_advance_the_pen_so_they_dont_overlap() {
        let one_char = rasterize(&frame(
            200.0,
            30.0,
            vec![PaintCommand::Text {
                x: 0.0,
                y: 0.0,
                text: "M".to_string(),
                color: Color::Rgba(0, 0, 0, 255),
                font_size_px: 20.0,
                bold: false,
                italic: false,
                face: None,
                rtl: false,
                orient: blueice_paint::TextOrient::Horizontal,
                breadth: 0.0,
                features: 0,
            }],
        ));
        let two_char = rasterize(&frame(
            200.0,
            30.0,
            vec![PaintCommand::Text {
                x: 0.0,
                y: 0.0,
                text: "MM".to_string(),
                color: Color::Rgba(0, 0, 0, 255),
                font_size_px: 20.0,
                bold: false,
                italic: false,
                face: None,
                rtl: false,
                orient: blueice_paint::TextOrient::Horizontal,
                breadth: 0.0,
                features: 0,
            }],
        ));
        let ink_extent = |p: &Pixmap| -> u32 {
            (0..p.width)
                .rev()
                .find(|&x| (0..p.height).any(|y| p.get_pixel(x, y) != [255, 255, 255, 255]))
                .unwrap_or(0)
        };
        assert!(
            ink_extent(&two_char) > ink_extent(&one_char),
            "two characters must occupy more horizontal space than one"
        );
    }

    #[test]
    fn zero_alpha_color_paints_nothing() {
        let pixmap = rasterize(&frame(
            4.0,
            4.0,
            vec![PaintCommand::Rect {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 4.0,
                    height: 4.0,
                },
                color: Color::Rgba(0, 0, 0, 0),
            }],
        ));
        assert_eq!(pixmap.get_pixel(0, 0), [255, 255, 255, 255]);
    }

    #[test]
    fn save_png_round_trips_through_a_real_decoder() {
        let pixmap = rasterize(&frame(
            3.0,
            3.0,
            vec![PaintCommand::Rect {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
                color: Color::Rgba(10, 20, 30, 255),
            }],
        ));
        let path =
            std::env::temp_dir().join(format!("blueice-raster-test-{}.png", std::process::id()));
        pixmap.save_png(&path).unwrap();

        let file = std::fs::File::open(&path).unwrap();
        let decoder = png::Decoder::new(file);
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        std::fs::remove_file(&path).unwrap();

        assert_eq!(info.width, 3);
        assert_eq!(info.height, 3);
        assert_eq!(&buf[0..4], &[10, 20, 30, 255]);
    }

    #[test]
    fn encode_png_produces_the_same_decodable_bytes_as_save_png() {
        let pixmap = rasterize(&frame(
            2.0,
            2.0,
            vec![PaintCommand::Rect {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
                color: Color::Rgba(1, 2, 3, 255),
            }],
        ));

        let in_memory = pixmap.encode_png().unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(&in_memory));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(info.width, 2);
        assert_eq!(info.height, 2);
        assert_eq!(&buf[0..4], &[1, 2, 3, 255]);

        let path = std::env::temp_dir().join(format!(
            "blueice-raster-test-encode-png-{}.png",
            std::process::id()
        ));
        pixmap.save_png(&path).unwrap();
        let from_file = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            in_memory, from_file,
            "save_png must produce exactly the bytes encode_png returns"
        );
    }
}
