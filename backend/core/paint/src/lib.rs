// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Paint: a [`Fragment`] tree + computed styles -> a flat, ordered list
//! of typed [`PaintCommand`]s -- a display list, not pixels.
//!
//! See `development/browser_core/research/paint.md`: both Gecko
//! (`nsDisplayList`) and Blink (`PaintController`/`DisplayItem`)
//! interpose exactly this kind of intermediate representation between
//! layout and actual rasterization, specifically so the same list shape
//! can be replayed by different backends later -- for BlueIce, that's
//! the seam a per-platform Phase 4 `frontend` will eventually consume,
//! without `blueice-paint` itself knowing anything about Direct2D/
//! CoreGraphics/Skia. Per `phase-2-mvp-scope/PLAN.md`'s CSS scope, only
//! three command kinds exist: filled rectangles (`background-color`),
//! border edges (solid, single-color, single-width per side), and text
//! runs (position + content + color + font size, no glyph shaping).
//! Explicitly out of scope, same as the reference engines' own later
//! stages: clipping, transforms, layer/group compositing, paint
//! invalidation/caching (every call repaints the whole tree), box-
//! shadow, background-image, gradients. `opacity` (added for
//! `phase-1-ai-representation-layer/PLAN.md`'s `AiNode::opacity`
//! field) is a narrow exception: applied as a flat per-element alpha
//! multiply on that element's own background/border/text colors
//! ([`apply_opacity`]), not real group compositing -- a `div` with
//! `opacity: 0.5` containing two overlapping children still shows each
//! child's edges through the other, unlike a real browser's isolated
//! compositing layer for that box.

use blueice_css::{ComputedStyle, Value};
use blueice_dom::NodeId;
pub use blueice_layout::TextOrient;
use blueice_layout::{Fragment, FragmentKind};
use std::collections::HashMap;
use std::sync::Arc;

// Re-exported: `PaintCommand`'s own public fields are typed with
// `Color`, so a crate depending only on `blueice-paint` (as
// `blueice-raster` deliberately does, to keep its own dependency
// surface minimal) must still be able to name it -- otherwise the
// public interface would be incomplete per `TEST_PLAN.md`'s Definition
// of Done, forcing every downstream consumer to also add `blueice-css`
// as a direct dependency just to spell this crate's own return types.
pub use blueice_css::Color;
pub use blueice_image::RasterImage;

type StyleMap = HashMap<NodeId, ComputedStyle>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Corner radii as `(horizontal, vertical)` pairs: top-left, top-right,
/// bottom-right, bottom-left.
pub type Radii = [(f64, f64); 4];

#[derive(Debug, Clone, PartialEq)]
pub enum PaintCommand {
    /// Nested document-space clipping, used by native control text.
    PushClip {
        rect: Rect,
    },
    /// Like `PushClip`, with rounded corners (`overflow` clipping on a box with
    /// `border-radius`). Closed by the same `PopClip`.
    PushRoundClip {
        rect: Rect,
        radii: Radii,
    },
    PopClip,
    /// Everything up to the matching `PopTransform` is drawn through this 2D affine matrix
    /// (`[a, b, c, d, e, f]`: `x' = a*x + c*y + e`, `y' = b*x + d*y + f`) in document space:
    /// a box with `transform: rotate/scale/skew/matrix` and all of its contents.
    PushTransform {
        matrix: [f64; 6],
    },
    PopTransform,
    /// Everything up to the matching `PopBlur` is drawn as one group and blurred by a Gaussian of
    /// standard deviation `radius` pixels (`filter: blur(radius)`).
    PushBlur {
        radius: f64,
    },
    PopBlur,
    /// Everything up to the matching `PopMask` is drawn as one group whose coverage is multiplied
    /// by a `mask-image` made of gradients over `rect` (the box's border box). `intersect` is
    /// `mask-composite: intersect`; otherwise the layers are added.
    PushMask {
        rect: Rect,
        layers: Vec<blueice_css::Gradient>,
        intersect: bool,
    },
    PopMask,
    /// A solid-filled rectangle (a box's `background-color`).
    Rect {
        rect: Rect,
        color: Color,
    },
    /// One border edge, drawn as a filled strip along that side of the
    /// box -- e.g. the top edge is `height: border-top-width` tall and
    /// spans the box's full `width`. No radii, no dashed/dotted pattern
    /// rendering (a `dashed`/`dotted` style still paints as solid for
    /// MVP; only `none`/`hidden` are distinguished, by not painting the
    /// edge at all).
    BorderEdge {
        rect: Rect,
        color: Color,
    },
    /// A box background with rounded corners (`border-radius`).
    RoundRect {
        rect: Rect,
        radii: Radii,
        color: Color,
    },
    /// A uniform border of `width` around a rounded box.
    RoundBorder {
        rect: Rect,
        radii: Radii,
        width: f64,
        color: Color,
    },
    /// An outer `box-shadow`: the box shape moved by (`dx`, `dy`), grown by
    /// `spread` and blurred by `blur`.
    Shadow {
        rect: Rect,
        radii: Radii,
        dx: f64,
        dy: f64,
        blur: f64,
        spread: f64,
        color: Color,
    },
    /// A `linear-gradient()` or `radial-gradient()` background.
    Gradient {
        rect: Rect,
        radii: Radii,
        gradient: blueice_css::Gradient,
    },
    /// A decoded image drawn into `rect` (scaled to fit it) at `alpha`
    /// (0-255) opacity.
    Image {
        rect: Rect,
        image: Arc<RasterImage>,
        alpha: u8,
    },
    /// A run of text with no internal structure -- one command per
    /// `blueice_layout` text fragment, at that fragment's own position.
    /// `bold`/`italic` are booleans, not the full CSS value space
    /// (`font-weight: 600`, `font-style: oblique 10deg`, ...) -- all
    /// that a from-scratch rasterizer picking between a handful of
    /// bundled font files can actually act on for MVP.
    Text {
        x: f64,
        y: f64,
        text: String,
        color: Color,
        font_size_px: f64,
        bold: bool,
        italic: bool,
        /// The page-supplied face (`blueice_font::web`) the text is drawn with; `None` for
        /// the bundled fonts.
        face: Option<u32>,
        /// Drawn right to left: `text` is in reading order, and its characters are laid out
        /// from the right end of its width (see `blueice_font::visual_order`).
        rtl: bool,
        /// In a vertical line: how the characters are turned (see [`TextOrient`]). Then `x`,
        /// `y` are the top-left of the run's box, which is `breadth` wide across the line and
        /// as long as the run is down the page; for `SidewaysCcw`, text that runs up the page, `y` is
        /// the bottom, where the text starts.
        orient: TextOrient,
        breadth: f64,
        /// The OpenType feature set the text asks for (`blueice_font::FeaturesId`), 0 for the
        /// font's defaults.
        features: u32,
    },
}

/// The paint output for one frame: the root box's own size, plus every
/// command needed to draw it, in back-to-front paint order (a
/// fragment's own background/border are always emitted before its
/// children's, matching CSS's "background and borders painted first"
/// stacking rule for the normal, non-positioned case this MVP covers).
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub width: f64,
    pub height: f64,
    pub commands: Vec<PaintCommand>,
}

fn fmt_num(n: f64) -> String {
    format!("{n:.1}")
}

fn fmt_rect(r: Rect) -> String {
    format!(
        "{},{} {}x{}",
        fmt_num(r.x),
        fmt_num(r.y),
        fmt_num(r.width),
        fmt_num(r.height)
    )
}

fn fmt_radii(radii: &Radii) -> String {
    radii
        .iter()
        .map(|(x, y)| format!("{}x{}", fmt_num(*x), fmt_num(*y)))
        .collect::<Vec<_>>()
        .join("/")
}

fn fmt_color(c: Color) -> String {
    match c {
        Color::Rgba(r, g, b, 255) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Rgba(r, g, b, a) => format!("rgba({r},{g},{b},{a})"),
        Color::CurrentColor => "currentcolor".to_string(),
    }
}

/// A canonical, one-line-per-command textual dump of `frame`, in the
/// same spirit as `blueice_testing::dump_dom` and the `#styles`/
/// `#layout` dumps `blueice-css`/`blueice-layout` build for their own
/// fixture tests -- exposed as part of this crate's public API (not
/// just test code) so `blueice-engine`'s end-to-end smoke test can
/// reuse it directly against `render()`'s output, rather than
/// duplicating the format.
pub fn dump_frame(frame: &Frame) -> String {
    let mut out = String::new();
    for command in &frame.commands {
        match command {
            PaintCommand::PushClip { rect } => out.push_str(&format!("clip {}\n", fmt_rect(*rect))),
            PaintCommand::PushRoundClip { rect, radii } => out.push_str(&format!(
                "roundclip {} {}\n",
                fmt_rect(*rect),
                fmt_radii(radii)
            )),
            PaintCommand::PopClip => out.push_str("endclip\n"),
            PaintCommand::PushTransform { matrix } => out.push_str(&format!(
                "transform {}\n",
                matrix
                    .iter()
                    .map(|v| fmt_num(*v))
                    .collect::<Vec<_>>()
                    .join(",")
            )),
            PaintCommand::PopTransform => out.push_str("endtransform\n"),
            PaintCommand::PushBlur { radius } => {
                out.push_str(&format!("blur {}\n", fmt_num(*radius)))
            }
            PaintCommand::PopBlur => out.push_str("endblur\n"),
            PaintCommand::PushMask {
                rect,
                layers,
                intersect,
            } => out.push_str(&format!(
                "mask {} {} layers{}\n",
                fmt_rect(*rect),
                layers.len(),
                if *intersect { " intersect" } else { "" }
            )),
            PaintCommand::PopMask => out.push_str("endmask\n"),
            PaintCommand::Rect { rect, color } => {
                out.push_str(&format!("rect {} {}\n", fmt_rect(*rect), fmt_color(*color)))
            }
            PaintCommand::BorderEdge { rect, color } => out.push_str(&format!(
                "border {} {}\n",
                fmt_rect(*rect),
                fmt_color(*color)
            )),
            PaintCommand::RoundRect { rect, radii, color } => out.push_str(&format!(
                "roundrect {} {} {}\n",
                fmt_rect(*rect),
                fmt_radii(radii),
                fmt_color(*color)
            )),
            PaintCommand::RoundBorder {
                rect,
                radii,
                width,
                color,
            } => out.push_str(&format!(
                "roundborder {} {} {} {}\n",
                fmt_rect(*rect),
                fmt_radii(radii),
                fmt_num(*width),
                fmt_color(*color)
            )),
            PaintCommand::Shadow {
                rect,
                dx,
                dy,
                blur,
                spread,
                color,
                ..
            } => out.push_str(&format!(
                "shadow {} {},{} blur {} spread {} {}\n",
                fmt_rect(*rect),
                fmt_num(*dx),
                fmt_num(*dy),
                fmt_num(*blur),
                fmt_num(*spread),
                fmt_color(*color)
            )),
            PaintCommand::Image { rect, image, alpha } => out.push_str(&format!(
                "image {} {}x{} alpha {}\n",
                fmt_rect(*rect),
                image.width,
                image.height,
                alpha
            )),
            PaintCommand::Gradient { rect, gradient, .. } => out.push_str(&format!(
                "gradient {} {} stops\n",
                fmt_rect(*rect),
                gradient.stops.len()
            )),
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
                ..
            } => out.push_str(&format!(
                "text {},{} \"{text}\" {} {} {} {}{}{}{}\n",
                fmt_num(*x),
                fmt_num(*y),
                fmt_color(*color),
                fmt_num(*font_size_px),
                if *bold { "bold" } else { "normal" },
                if *italic { "italic" } else { "normal" },
                face.map_or(String::new(), |f| format!(" face={f}")),
                if *rtl { " rtl" } else { "" },
                match orient {
                    TextOrient::Horizontal => "",
                    TextOrient::Sideways => " sideways",
                    TextOrient::Upright => " upright",
                    TextOrient::SidewaysCcw => " sideways-ccw",
                    TextOrient::Combined => " combined",
                }
            )),
        }
    }
    out
}

const BORDER_SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// A border width in pixels: any length unit resolves against the element's own
/// font size (`1px`, `0.1em`, `calc(...)`).
fn length_px(value: &Value, font_size: f64) -> Option<f64> {
    value.to_px(&blueice_css::LengthContext {
        zero_advance: 0.0,
        font_size,
        root_font_size: 16.0,
        viewport_width: 1280.0,
        viewport_height: 720.0,
        percent_base: f64::NAN,
    })
}

fn as_color(value: &Value, current_color: Color) -> Option<Color> {
    match value {
        Value::Color(Color::CurrentColor) => Some(current_color),
        Value::Color(c) => Some(*c),
        _ => None,
    }
}

/// One border side's paint rectangle, or `None` if that side shouldn't
/// be drawn at all (`border-style` unset, `none`, or `hidden` -- CSS's
/// initial `border-style` is `none`, so a `border-*-width` alone,
/// without an explicit non-`none` style, paints nothing, matching real
/// browsers).
fn border_side_rect(
    side: &str,
    box_rect: Rect,
    other: &HashMap<String, Value>,
    font_size: f64,
) -> Option<(Rect, f64)> {
    let style_ok = matches!(other.get(&format!("border-{side}-style")), Some(Value::Keyword(k)) if k != "none" && k != "hidden");
    if !style_ok {
        return None;
    }
    let width = other
        .get(&format!("border-{side}-width"))
        .and_then(|v| length_px(v, font_size))?;
    if width <= 0.0 {
        return None;
    }
    let rect = match side {
        "top" => Rect {
            x: box_rect.x,
            y: box_rect.y,
            width: box_rect.width,
            height: width,
        },
        "bottom" => Rect {
            x: box_rect.x,
            y: box_rect.y + box_rect.height - width,
            width: box_rect.width,
            height: width,
        },
        "left" => Rect {
            x: box_rect.x,
            y: box_rect.y,
            width,
            height: box_rect.height,
        },
        "right" => Rect {
            x: box_rect.x + box_rect.width - width,
            y: box_rect.y,
            width,
            height: box_rect.height,
        },
        _ => unreachable!("BORDER_SIDES only ever names these four"),
    };
    Some((rect, width))
}

/// Multiplies `color`'s alpha channel by `opacity` (already clamped to
/// `[0.0, 1.0]` by `ComputedStyle::opacity`) -- `CurrentColor` is
/// passed through unchanged since it's always resolved to a concrete
/// `Rgba` by the cascade before paint ever sees it (see
/// `blueice-css`'s cascade docs); this arm only exists so the match
/// stays exhaustive against `Color` without paint depending on that
/// resolution having already happened.
fn alpha_of(opacity: f32) -> u8 {
    (opacity.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// A replaced element's image in its content box, per `object-fit`
/// (`fill` by default) and `object-position` (centred).
fn paint_content_image(
    style: &ComputedStyle,
    content: Rect,
    image: &Arc<RasterImage>,
    opacity: f32,
    out: &mut Vec<PaintCommand>,
) {
    if content.width <= 0.0 || content.height <= 0.0 {
        return;
    }
    let (iw, ih) = image.natural();
    let fit = match style.other.get("object-fit") {
        Some(Value::Keyword(k)) => k.as_str(),
        _ => "fill",
    };
    let (w, h) = match fit {
        "contain" | "scale-down" => {
            let s = (content.width / iw).min(content.height / ih);
            let s = if fit == "scale-down" { s.min(1.0) } else { s };
            (iw * s, ih * s)
        }
        "cover" => {
            let s = (content.width / iw).max(content.height / ih);
            (iw * s, ih * s)
        }
        "none" => (iw, ih),
        _ => (content.width, content.height),
    };
    let rect = Rect {
        x: content.x + (content.width - w) / 2.0,
        y: content.y + (content.height - h) / 2.0,
        width: w,
        height: h,
    };
    let clip = w > content.width + 0.01 || h > content.height + 0.01;
    if clip {
        out.push(PaintCommand::PushClip { rect: content });
    }
    out.push(PaintCommand::Image {
        rect,
        image: image.clone(),
        alpha: alpha_of(opacity),
    });
    if clip {
        out.push(PaintCommand::PopClip);
    }
}

/// A `background-image` tiled, sized and positioned inside the box `rect`.
fn paint_background_image(
    style: &ComputedStyle,
    rect: Rect,
    image: &Arc<RasterImage>,
    opacity: f32,
    masked: bool,
    out: &mut Vec<PaintCommand>,
) {
    // A mask is sized, placed and repeated by its own properties.
    let prefix = if masked { "mask" } else { "background" };
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let (iw, ih) = image.natural();
    let parts = |value: Option<&Value>| -> Vec<Value> {
        match value {
            Some(Value::List(list)) => list.clone(),
            Some(single) => vec![single.clone()],
            None => Vec::new(),
        }
    };
    // Size.
    let size = parts(style.other.get(&format!("{prefix}-size")));
    let axis = |v: Option<&Value>, whole: f64| -> Option<f64> {
        match v {
            Some(Value::Percentage(p)) => Some(whole * p / 100.0),
            Some(v @ (Value::Length(_) | Value::Calc(_))) => length_px(v, style.font_size_px),
            _ => None,
        }
    };
    let (w, h) = match size.first() {
        Some(Value::Keyword(k)) if k == "cover" || k == "contain" => {
            let s = if k == "cover" {
                (rect.width / iw).max(rect.height / ih)
            } else {
                (rect.width / iw).min(rect.height / ih)
            };
            (iw * s, ih * s)
        }
        first => match (axis(first, rect.width), axis(size.get(1), rect.height)) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * ih / iw),
            (None, Some(h)) => (h * iw / ih, h),
            (None, None) => (iw, ih),
        },
    };
    if w < 0.5 || h < 0.5 {
        return;
    }
    // Position of the first tile.
    let position = parts(style.other.get(&format!("{prefix}-position")));
    let place = |v: Option<&Value>, free: f64, default: f64| -> f64 {
        match v {
            Some(Value::Keyword(k)) => match k.as_str() {
                "left" | "top" => 0.0,
                "right" | "bottom" => free,
                "center" => free / 2.0,
                _ => default * free,
            },
            Some(Value::Percentage(p)) => free * p / 100.0,
            Some(v @ (Value::Length(_) | Value::Calc(_))) => {
                length_px(v, style.font_size_px).unwrap_or(0.0)
            }
            _ => default * free,
        }
    };
    // `top`/`bottom` written first swap the axes: `top left`.
    let vertical_first =
        matches!(position.first(), Some(Value::Keyword(k)) if k == "top" || k == "bottom");
    let (px, py) = if vertical_first && position.len() == 2 {
        (&position[1], &position[0])
    } else if position.len() == 1 && vertical_first {
        // A lone `top` still centres horizontally.
        let center = Value::Keyword("center".to_string());
        return paint_tiles(
            style,
            rect,
            image,
            opacity,
            masked,
            (
                (w, h),
                (
                    place(Some(&center), rect.width - w, 0.5),
                    place(position.first(), rect.height - h, 0.0),
                ),
            ),
            out,
        );
    } else if position.len() == 1 && matches!(position[0], Value::Keyword(ref k) if k == "center") {
        (&position[0], &position[0])
    } else if position.len() == 1 {
        let center = Value::Keyword("center".to_string());
        return paint_tiles(
            style,
            rect,
            image,
            opacity,
            masked,
            (
                (w, h),
                (
                    place(position.first(), rect.width - w, 0.0),
                    place(Some(&center), rect.height - h, 0.5),
                ),
            ),
            out,
        );
    } else {
        (
            position.first().unwrap_or(&Value::Percentage(0.0)),
            position.get(1).unwrap_or(&Value::Percentage(0.0)),
        )
    };
    let origin = (
        place(Some(px), rect.width - w, 0.0),
        place(Some(py), rect.height - h, 0.0),
    );
    paint_tiles(style, rect, image, opacity, masked, ((w, h), origin), out);
}

fn paint_tiles(
    style: &ComputedStyle,
    rect: Rect,
    image: &Arc<RasterImage>,
    opacity: f32,
    masked: bool,
    ((w, h), (ox, oy)): ((f64, f64), (f64, f64)),
    out: &mut Vec<PaintCommand>,
) {
    let prefix = if masked { "mask" } else { "background" };
    let repeat = match style.other.get(&format!("{prefix}-repeat")) {
        Some(Value::Keyword(k)) => (k.clone(), k.clone()),
        Some(Value::List(list)) => {
            let word = |v: Option<&Value>| match v {
                Some(Value::Keyword(k)) => k.clone(),
                _ => "repeat".to_string(),
            };
            (word(list.first()), word(list.get(1)))
        }
        _ => ("repeat".to_string(), "repeat".to_string()),
    };
    let (rx, ry) = match repeat.0.as_str() {
        "repeat-x" => (true, false),
        "repeat-y" => (false, true),
        "no-repeat" => (false, false),
        _ => (
            repeat.0 == "repeat" || repeat.0 == "space" || repeat.0 == "round",
            repeat.1 == "repeat" || repeat.1 == "space" || repeat.1 == "round",
        ),
    };
    let tiles = |origin: f64, length: f64, step: f64, repeats: bool| -> Vec<f64> {
        if !repeats {
            return vec![origin];
        }
        // The first tile at or before the box's start.
        let mut start = origin - ((origin / step).ceil()) * step;
        if start > 0.0 {
            start -= step;
        }
        let mut positions = Vec::new();
        while start < length && positions.len() < 64 {
            if start + step > 0.0 {
                positions.push(start);
            }
            start += step;
        }
        positions
    };
    let xs = tiles(ox, rect.width, w, rx);
    let ys = tiles(oy, rect.height, h, ry);
    out.push(PaintCommand::PushClip { rect });
    for y in &ys {
        for x in &xs {
            out.push(PaintCommand::Image {
                rect: Rect {
                    x: rect.x + x,
                    y: rect.y + y,
                    width: w,
                    height: h,
                },
                image: image.clone(),
                alpha: alpha_of(opacity),
            });
        }
    }
    out.push(PaintCommand::PopClip);
}

/// The four corner radii of `rect` in pixels, scaled down together when
/// adjacent corners would overlap (CSS Backgrounds 3, 5.5).
fn corner_radii(style: &ComputedStyle, rect: Rect) -> Radii {
    let one = |name: &str| -> (f64, f64) {
        match style.other.get(name) {
            Some(Value::Percentage(p)) => (rect.width * p / 100.0, rect.height * p / 100.0),
            Some(v) => {
                let r = length_px(v, style.font_size_px).unwrap_or(0.0).max(0.0);
                (r, r)
            }
            None => (0.0, 0.0),
        }
    };
    let mut radii = [
        one("border-top-left-radius"),
        one("border-top-right-radius"),
        one("border-bottom-right-radius"),
        one("border-bottom-left-radius"),
    ];
    if radii.iter().all(|(x, y)| *x == 0.0 && *y == 0.0) {
        return radii;
    }
    let mut factor = 1.0f64;
    let mut limit = |sum: f64, length: f64| {
        if sum > length && sum > 0.0 {
            factor = factor.min(length / sum);
        }
    };
    limit(radii[0].0 + radii[1].0, rect.width);
    limit(radii[3].0 + radii[2].0, rect.width);
    limit(radii[0].1 + radii[3].1, rect.height);
    limit(radii[1].1 + radii[2].1, rect.height);
    if factor < 1.0 {
        for r in &mut radii {
            r.0 *= factor;
            r.1 *= factor;
        }
    }
    radii
}

fn apply_opacity(color: Color, opacity: f32) -> Color {
    match color {
        Color::Rgba(r, g, b, a) => Color::Rgba(r, g, b, ((a as f32) * opacity).round() as u8),
        Color::CurrentColor => Color::CurrentColor,
    }
}

/// What flows down the fragment tree while painting: the product of the
/// ancestors' `opacity`, and the text decorations that propagate to descendants.
#[derive(Clone, Copy)]
struct Inherited {
    opacity: f32,
    underline: bool,
    overline: bool,
    line_through: bool,
}

impl Inherited {
    fn root() -> Inherited {
        Inherited {
            opacity: 1.0,
            underline: false,
            overline: false,
            line_through: false,
        }
    }

    /// The state for the descendants of an element with `style`.
    fn below(self, style: &ComputedStyle) -> Inherited {
        let (underline, overline, line_through) = decoration_lines(style);
        Inherited {
            opacity: self.opacity * style.opacity(),
            underline: self.underline || underline,
            overline: self.overline || overline,
            line_through: self.line_through || line_through,
        }
    }
}

/// `(underline, overline, line-through)` from `text-decoration-line`.
fn decoration_lines(style: &ComputedStyle) -> (bool, bool, bool) {
    let mut lines = (false, false, false);
    let mut note = |value: &Value| {
        if let Value::Keyword(k) = value {
            match k.as_str() {
                "underline" => lines.0 = true,
                "overline" => lines.1 = true,
                "line-through" => lines.2 = true,
                _ => {}
            }
        }
    };
    match style.other.get("text-decoration-line") {
        Some(Value::List(items)) => items.iter().for_each(&mut note),
        Some(single) => note(single),
        None => {}
    }
    lines
}

/// Positioned boxes at z-index zero or above retain their tree order through
/// in-flow wrappers that do not isolate or clip their descendants.
struct DeferredFragment<'a> {
    fragment: &'a Fragment,
    x: f64,
    y: f64,
    inherited: Inherited,
}

#[allow(clippy::too_many_arguments)]
fn paint_fragment<'a>(
    fragment: &'a Fragment,
    offset_x: f64,
    offset_y: f64,
    styles: &StyleMap,
    images: &ImageMap,
    inherited: Inherited,
    band: Option<(f64, f64)>,
    deferred: Option<&mut Vec<DeferredFragment<'a>>>,
    out: &mut Vec<PaintCommand>,
) {
    // `filter: blur()` applies to the box's own group, and a transform to the filtered result.
    let style = fragment
        .style_node
        .or(fragment.node)
        .and_then(|n| styles.get(&n));
    let blur = style.and_then(|style| match style.other.get("filter") {
        Some(Value::Unparsed(tokens)) => blur_radius(tokens),
        _ => None,
    });
    let transform = fragment.matrix.map(|local| {
        // The box's own matrix is about its top-left; paint in document space around that point.
        let (x, y) = (offset_x + fragment.x, offset_y + fragment.y);
        let to = [1.0, 0.0, 0.0, 1.0, x, y];
        let back = [1.0, 0.0, 0.0, 1.0, -x, -y];
        blueice_layout::multiply(blueice_layout::multiply(to, local), back)
    });
    if let Some(matrix) = transform {
        out.push(PaintCommand::PushTransform { matrix });
    }
    if let Some(radius) = blur {
        out.push(PaintCommand::PushBlur { radius });
    }
    let mask = style
        .and_then(gradient_mask)
        .map(|(layers, intersect)| PaintCommand::PushMask {
            rect: Rect {
                x: offset_x + fragment.x,
                y: offset_y + fragment.y,
                width: fragment.width,
                height: fragment.height,
            },
            layers,
            intersect,
        });
    let masked = mask.is_some();
    if let Some(command) = mask {
        out.push(command);
    }
    let isolates = fragment.positioned
        || fragment.clips
        || transform.is_some()
        || blur.is_some()
        || masked
        || matches!(fragment.kind, FragmentKind::NativeControl { .. })
        || style.is_some_and(|style| {
            style.opacity() < 1.0
                || style.other.contains_key("mask-image")
                || style.other.contains_key("clip-path")
                || style.other.contains_key("contain")
                || style.other.contains_key("isolation")
                || style.other.contains_key("mix-blend-mode")
        });
    let deferred = if isolates { None } else { deferred };
    paint_fragment_untransformed(
        fragment, offset_x, offset_y, styles, images, inherited, band, deferred, out,
    );
    if masked {
        out.push(PaintCommand::PopMask);
    }
    if blur.is_some() {
        out.push(PaintCommand::PopBlur);
    }
    if transform.is_some() {
        out.push(PaintCommand::PopTransform);
    }
}

/// The gradients of a `mask-image` made only of gradients (one per comma-separated layer), and
/// whether `mask-composite` intersects them. A mask using pictures is applied elsewhere (the
/// engine tints the box's colour with it).
fn gradient_mask(style: &ComputedStyle) -> Option<(Vec<blueice_css::Gradient>, bool)> {
    use blueice_css::Token;
    let Some(Value::Unparsed(tokens)) = style.other.get("mask-image") else {
        return None;
    };
    let mut layers = Vec::new();
    let (mut depth, mut start) = (0usize, 0usize);
    for (i, token) in tokens
        .iter()
        .enumerate()
        .chain(std::iter::once((tokens.len(), &Token::Comma)))
    {
        match token {
            Token::LeftParen => depth += 1,
            Token::RightParen => depth = depth.saturating_sub(1),
            Token::Comma if depth == 0 => {
                let part = &tokens[start..i];
                if part.iter().any(|t| *t != Token::Whitespace) {
                    layers.push(blueice_css::parse_gradient(part)?);
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    if layers.is_empty() {
        return None;
    }
    let intersect = match style.other.get("mask-composite") {
        Some(Value::Keyword(k)) => k.eq_ignore_ascii_case("intersect"),
        Some(Value::Unparsed(t)) => t
            .iter()
            .any(|t| matches!(t, Token::Ident(k) if k.eq_ignore_ascii_case("intersect"))),
        Some(Value::List(v)) => v
            .iter()
            .any(|v| matches!(v, Value::Keyword(k) if k.eq_ignore_ascii_case("intersect"))),
        _ => false,
    };
    Some((layers, intersect))
}

/// The radius in pixels of the first `blur(<length>)` in a `filter` value, if it is positive.
fn blur_radius(tokens: &[blueice_css::Token]) -> Option<f64> {
    use blueice_css::Token;
    let at = tokens
        .iter()
        .position(|t| matches!(t, Token::Ident(name) if name.eq_ignore_ascii_case("blur")))?;
    let mut rest = tokens[at + 1..]
        .iter()
        .filter(|t| !matches!(t, Token::Whitespace));
    if !matches!(rest.next(), Some(Token::LeftParen)) {
        return None;
    }
    match rest.next() {
        Some(Token::Dimension(n, unit)) if unit.eq_ignore_ascii_case("px") && *n > 0.0 => Some(*n),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_fragment_untransformed<'a>(
    fragment: &'a Fragment,
    offset_x: f64,
    offset_y: f64,
    styles: &StyleMap,
    images: &ImageMap,
    inherited: Inherited,
    band: Option<(f64, f64)>,
    deferred: Option<&mut Vec<DeferredFragment<'a>>>,
    out: &mut Vec<PaintCommand>,
) {
    let x = offset_x + fragment.x;
    let y = offset_y + fragment.y;
    let own_style = fragment
        .style_node
        .or(fragment.node)
        .and_then(|n| styles.get(&n));
    let below = match own_style {
        Some(style)
            if matches!(
                fragment.kind,
                FragmentKind::Block | FragmentKind::NativeControl { .. }
            ) =>
        {
            inherited.below(style)
        }
        _ => inherited,
    };

    match &fragment.kind {
        FragmentKind::Block | FragmentKind::NativeControl { .. } if !fragment.hidden => {
            if let Some(style) = own_style {
                let opacity = below.opacity;
                let rect = Rect {
                    x,
                    y,
                    width: fragment.width,
                    height: fragment.height,
                };
                let radii = corner_radii(style, rect);
                let rounded = radii.iter().any(|(x, y)| *x > 0.0 || *y > 0.0);
                if let Some(Value::Unparsed(tokens)) = style.other.get("box-shadow") {
                    for shadow in blueice_css::parse_shadows(tokens, style.font_size_px) {
                        if shadow.inset {
                            continue;
                        }
                        let color = shadow.color.unwrap_or(Color::CurrentColor);
                        let color = if color == Color::CurrentColor {
                            style.color
                        } else {
                            color
                        };
                        out.push(PaintCommand::Shadow {
                            rect,
                            radii,
                            dx: shadow.dx,
                            dy: shadow.dy,
                            blur: shadow.blur,
                            spread: shadow.spread,
                            color: apply_opacity(color, opacity),
                        });
                    }
                }
                // A masked box's colour is already in its tinted picture.
                let masked = style.other.contains_key("-blueice-masked");
                if let Some(bg) = style
                    .other
                    .get("background-color")
                    .and_then(|v| as_color(v, style.color))
                    .filter(|_| !masked)
                {
                    let color = apply_opacity(bg, opacity);
                    out.push(if rounded {
                        PaintCommand::RoundRect { rect, radii, color }
                    } else {
                        PaintCommand::Rect { rect, color }
                    });
                }
                // More than one background layer: each is painted, the last one first so the first
                // ends on top, with its own repeat, position and size.
                let layers = match style.other.get("-blueice-background-layers") {
                    Some(Value::List(layers)) => Some(layers),
                    _ => None,
                };
                if let Some(layers) = layers {
                    let key = fragment.style_node.or(fragment.node);
                    for (index, layer) in layers.iter().enumerate().rev() {
                        let Value::List(parts) = layer else { continue };
                        let [Value::Unparsed(image_tokens), repeat, position, size] =
                            parts.as_slice()
                        else {
                            continue;
                        };
                        if let Some(mut gradient) = blueice_css::background_layers(image_tokens)
                            .into_iter()
                            .find_map(blueice_css::parse_gradient)
                        {
                            for stop in &mut gradient.stops {
                                let color = if stop.color == Color::CurrentColor {
                                    style.color
                                } else {
                                    stop.color
                                };
                                stop.color = apply_opacity(color, opacity);
                            }
                            out.push(PaintCommand::Gradient {
                                rect,
                                radii,
                                gradient,
                            });
                        } else if let Some(image) = key.and_then(|n| images.layers.get(&(n, index)))
                        {
                            let mut own = style.clone();
                            own.other
                                .insert("background-repeat".to_string(), repeat.clone());
                            own.other
                                .insert("background-position".to_string(), position.clone());
                            own.other
                                .insert("background-size".to_string(), size.clone());
                            paint_background_image(&own, rect, image, opacity, false, out);
                        }
                    }
                } else if let Some(Value::Unparsed(tokens)) = style.other.get("background-image") {
                    // The first layer that is a gradient (the others may be pictures).
                    if let Some(mut gradient) = blueice_css::background_layers(tokens)
                        .into_iter()
                        .find_map(blueice_css::parse_gradient)
                    {
                        for stop in &mut gradient.stops {
                            let color = if stop.color == Color::CurrentColor {
                                style.color
                            } else {
                                stop.color
                            };
                            stop.color = apply_opacity(color, opacity);
                        }
                        out.push(PaintCommand::Gradient {
                            rect,
                            radii,
                            gradient,
                        });
                    }
                }
                if layers.is_none() {
                    if let Some(image) = fragment
                        .style_node
                        .or(fragment.node)
                        .and_then(|n| images.background.get(&n))
                    {
                        paint_background_image(style, rect, image, opacity, masked, out);
                    }
                }
                let sides: Vec<Option<(Rect, f64)>> = BORDER_SIDES
                    .iter()
                    .map(|side| border_side_rect(side, rect, &style.other, style.font_size_px))
                    .collect();
                let colors: Vec<Color> = BORDER_SIDES
                    .iter()
                    .map(|side| {
                        style
                            .other
                            .get(&format!("border-{side}-color"))
                            .and_then(|v| as_color(v, style.color))
                            .unwrap_or(style.color)
                    })
                    .collect();
                let uniform = rounded
                    && sides.iter().all(Option::is_some)
                    && sides
                        .iter()
                        .flatten()
                        .all(|(_, w)| *w == sides[0].map_or(0.0, |s| s.1))
                    && colors.iter().all(|c| *c == colors[0]);
                if uniform {
                    out.push(PaintCommand::RoundBorder {
                        rect,
                        radii,
                        width: sides[0].map_or(0.0, |s| s.1),
                        color: apply_opacity(colors[0], opacity),
                    });
                } else {
                    for (side, color) in sides.iter().zip(&colors) {
                        if let Some((edge_rect, _)) = side {
                            out.push(PaintCommand::BorderEdge {
                                rect: *edge_rect,
                                color: apply_opacity(*color, opacity),
                            });
                        }
                    }
                }
                if let Some(image) = fragment.node.and_then(|n| images.content.get(&n)) {
                    let pad = |side: &str| {
                        style
                            .other
                            .get(&format!("padding-{side}"))
                            .and_then(|v| length_px(v, style.font_size_px))
                            .unwrap_or(0.0)
                    };
                    let border = |i: usize| sides[i].map_or(0.0, |(_, w)| w);
                    let inner = Rect {
                        x: rect.x + pad("left") + border(3),
                        y: rect.y + pad("top") + border(0),
                        width: rect.width - pad("left") - pad("right") - border(1) - border(3),
                        height: rect.height - pad("top") - pad("bottom") - border(0) - border(2),
                    };
                    paint_content_image(style, inner, image, opacity, out);
                }
            }
        }
        FragmentKind::Block | FragmentKind::NativeControl { .. } | FragmentKind::Line => {}
        FragmentKind::Text(text)
        | FragmentKind::NativeText { text, .. }
        | FragmentKind::Placeholder(text)
            if !fragment.hidden =>
        {
            if let Some(style) = own_style {
                let (face, bold, italic) = text_face(style);
                // The nearest block ancestor's opacity is already in `inherited`.
                // The hint of an empty control is muted, whatever colour the text would have.
                let base = if matches!(fragment.kind, FragmentKind::Placeholder(_)) {
                    Color::Rgba(117, 117, 117, 255)
                } else {
                    style.color
                };
                let color = apply_opacity(base, inherited.opacity);
                // The rasterizer draws a string at its natural advances, so a
                // run with letter-spacing is emitted one character at a time at
                // the positions layout measured.
                let spacing = style
                    .other
                    .get("letter-spacing")
                    .and_then(|v| length_px(v, style.font_size_px))
                    .filter(|s| *s != 0.0);
                let rtl = fragment.rtl;
                let (orient, breadth) = (fragment.orient, fragment.width);
                let spacing = spacing.filter(|_| orient == TextOrient::Horizontal);
                // Text that runs up the page starts at the bottom of its box.
                let y = if orient == TextOrient::SidewaysCcw {
                    y + fragment.height
                } else {
                    y
                };
                // Half-leading: a line taller than the glyphs' own extent puts the extra above
                // and below them, so the glyphs sit in the middle of the line box.
                let y = if orient == TextOrient::Horizontal {
                    // (Synthesized small capitals share the baseline of the full-size run.)
                    let (ascent, descent) = blueice_font::ascent_descent_in(
                        style.font_size_px,
                        bold,
                        italic,
                        face.map(blueice_font::web::WebFontId::from_u32),
                    );
                    y + (fragment.height - (ascent + descent)) / 2.0
                } else {
                    y
                };
                let features = {
                    let face_id = face.map(blueice_font::web::WebFontId::from_u32);
                    let supports = |tag: [u8; 4]| {
                        blueice_font::face_supports_feature(bold, italic, face_id, tag)
                    };
                    blueice_font::register_features(
                        &blueice_css::text_features(style, &supports).features,
                    )
                    .as_u32()
                };
                // Synthesized small capitals are smaller text on the same baseline.
                let font_size_px = style.font_size_px * fragment.size_scale;
                let face_id = face.map(blueice_font::web::WebFontId::from_u32);
                let text_y = if fragment.size_scale != 1.0 {
                    y + blueice_font::baseline_offset(style.font_size_px, bold, italic, face_id)
                        - blueice_font::baseline_offset(font_size_px, bold, italic, face_id)
                } else {
                    y
                };
                let mut emit = |x: f64, text: String, rtl: bool| {
                    out.push(PaintCommand::Text {
                        x,
                        y: text_y,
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
                    });
                };
                match spacing {
                    Some(spacing) => {
                        let mut cursor = x;
                        // A right-to-left run is spaced out already in the order it is drawn.
                        let drawn: String = if rtl {
                            blueice_font::visual_order(text)
                        } else {
                            text.clone()
                        };
                        for c in drawn.chars() {
                            emit(cursor, c.to_string(), false);
                            cursor += blueice_font::measure_text_width_in(
                                &c.to_string(),
                                font_size_px,
                                bold,
                                italic,
                                face_id,
                            ) + spacing;
                        }
                    }
                    None => emit(x, text.clone(), rtl),
                }
                paint_decorations(fragment, x, y, style, inherited, color, out);
            }
        }
        FragmentKind::Text(_) | FragmentKind::NativeText { .. } | FragmentKind::Placeholder(_) => {}
    }

    let native_clip = if let FragmentKind::NativeControl {
        content_x,
        content_y,
        content_width,
        content_height,
        ..
    } = fragment.kind
    {
        Some(Rect {
            x: x + content_x,
            y: y + content_y,
            width: content_width,
            height: content_height,
        })
    } else {
        None
    };
    // `overflow` other than visible clips the children to the box.
    let overflow_clip = (fragment.clips && native_clip.is_none()).then_some(Rect {
        x,
        y,
        width: fragment.width,
        height: fragment.height,
    });
    let clip = native_clip.or(overflow_clip);
    if let Some(rect) = clip {
        // A box that clips and has rounded corners clips its content to them.
        let radii = overflow_clip
            .zip(own_style)
            .map(|(rect, style)| corner_radii(style, rect))
            .filter(|radii| radii.iter().any(|(rx, ry)| *rx > 0.0 && *ry > 0.0));
        match radii {
            Some(radii) => out.push(PaintCommand::PushRoundClip { rect, radii }),
            None => out.push(PaintCommand::PushClip { rect }),
        }
    }
    let form = match &fragment.kind {
        FragmentKind::NativeControl { form, .. } => form.as_ref(),
        _ => None,
    };
    if form.is_none() {
        let is_visible = |child: &Fragment| {
            band.is_none_or(|(top, bottom)| may_show_in_band(child, y, styles, top, bottom))
        };
        let is_negative = |child: &Fragment| child.positioned && child.z_index.unwrap_or(0) < 0;
        let mut negative: Vec<_> = fragment
            .children
            .iter()
            .filter(|child| is_negative(child))
            .collect();
        negative.sort_by_key(|child| child.z_index);
        for child in negative.into_iter().filter(|child| is_visible(child)) {
            paint_fragment(child, x, y, styles, images, below, band, None, out);
        }

        let mut local = Vec::new();
        let positioned = deferred.unwrap_or(&mut local);
        for child in fragment
            .children
            .iter()
            .filter(|child| !is_negative(child) && is_visible(child))
        {
            if child.positioned {
                positioned.push(DeferredFragment {
                    fragment: child,
                    x,
                    y,
                    inherited: below,
                });
            } else {
                paint_fragment(
                    child,
                    x,
                    y,
                    styles,
                    images,
                    below,
                    band,
                    Some(positioned),
                    out,
                );
            }
        }
        local.sort_by_key(|item| item.fragment.z_index.unwrap_or(0));
        for item in local {
            paint_fragment(
                item.fragment,
                item.x,
                item.y,
                styles,
                images,
                item.inherited,
                band,
                None,
                out,
            );
        }
    }
    if let (Some(form), Some(rect), Some(style)) = (form, native_clip, own_style) {
        paint_native_form(form, rect, style, out);
    }
    if clip.is_some() {
        out.push(PaintCommand::PopClip);
    }
}

/// The page-supplied face the engine chose for this style's text (see `blueice_font::web`).
/// What the face lacks of the style's weight and slant (`-blueice-web-synth`: 1 bold, 2 italic):
/// text in a page face is `bold`/`italic` only to have the rasterizer make it so.
fn synthesis_of(style: &ComputedStyle) -> (bool, bool) {
    match style.other.get("-blueice-web-synth") {
        Some(Value::Number(n)) => (*n as u32 & 1 != 0, *n as u32 & 2 != 0),
        _ => (false, false),
    }
}

/// `(face, bold, italic)` of a run of text in `style`: with a page face, the weight and slant
/// the face lacks; without one, the style's own.
fn text_face(style: &ComputedStyle) -> (Option<u32>, bool, bool) {
    match face_of(style) {
        Some(face) => {
            let (bold, italic) = synthesis_of(style);
            (Some(face), bold, italic)
        }
        None => (None, style.is_bold(), style.is_italic()),
    }
}

fn face_of(style: &ComputedStyle) -> Option<u32> {
    match style.other.get("-blueice-web-font") {
        Some(Value::Number(n)) if *n >= 0.0 => Some(*n as u32),
        _ => None,
    }
}

/// The underline, overline and line-through strokes of one text run.
fn paint_decorations(
    fragment: &Fragment,
    x: f64,
    y: f64,
    style: &ComputedStyle,
    inherited: Inherited,
    color: Color,
    out: &mut Vec<PaintCommand>,
) {
    let (underline, overline, line_through) = decoration_lines(style);
    let (underline, overline, line_through) = (
        underline || inherited.underline,
        overline || inherited.overline,
        line_through || inherited.line_through,
    );
    if !(underline || overline || line_through) {
        return;
    }
    let size = style.font_size_px;
    let (ascent, descent) = blueice_font::ascent_descent_in(
        size,
        style.is_bold(),
        style.is_italic(),
        face_of(style).map(blueice_font::web::WebFontId::from_u32),
    );
    let baseline = y + (fragment.height - (ascent + descent)) / 2.0 + ascent;
    let thickness = (size / 16.0).max(1.0);
    let decoration_color = match style.other.get("text-decoration-color") {
        Some(Value::Color(Color::Rgba(r, g, b, a))) => {
            apply_opacity(Color::Rgba(*r, *g, *b, *a), inherited.opacity)
        }
        _ => color,
    };
    let mut stroke = |top: f64| {
        out.push(PaintCommand::Rect {
            rect: Rect {
                x,
                y: top,
                width: fragment.width + fragment.deco_after,
                height: thickness,
            },
            color: decoration_color,
        });
    };
    if underline {
        stroke(baseline + size * 0.1);
    }
    if overline {
        stroke(baseline - ascent);
    }
    if line_through {
        stroke(baseline - size * 0.3);
    }
}

fn paint_native_form(
    form: &blueice_layout::NativeForm,
    rect: Rect,
    style: &ComputedStyle,
    out: &mut Vec<PaintCommand>,
) {
    use blueice_layout::NativeForm;
    let opacity = style.opacity();
    let text = match form {
        NativeForm::Button(label) => label.clone(),
        NativeForm::CheckBox(checked) => if *checked { "☑" } else { "☐" }.to_string(),
        NativeForm::Radio(checked) => if *checked { "◉" } else { "○" }.to_string(),
        NativeForm::Select(label) => format!("{label} ▾"),
        NativeForm::SelectList {
            options,
            first,
            row_height,
            active,
        } => {
            for (index, option) in options.iter().enumerate().skip(*first) {
                let y = rect.y + (index - *first) as f64 * *row_height;
                if y >= rect.y + rect.height {
                    break;
                }
                if option.selected {
                    out.push(PaintCommand::Rect {
                        rect: Rect {
                            x: rect.x,
                            y,
                            width: rect.width,
                            height: *row_height,
                        },
                        color: apply_opacity(Color::Rgba(35, 100, 220, 255), opacity),
                    });
                }
                if *active == Some(option.node) {
                    let color = apply_opacity(Color::Rgba(20, 20, 20, 255), opacity);
                    for border in [
                        Rect {
                            x: rect.x,
                            y,
                            width: rect.width,
                            height: 1.0,
                        },
                        Rect {
                            x: rect.x,
                            y: y + *row_height - 1.0,
                            width: rect.width,
                            height: 1.0,
                        },
                    ] {
                        out.push(PaintCommand::Rect {
                            rect: border,
                            color,
                        });
                    }
                }
                out.push(PaintCommand::Text {
                    x: rect.x + 3.0,
                    y,
                    text: option.label.clone(),
                    color: apply_opacity(
                        if option.disabled {
                            Color::Rgba(128, 128, 128, 255)
                        } else if option.selected {
                            Color::Rgba(255, 255, 255, 255)
                        } else {
                            style.color
                        },
                        opacity,
                    ),
                    font_size_px: style.font_size_px,
                    bold: text_face(style).1,
                    italic: text_face(style).2,
                    face: face_of(style),
                    rtl: false,
                    orient: TextOrient::Horizontal,
                    breadth: 0.0,
                    features: 0,
                });
            }
            return;
        }
        NativeForm::Range { min, max, value } => {
            let fraction = if max > min {
                (value - min) / (max - min)
            } else {
                0.0
            };
            let fraction = if fraction.is_finite() {
                fraction.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let y = rect.y + rect.height / 2.0;
            out.push(PaintCommand::Rect {
                rect: Rect {
                    x: rect.x,
                    y: y - 1.0,
                    width: rect.width,
                    height: 3.0,
                },
                color: apply_opacity(Color::Rgba(130, 130, 130, 255), opacity),
            });
            out.push(PaintCommand::Rect {
                rect: Rect {
                    x: rect.x + fraction * (rect.width - 6.0).max(0.0),
                    y: y - 6.0,
                    width: 6.0,
                    height: 12.0,
                },
                color: apply_opacity(Color::Rgba(35, 100, 220, 255), opacity),
            });
            return;
        }
    };
    out.push(PaintCommand::Text {
        x: rect.x,
        y: rect.y,
        text,
        color: apply_opacity(style.color, opacity),
        font_size_px: style.font_size_px,
        bold: text_face(style).1,
        italic: text_face(style).2,
        face: face_of(style),
        rtl: false,
        orient: TextOrient::Horizontal,
        breadth: 0.0,
        features: 0,
    });
}

/// The colour the whole canvas is painted with: the root element's `background-color`, or, if it
/// has none, the `<body>`'s (CSS Backgrounds 3, 2.11.2: the root's background covers the canvas,
/// not just the root box, which is only as tall as the content). `None` leaves the canvas as the
/// host's own default.
pub fn canvas_background(
    fragment: &Fragment,
    styles: &HashMap<NodeId, ComputedStyle>,
) -> Option<Color> {
    fn first_with_node(f: &Fragment) -> Option<&Fragment> {
        if f.node.is_some() {
            return Some(f);
        }
        f.children.iter().find_map(first_with_node)
    }
    let colour_of = |f: &Fragment| {
        let style = styles.get(&f.node?)?;
        let value = style.other.get("background-color")?;
        as_color(value, style.color).filter(|c| !matches!(c, Color::Rgba(_, _, _, 0)))
    };
    // The first fragment with an element behind it is the root element; its first such child is
    // the body.
    let root = first_with_node(fragment)?;
    colour_of(root).or_else(|| {
        root.children
            .iter()
            .find(|c| c.node.is_some())
            .and_then(colour_of)
    })
}

/// Builds the paint command list for `fragment` (as produced by
/// `blueice_layout::layout`), looking up each fragment's colors/fonts
/// from `styles` (the same computed-style map layout was built from).
pub fn paint(fragment: &Fragment, styles: &HashMap<NodeId, ComputedStyle>) -> Frame {
    paint_with_images(fragment, styles, &ImageMap::default())
}

/// The decoded images a page has, by the node that shows them: replaced
/// elements (`<img>`, an inline `<svg>`) and CSS `background-image` urls.
#[derive(Debug, Clone, Default)]
pub struct ImageMap {
    pub content: HashMap<NodeId, Arc<RasterImage>>,
    pub background: HashMap<NodeId, Arc<RasterImage>>,
    /// The pictures of a box's background layers when it has more than one, by `(node, layer)`.
    pub layers: HashMap<(NodeId, usize), Arc<RasterImage>>,
}

/// [`paint`] with the page's decoded images.
pub fn paint_with_images(
    fragment: &Fragment,
    styles: &HashMap<NodeId, ComputedStyle>,
    images: &ImageMap,
) -> Frame {
    paint_band_with_images(fragment, styles, images, None)
}

/// How far past its box a fragment may draw: glyph overhang, outlines and
/// the largest shadow blur this painter keeps culling for. A box with a
/// `box-shadow` gets the larger allowance.
const OVERHANG: f64 = 16.0;
const SHADOW_OVERHANG: f64 = 400.0;

/// Whether anything in `fragment`'s subtree can be drawn inside the vertical
/// band `top..bottom` (page coordinates; `parent_y` is its parent's page y).
/// Only boxes that clip their content, or whose children all lie within their
/// own box, let a whole subtree be skipped on the box alone, so every
/// descendant's extent is taken into account.
fn may_show_in_band(
    fragment: &Fragment,
    parent_y: f64,
    styles: &StyleMap,
    top: f64,
    bottom: f64,
) -> bool {
    let y = parent_y + fragment.y;
    let (low, high) = subtree_extent(fragment, y, styles);
    high >= top && low <= bottom
}

fn subtree_extent(fragment: &Fragment, y: f64, styles: &StyleMap) -> (f64, f64) {
    let shadowed = fragment
        .style_node
        .or(fragment.node)
        .and_then(|n| styles.get(&n))
        .is_some_and(|style| style.other.contains_key("box-shadow"));
    let reach = if shadowed { SHADOW_OVERHANG } else { OVERHANG };
    let mut low = y - reach;
    let mut high = y + fragment.height + reach;
    // An `overflow` clip bounds everything inside it to the box.
    if !fragment.clips {
        for child in &fragment.children {
            let (child_low, child_high) = subtree_extent(child, y + child.y, styles);
            low = low.min(child_low);
            high = high.max(child_high);
        }
    }
    (low, high)
}

/// [`paint_with_images`] limited to the vertical band `top..bottom` (page
/// coordinates), skipping subtrees that cannot reach it. `None` paints it all.
pub fn paint_band_with_images(
    fragment: &Fragment,
    styles: &HashMap<NodeId, ComputedStyle>,
    images: &ImageMap,
    band: Option<(f64, f64)>,
) -> Frame {
    let mut commands = Vec::new();
    paint_fragment(
        fragment,
        0.0,
        0.0,
        styles,
        images,
        Inherited::root(),
        band,
        None,
        &mut commands,
    );
    Frame {
        width: fragment.width,
        height: fragment.height,
        commands,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blueice_css::{cascade, ua_stylesheet, Origin};
    use blueice_layout::Constraints;

    fn paint_html(html: &str, css: &str, width: f64) -> Frame {
        let doc = blueice_html::parse(html);
        let ua = ua_stylesheet();
        // These tests are about painting, not the UA's default margins.
        let author = blueice_css::parse(&format!(
            "html,body,div,p,ul,ol,li,h1,h2,h3,pre,blockquote,hr {{ margin: 0; }} {css}"
        ))
        .rules;
        let sheets: Vec<(Origin, &[blueice_css::Rule])> =
            vec![(Origin::Ua, &ua), (Origin::Author, &author)];
        let styles = cascade(&doc, &sheets);
        let fragment = blueice_layout::layout(
            &doc,
            doc.root(),
            &styles,
            Constraints {
                available_width: width,
                viewport_height: 720.0,
            },
        );
        paint(&fragment, &styles)
    }

    #[test]
    fn a_rotated_box_is_painted_between_a_push_and_a_pop_of_its_matrix() {
        let f = paint_html(
            "<div><p></p></div>",
            "div { width: 40px; height: 20px; background-color: red; transform: rotate(90deg) } p { background-color: blue; height: 5px }",
            320.0,
        );
        let kinds: Vec<&str> = f
            .commands
            .iter()
            .map(|c| match c {
                PaintCommand::PushTransform { .. } => "push",
                PaintCommand::PopTransform => "pop",
                PaintCommand::Rect { .. } => "rect",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["push", "rect", "rect", "pop"], "{kinds:?}");
        let PaintCommand::PushTransform { matrix } = &f.commands[0] else {
            unreachable!()
        };
        // About the box's centre (20, 10): that point stays, the top-left goes to the top-right.
        let at = |x: f64, y: f64| {
            (
                matrix[0] * x + matrix[2] * y + matrix[4],
                matrix[1] * x + matrix[3] * y + matrix[5],
            )
        };
        let (cx, cy) = at(20.0, 10.0);
        assert!(
            (cx - 20.0).abs() < 1e-6 && (cy - 10.0).abs() < 1e-6,
            "{:?}",
            (cx, cy)
        );
        let (tx, ty) = at(0.0, 0.0);
        assert!(
            (tx - 30.0).abs() < 1e-6 && (ty + 10.0).abs() < 1e-6,
            "{:?}",
            (tx, ty)
        );
    }

    #[test]
    fn a_blurred_box_is_painted_inside_a_blur_group() {
        let f = paint_html(
            "<div></div>",
            "div { width: 40px; height: 20px; background-color: red; filter: blur(5px) }",
            320.0,
        );
        let kinds: Vec<String> = f
            .commands
            .iter()
            .map(|c| match c {
                PaintCommand::PushBlur { radius } => format!("blur{radius}"),
                PaintCommand::PopBlur => "endblur".into(),
                PaintCommand::Rect { .. } => "rect".into(),
                _ => "other".into(),
            })
            .collect();
        assert_eq!(kinds, ["blur5", "rect", "endblur"], "{kinds:?}");
    }

    #[test]
    fn a_gradient_mask_wraps_the_box_in_a_mask_group() {
        let f = paint_html(
            "<div></div>",
            "div { width: 40px; height: 20px; background-color: red; \
             mask-image: conic-gradient(black, transparent), linear-gradient(black, transparent); mask-composite: intersect }",
            320.0,
        );
        let kinds: Vec<String> = f
            .commands
            .iter()
            .map(|c| match c {
                PaintCommand::PushMask {
                    layers, intersect, ..
                } => format!("mask{}{}", layers.len(), if *intersect { "i" } else { "" }),
                PaintCommand::PopMask => "endmask".into(),
                PaintCommand::Rect { .. } => "rect".into(),
                _ => "other".into(),
            })
            .collect();
        assert_eq!(kinds, ["mask2i", "rect", "endmask"], "{kinds:?}");
    }

    #[test]
    fn a_picture_mask_is_not_a_gradient_mask() {
        let f = paint_html(
            "<div></div>",
            "div { width: 4px; height: 4px; background-color: red; mask-image: url(m.svg) }",
            100.0,
        );
        assert!(!f
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::PushMask { .. })));
    }

    #[test]
    fn filters_that_are_not_a_positive_blur_paint_normally() {
        for css in ["filter: none", "filter: blur(0px)", "filter: grayscale(1)"] {
            let f = paint_html(
                "<div></div>",
                &format!("div {{ width: 4px; height: 4px; background-color: red; {css} }}"),
                100.0,
            );
            assert!(
                !f.commands
                    .iter()
                    .any(|c| matches!(c, PaintCommand::PushBlur { .. })),
                "{css}"
            );
        }
    }

    #[test]
    fn an_untransformed_page_has_no_transform_commands() {
        let f = paint_html("<div></div>", "div { width: 40px; height: 20px; background-color: red; transform: translate(3px, 4px) }", 320.0);
        assert!(!f.commands.iter().any(|c| matches!(
            c,
            PaintCommand::PushTransform { .. } | PaintCommand::PopTransform
        )));
    }

    #[test]
    fn a_translated_box_is_painted_where_it_was_moved_to() {
        let rect_of = |css: &str| {
            let f = paint_html(
                "<div></div>",
                &format!("div {{ background-color: red; width: 40px; height: 20px; {css} }}"),
                320.0,
            );
            f.commands
                .into_iter()
                .find_map(|c| match c {
                    PaintCommand::Rect { rect, .. } => Some(rect),
                    _ => None,
                })
                .expect("a Rect command")
        };
        let at = rect_of("");
        let moved = rect_of("transform: translate(-50%, 10px)");
        assert_eq!((moved.x - at.x, moved.y - at.y), (-20.0, 10.0));
        assert_eq!((moved.width, moved.height), (at.width, at.height));
    }

    fn canvas(html: &str, css: &str) -> Option<Color> {
        let doc = blueice_html::parse(html);
        let ua = ua_stylesheet();
        let author = blueice_css::parse(css).rules;
        let sheets: Vec<(Origin, &[blueice_css::Rule])> =
            vec![(Origin::Ua, &ua), (Origin::Author, &author)];
        let styles = cascade(&doc, &sheets);
        let fragment = blueice_layout::layout(
            &doc,
            doc.root(),
            &styles,
            Constraints {
                available_width: 320.0,
                viewport_height: 720.0,
            },
        );
        canvas_background(&fragment, &styles)
    }

    #[test]
    fn the_canvas_takes_the_roots_background_or_else_the_bodys() {
        let red = Some(Color::Rgba(255, 0, 0, 255));
        assert_eq!(canvas("<p>x</p>", "html { background: red }"), red);
        assert_eq!(canvas("<p>x</p>", "body { background-color: red }"), red);
        // the root's wins over the body's
        let blue = Some(Color::Rgba(0, 0, 255, 255));
        assert_eq!(
            canvas(
                "<p>x</p>",
                "html { background: blue } body { background: red }"
            ),
            blue
        );
        assert_eq!(canvas("<p>x</p>", "p { background: red }"), None);
        assert_eq!(canvas("<p>x</p>", ""), None);
    }

    #[test]
    fn a_gradient_in_a_multi_layer_background_is_painted_whichever_layer_it_is() {
        let gradients = |rule: &str| {
            let f = paint_html(
                "<div></div>",
                &format!("div {{ width: 40px; height: 20px; {rule} }}"),
                320.0,
            );
            f.commands
                .iter()
                .filter(|c| matches!(c, PaintCommand::Gradient { .. }))
                .count()
        };
        assert_eq!(gradients("background-image: linear-gradient(red, blue)"), 1);
        assert_eq!(
            gradients("background-image: url(x.png), linear-gradient(red, blue)"),
            1
        );
        assert_eq!(
            gradients("background: url(x.png), linear-gradient(red, blue) no-repeat"),
            1
        );
        assert_eq!(gradients("background-image: url(x.png)"), 0);
    }

    #[test]
    fn frame_size_matches_the_root_fragment() {
        let f = paint_html("<p>hi</p>", "", 320.0);
        assert_eq!(f.width, 320.0);
        assert!(f.height > 0.0);
    }

    #[test]
    fn background_color_produces_a_rect_command() {
        let f = paint_html("<div></div>", "div { background-color: red; }", 320.0);
        let rect = f
            .commands
            .iter()
            .find(|c| matches!(c, PaintCommand::Rect { .. }))
            .expect("a Rect command");
        assert_eq!(
            *rect,
            PaintCommand::Rect {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 320.0,
                    height: 0.0
                },
                color: Color::Rgba(255, 0, 0, 255)
            }
        );
    }

    #[test]
    fn opacity_multiplies_the_backgrounds_alpha_channel() {
        let f = paint_html(
            "<div></div>",
            "div { background-color: red; opacity: 0.5; }",
            320.0,
        );
        let PaintCommand::Rect { color, .. } = f
            .commands
            .iter()
            .find(|c| matches!(c, PaintCommand::Rect { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(*color, Color::Rgba(255, 0, 0, 128));
    }

    #[test]
    fn right_to_left_text_is_painted_flagged_and_left_to_right_text_is_not() {
        let f = paint_html("<p>abc \u{5d0}\u{5d1}\u{5d2}</p>", "", 320.0);
        let texts: Vec<(String, bool)> = f
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Text { text, rtl, .. } => Some((text.clone(), *rtl)),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            [
                ("abc".to_string(), false),
                ("\u{5d0}\u{5d1}\u{5d2}".to_string(), true)
            ]
        );
    }

    #[test]
    fn letter_spaced_right_to_left_text_is_emitted_a_character_at_a_time_in_drawn_order() {
        let f = paint_html(
            "<p>\u{5d0}\u{5d1}\u{5d2}</p>",
            "p { letter-spacing: 2px }",
            320.0,
        );
        let chars: Vec<(char, f64, bool)> = f
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Text { text, x, rtl, .. } => {
                    Some((text.chars().next().unwrap(), *x, *rtl))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            chars.iter().map(|c| c.0).collect::<String>(),
            "\u{5d2}\u{5d1}\u{5d0}",
            "left to right on screen, the last letter comes first"
        );
        assert!(chars.windows(2).all(|w| w[0].1 < w[1].1));
        assert!(chars.iter().all(|c| !c.2), "already in drawn order");
    }

    #[test]
    fn vertical_text_is_painted_with_its_orientation_and_the_width_of_its_column() {
        let f = paint_html(
            "<div>\u{65e5}\u{672c}abc</div>",
            "div { writing-mode: vertical-rl; width: 80px; height: 200px; line-height: 30px }",
            320.0,
        );
        let runs: Vec<(String, TextOrient, f64, f64)> = f
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Text {
                    text,
                    orient,
                    breadth,
                    y,
                    ..
                } => Some((text.clone(), *orient, *breadth, *y)),
                _ => None,
            })
            .collect();
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert_eq!(
            (runs[0].0.as_str(), runs[0].1),
            ("\u{65e5}\u{672c}", TextOrient::Upright)
        );
        assert_eq!(
            (runs[1].0.as_str(), runs[1].1),
            ("abc", TextOrient::Sideways)
        );
        assert!(
            runs.iter().all(|r| (r.2 - 30.0).abs() < 0.5),
            "a column is a line high: {runs:?}"
        );
        assert!(runs[1].3 > runs[0].3, "abc is below the ideographs");
        let horizontal = paint_html("<p>abc</p>", "", 320.0);
        assert!(horizontal.commands.iter().all(|c| !matches!(
            c,
            PaintCommand::Text { orient, .. } if *orient != TextOrient::Horizontal
        )));
        let dump = dump_frame(&f);
        assert!(
            dump.contains(" upright") && dump.contains(" sideways"),
            "{dump}"
        );
    }

    #[test]
    fn text_that_runs_up_starts_at_the_bottom_and_combined_digits_are_marked() {
        let up = paint_html(
            "<div>abc</div>",
            "div { writing-mode: sideways-lr; width: 60px; height: 200px }",
            320.0,
        );
        let (orient, y) = up
            .commands
            .iter()
            .find_map(|c| match c {
                PaintCommand::Text { orient, y, .. } => Some((*orient, *y)),
                _ => None,
            })
            .unwrap();
        assert_eq!(orient, TextOrient::SidewaysCcw);
        assert!(
            (y - 200.0).abs() < 0.01,
            "the run starts at the bottom of the box: {y}"
        );
        assert!(dump_frame(&up).contains(" sideways-ccw"));
        let tcy = paint_html(
            "<div>\u{5e73}<span style='text-combine-upright:all'>26</span></div>",
            "div { writing-mode: vertical-rl; width: 60px; height: 200px }",
            320.0,
        );
        assert!(dump_frame(&tcy).contains(" combined"));
    }

    #[test]
    fn text_carries_the_feature_set_its_style_asks_for() {
        let features = |css: &str| -> Vec<u32> {
            paint_html("<p>AV</p>", css, 320.0)
                .commands
                .iter()
                .filter_map(|c| match c {
                    PaintCommand::Text { features, .. } => Some(*features),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(features(""), [0], "the font's defaults are set 0");
        let off = features("p { font-kerning: none }");
        assert_ne!(off[0], 0);
        assert_eq!(
            features("p { font-feature-settings: \"kern\" 0 }"),
            off,
            "the same settings are the same set"
        );
        assert_ne!(features("p { font-variant-numeric: tabular-nums }"), off);
    }

    #[test]
    fn synthesized_small_capitals_are_drawn_smaller_on_the_same_baseline() {
        let f = paint_html("<p>Hi</p>", "p { font-variant: small-caps }", 320.0);
        let runs: Vec<(String, f64, f64)> = f
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Text {
                    text,
                    font_size_px,
                    y,
                    ..
                } => Some((text.clone(), *font_size_px, *y)),
                _ => None,
            })
            .collect();
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert_eq!((runs[0].0.as_str(), runs[0].1), ("H", 16.0));
        assert_eq!(runs[1].0, "I");
        assert!((runs[1].1 - 11.2).abs() < 0.01);
        // the baselines agree: each run's top plus its own ascent is the same line
        let base =
            |(size, y): (f64, f64)| y + blueice_font::baseline_offset(size, false, false, None);
        assert!((base((runs[0].1, runs[0].2)) - base((runs[1].1, runs[1].2))).abs() < 0.01);
    }

    #[test]
    fn opacity_multiplies_text_and_border_alpha_too() {
        let f = paint_html(
            "<div style=\"border: 1px solid black; opacity: 0.5;\">x</div>",
            "",
            320.0,
        );
        let PaintCommand::BorderEdge { color, .. } = f
            .commands
            .iter()
            .find(|c| matches!(c, PaintCommand::BorderEdge { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(*color, Color::Rgba(0, 0, 0, 128));
        let PaintCommand::Text { color, .. } = f
            .commands
            .iter()
            .find(|c| matches!(c, PaintCommand::Text { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(*color, Color::Rgba(0, 0, 0, 128));
    }

    #[test]
    fn default_opacity_leaves_alpha_unchanged() {
        let f = paint_html("<div></div>", "div { background-color: red; }", 320.0);
        let PaintCommand::Rect { color, .. } = f
            .commands
            .iter()
            .find(|c| matches!(c, PaintCommand::Rect { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(*color, Color::Rgba(255, 0, 0, 255));
    }

    #[test]
    fn no_background_color_produces_no_rect_command() {
        let f = paint_html("<div>x</div>", "", 320.0);
        assert!(!f
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::Rect { .. })));
    }

    #[test]
    fn text_produces_a_text_command_with_color_and_font_size() {
        let f = paint_html("<p>hi</p>", "p { color: blue; font-size: 20px; }", 320.0);
        let text = f
            .commands
            .iter()
            .find(|c| matches!(c, PaintCommand::Text { .. }))
            .expect("a Text command");
        match text {
            PaintCommand::Text {
                text,
                color,
                font_size_px,
                ..
            } => {
                assert_eq!(text, "hi");
                assert_eq!(*color, Color::Rgba(0, 0, 255, 255));
                assert_eq!(*font_size_px, 20.0);
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_placeholder_is_drawn_in_a_muted_colour_whatever_the_text_colour_is() {
        let f = paint_html(
            "<input placeholder='Search Wikipedia'>",
            "input { color: rgb(0, 0, 255); }",
            320.0,
        );
        let hint = f
            .commands
            .iter()
            .find_map(|c| match c {
                PaintCommand::Text { text, color, .. } if text == "Search Wikipedia" => {
                    Some(*color)
                }
                _ => None,
            })
            .expect("the placeholder is drawn");
        assert_eq!(hint, Color::Rgba(117, 117, 117, 255));
    }

    #[test]
    fn text_in_a_tall_line_sits_in_the_middle_of_its_line_box() {
        // half-leading: with `line-height: 100px` the glyphs are centred in the line, not at its top
        let f = paint_html(
            "<div>hi</div>",
            "div { line-height: 100px; font-size: 16px }",
            320.0,
        );
        let y = f
            .commands
            .iter()
            .find_map(|c| match c {
                PaintCommand::Text { y, .. } => Some(*y),
                _ => None,
            })
            .expect("text");
        assert!(y > 30.0 && y < 50.0, "the text starts at y={y}");
    }

    #[test]
    fn bold_and_italic_elements_produce_text_commands_flagged_accordingly() {
        let f = paint_html("<p>a <b>b</b> <i>c</i> <em>d</em></p>", "", 320.0);
        let flags_for = |word: &str| -> (bool, bool) {
            f.commands
                .iter()
                .find_map(|c| {
                    if let PaintCommand::Text {
                        text, bold, italic, ..
                    } = c
                    {
                        (text == word).then_some((*bold, *italic))
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| panic!("no Text command for {word:?}"))
        };
        assert_eq!(flags_for("a"), (false, false));
        assert_eq!(flags_for("b"), (true, false), "<b> is bold, not italic");
        assert_eq!(flags_for("c"), (false, true), "<i> is italic, not bold");
        assert_eq!(
            flags_for("d"),
            (false, true),
            "<em> (UA stylesheet: font-style: italic) is italic too"
        );
    }

    #[test]
    fn numeric_font_weight_of_600_or_above_counts_as_bold() {
        let f = paint_html("<p>x</p>", "p { font-weight: 700; }", 320.0);
        assert!(matches!(
            f.commands
                .iter()
                .find(|c| matches!(c, PaintCommand::Text { .. })),
            Some(PaintCommand::Text { bold: true, .. })
        ));
    }

    #[test]
    fn border_with_explicit_style_and_color_produces_four_edges() {
        let f = paint_html("<div>x</div>", "div { border: 2px solid green; }", 320.0);
        let edges: Vec<_> = f
            .commands
            .iter()
            .filter(|c| matches!(c, PaintCommand::BorderEdge { .. }))
            .collect();
        assert_eq!(edges.len(), 4);
        for edge in &edges {
            if let PaintCommand::BorderEdge { color, .. } = edge {
                assert_eq!(*color, Color::Rgba(0, 128, 0, 255));
            }
        }
    }

    #[test]
    fn border_width_without_a_style_paints_nothing() {
        // CSS's initial border-style is `none` -- a bare border-width
        // with no explicit style must not draw a border.
        let f = paint_html("<div>x</div>", "div { border-top-width: 5px; }", 320.0);
        assert!(!f
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::BorderEdge { .. })));
    }

    #[test]
    fn border_style_none_paints_nothing_even_with_a_width() {
        let f = paint_html(
            "<div>x</div>",
            "div { border-width: 5px; border-style: none; }",
            320.0,
        );
        assert!(!f
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::BorderEdge { .. })));
    }

    #[test]
    fn border_color_defaults_to_currentcolor_when_unset() {
        let f = paint_html(
            "<div>x</div>",
            "div { color: purple; border-style: solid; border-width: 1px; }",
            320.0,
        );
        let edge = f
            .commands
            .iter()
            .find(|c| matches!(c, PaintCommand::BorderEdge { .. }))
            .unwrap();
        if let PaintCommand::BorderEdge { color, .. } = edge {
            assert_eq!(*color, Color::Rgba(128, 0, 128, 255));
        }
    }

    #[test]
    fn border_edges_are_positioned_along_the_correct_sides() {
        let f = paint_html(
            "<div>x</div>",
            "div { width: 100px; height: 50px; border: 4px solid black; }",
            320.0,
        );
        let edges: HashMap<_, _> = f
            .commands
            .iter()
            .filter_map(|c| {
                if let PaintCommand::BorderEdge { rect, .. } = c {
                    Some(*rect)
                } else {
                    None
                }
            })
            .map(|r| ((r.x as i64, r.y as i64, r.width as i64, r.height as i64), r))
            .collect();
        // top: full width, 4px tall, at the box's own origin
        assert!(
            edges
                .values()
                .any(|r| r.height == 4.0 && r.width == 108.0 && r.y == 0.0),
            "top edge"
        );
        // bottom: full width, 4px tall, flush with the box's bottom
        assert!(
            edges
                .values()
                .any(|r| r.height == 4.0 && r.width == 108.0 && (r.y - 54.0).abs() < 0.01),
            "bottom edge"
        );
        // left/right: full height, 4px wide
        assert!(
            edges
                .values()
                .any(|r| r.width == 4.0 && r.height == 58.0 && r.x == 0.0),
            "left edge"
        );
        assert!(
            edges
                .values()
                .any(|r| r.width == 4.0 && r.height == 58.0 && (r.x - 104.0).abs() < 0.01),
            "right edge"
        );
    }

    #[test]
    fn nested_boxes_paint_parent_background_before_child_content() {
        let f = paint_html("<div>x</div>", "div { background-color: red; }", 320.0);
        let rect_pos = f
            .commands
            .iter()
            .position(|c| matches!(c, PaintCommand::Rect { .. }))
            .unwrap();
        let text_pos = f
            .commands
            .iter()
            .position(|c| matches!(c, PaintCommand::Text { .. }))
            .unwrap();
        assert!(
            rect_pos < text_pos,
            "background must be emitted before the text painted on top of it"
        );
    }

    // ---- interaction test: added by a dedicated post-implementation
    // test-review pass (per TEST_PLAN.md's Definition of Done) -- the
    // single-box tests above don't exercise paint order across nested
    // boxes that each have their own background, or confirm that a
    // Line fragment (a pure layout grouping) never emits a command of
    // its own.

    #[test]
    fn nested_boxes_each_paint_their_own_background_in_outer_to_inner_order() {
        let f = paint_html(
            "<div><p>x</p></div>",
            "div { background-color: red; } p { background-color: blue; }",
            320.0,
        );
        // exactly: outer rect, inner rect, text -- nothing else (in
        // particular, the Line fragment wrapping "x" contributes no
        // command of its own).
        assert_eq!(f.commands.len(), 3);
        assert_eq!(
            f.commands[0],
            PaintCommand::Rect {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 320.0,
                    height: 19.1875
                },
                color: Color::Rgba(255, 0, 0, 255)
            }
        );
        assert_eq!(
            f.commands[1],
            PaintCommand::Rect {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 320.0,
                    height: 19.1875
                },
                color: Color::Rgba(0, 0, 255, 255)
            }
        );
        assert!(
            matches!(f.commands[2], PaintCommand::Text { .. }),
            "outer bg, then inner bg, then the text on top of both"
        );
    }

    #[test]
    fn fragment_with_no_computed_style_paints_nothing_for_itself() {
        let fragment = Fragment {
            node: None,
            kind: FragmentKind::Block,
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
            children: vec![],
            ..Fragment::empty_block()
        };
        let styles = StyleMap::new();
        let frame = paint(&fragment, &styles);
        assert!(frame.commands.is_empty());
    }

    #[test]
    fn dump_frame_formats_each_command_kind_on_its_own_line() {
        let frame = Frame {
            width: 100.0,
            height: 20.0,
            commands: vec![
                PaintCommand::Rect {
                    rect: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 100.0,
                        height: 20.0,
                    },
                    color: Color::Rgba(255, 0, 0, 255),
                },
                PaintCommand::BorderEdge {
                    rect: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 100.0,
                        height: 4.0,
                    },
                    color: Color::Rgba(0, 0, 0, 255),
                },
                PaintCommand::Text {
                    x: 1.0,
                    y: 2.0,
                    text: "hi".to_string(),
                    color: Color::Rgba(0, 0, 255, 255),
                    font_size_px: 16.0,
                    bold: false,
                    italic: false,
                    face: None,
                    rtl: false,
                    orient: TextOrient::Horizontal,
                    breadth: 0.0,
                    features: 0,
                },
                PaintCommand::Text {
                    x: 1.0,
                    y: 20.0,
                    text: "yo".to_string(),
                    color: Color::Rgba(0, 0, 255, 255),
                    font_size_px: 16.0,
                    bold: true,
                    italic: true,
                    face: None,
                    rtl: true,
                    orient: TextOrient::Horizontal,
                    breadth: 0.0,
                    features: 0,
                },
            ],
        };
        assert_eq!(
            dump_frame(&frame),
            "rect 0.0,0.0 100.0x20.0 #ff0000\nborder 0.0,0.0 100.0x4.0 #000000\ntext 1.0,2.0 \"hi\" #0000ff 16.0 normal normal\ntext 1.0,20.0 \"yo\" #0000ff 16.0 bold italic rtl\n"
        );
    }

    #[test]
    fn dump_frame_of_an_empty_frame_is_empty_string() {
        let frame = Frame {
            width: 0.0,
            height: 0.0,
            commands: vec![],
        };
        assert_eq!(dump_frame(&frame), "");
    }

    // ---- inherited opacity, visibility, clipping, paint order, decoration ----

    fn rects(frame: &Frame) -> Vec<(Rect, Color)> {
        frame
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Rect { rect, color } => Some((*rect, *color)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn nested_opacity_multiplies_down_the_tree() {
        let frame = paint_html(
            "<div class=a><div class=b>x</div></div>",
            ".a { opacity: 0.5; background-color: #000000; } .b { opacity: 0.5; background-color: #ffffff; }",
            200.0,
        );
        let colors: Vec<_> = rects(&frame).into_iter().map(|(_, c)| c).collect();
        assert_eq!(colors[0], Color::Rgba(0, 0, 0, 128));
        assert_eq!(
            colors[1],
            Color::Rgba(255, 255, 255, 64),
            "0.5 of 0.5, not just 0.5"
        );
        let text = frame
            .commands
            .iter()
            .find_map(|c| match c {
                PaintCommand::Text { color, .. } => Some(*color),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            text,
            Color::Rgba(0, 0, 0, 64),
            "text takes the whole chain too, once"
        );
    }

    #[test]
    fn a_fully_transparent_parent_hides_its_whole_subtree_visually() {
        let frame = paint_html(
            "<div class=a><p>kept</p></div>",
            ".a { opacity: 0; }",
            200.0,
        );
        for command in &frame.commands {
            if let PaintCommand::Text {
                color: Color::Rgba(_, _, _, a),
                ..
            } = command
            {
                assert_eq!(*a, 0);
            }
        }
    }

    #[test]
    fn visibility_hidden_paints_nothing_of_its_own_but_visible_children_show() {
        let frame = paint_html(
            "<div class=a>hidden <b class=v>shown</b></div>",
            ".a { visibility: hidden; background-color: #ff0000; } .v { visibility: visible; }",
            200.0,
        );
        assert!(
            rects(&frame).is_empty(),
            "the hidden box's background is skipped"
        );
        let texts: Vec<_> = frame
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(texts, vec!["shown"], "only the visible descendant paints");
    }

    #[test]
    fn overflow_hidden_clips_its_children_to_the_box() {
        let frame = paint_html(
            "<div class=a><p>x</p></div>",
            ".a { overflow: hidden; width: 50px; height: 30px; }",
            200.0,
        );
        let dump = dump_frame(&frame);
        assert!(dump.contains("clip 0.0,0.0 50.0x30.0"), "{dump}");
        let clip = dump.find("clip ").unwrap();
        let text = dump.find("text ").unwrap();
        let endclip = dump.find("endclip").unwrap();
        assert!(clip < text && text < endclip);
    }

    #[test]
    fn overflow_hidden_with_a_border_radius_clips_its_children_to_the_rounded_box() {
        let frame = paint_html(
            "<div class=a><p>x</p></div><div class=b><p>y</p></div>",
            ".a { overflow: hidden; border-radius: 10px; width: 50px; height: 30px; } \
             .b { overflow: hidden; width: 50px; height: 30px; }",
            200.0,
        );
        let dump = dump_frame(&frame);
        assert!(
            dump.contains("roundclip 0.0,0.0 50.0x30.0 10.0x10.0/10.0x10.0/10.0x10.0/10.0x10.0"),
            "{dump}"
        );
        // A square box still uses the plain clip.
        assert!(dump.contains("\nclip 0.0,30.0 50.0x30.0"), "{dump}");
        assert_eq!(dump.matches("endclip").count(), 2, "{dump}");
    }

    #[test]
    fn text_in_a_page_font_names_the_face_it_is_drawn_with() {
        let frame = paint_html(
            "<p class=w>web</p><p>plain</p>",
            ".w { -blueice-web-font: 7; }",
            200.0,
        );
        let faces: Vec<(String, Option<u32>)> = frame
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Text { text, face, .. } => Some((text.clone(), *face)),
                _ => None,
            })
            .collect();
        assert_eq!(
            faces,
            [("web".to_string(), Some(7)), ("plain".to_string(), None)]
        );
        let dump = dump_frame(&frame);
        assert!(
            dump.contains("\"web\" #000000 16.0 normal normal face=7"),
            "{dump}"
        );
        assert!(
            dump.contains("\"plain\" #000000 16.0 normal normal\n"),
            "{dump}"
        );
    }

    #[test]
    fn text_in_a_page_face_is_bold_or_italic_only_where_the_face_lacks_it() {
        let frame = paint_html(
            "<p class=a>one</p><p class=b>two</p><p class=c>three</p><p class=d>four</p>",
            ".a, .b, .c { -blueice-web-font: 7; font-weight: bold; font-style: italic } \
             .b { -blueice-web-synth: 1 } .c { -blueice-web-synth: 2 } \
             .d { font-weight: bold; font-style: italic }",
            300.0,
        );
        let flags = |w: &str| {
            frame.commands.iter().find_map(|c| match c {
                PaintCommand::Text {
                    text, bold, italic, ..
                } if text == w => Some((*bold, *italic)),
                _ => None,
            })
        };
        assert_eq!(flags("one"), Some((false, false)), "the face covers both");
        assert_eq!(flags("two"), Some((true, false)));
        assert_eq!(flags("three"), Some((false, true)));
        assert_eq!(
            flags("four"),
            Some((true, true)),
            "no page face: the style's own"
        );
    }

    #[test]
    fn text_in_native_controls_is_drawn_in_the_page_font_too() {
        let frame = paint_html(
            "<input value=typed><select><option selected>pick</option></select>",
            "input, select { -blueice-web-font: 7; }",
            300.0,
        );
        let faces: Vec<(String, Option<u32>)> = frame
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Text { text, face, .. } => Some((text.clone(), *face)),
                _ => None,
            })
            .collect();
        assert!(faces.iter().any(|(t, _)| t == "typed"), "{faces:?}");
        assert!(faces.iter().all(|(_, f)| *f == Some(7)), "{faces:?}");
    }

    #[test]
    fn positioned_boxes_paint_in_z_index_order_over_in_flow_content() {
        let frame = paint_html(
            "<div class=c><i class=hi></i><i class=lo></i><i class=back></i><b class=flow>text</b></div>",
            ".c { position: relative; width: 100px; height: 100px; } \
             i { position: absolute; width: 10px; height: 10px; } \
             .hi { z-index: 5; background-color: #ff0000; } \
             .lo { z-index: 1; background-color: #00ff00; } \
             .back { z-index: -1; background-color: #0000ff; } \
             .flow { display: block; background-color: #ffff00; }",
            200.0,
        );
        let order: Vec<_> = rects(&frame)
            .into_iter()
            .map(|(_, c)| match c {
                Color::Rgba(255, 0, 0, _) => "hi",
                Color::Rgba(0, 255, 0, _) => "lo",
                Color::Rgba(0, 0, 255, _) => "back",
                Color::Rgba(255, 255, 0, _) => "flow",
                _ => "?",
            })
            .collect();
        assert_eq!(order, vec!["back", "flow", "lo", "hi"]);
    }

    #[test]
    fn an_underline_runs_across_the_spaces_between_words() {
        let f = paint_html(
            "<p class=u>one two three</p>",
            ".u { text-decoration: underline; }",
            400.0,
        );
        let mut strokes: Vec<Rect> = rects(&f).into_iter().map(|r| r.0).collect();
        strokes.sort_by(|a, b| a.x.total_cmp(&b.x));
        // joined end to end, with no gap
        for pair in strokes.windows(2) {
            assert!(
                (pair[0].x + pair[0].width - pair[1].x).abs() < 0.01,
                "a gap between {:?} and {:?}",
                pair[0],
                pair[1]
            );
        }
        // from the start of the first word to the end of the last, and no further
        let whole = blueice_font::measure_text_width("one two three", 16.0, false, false);
        let covered = strokes.last().unwrap().x + strokes.last().unwrap().width - strokes[0].x;
        assert!((covered - whole).abs() < 0.5, "{covered} vs {whole}");
    }

    #[test]
    fn text_decoration_draws_strokes_and_propagates_from_a_block() {
        let underlined = paint_html(
            "<p class=u>hi</p>",
            ".u { text-decoration: underline; }",
            200.0,
        );
        let rs = rects(&underlined);
        assert_eq!(rs.len(), 1, "one underline stroke");
        let text_y = underlined
            .commands
            .iter()
            .find_map(|c| match c {
                PaintCommand::Text { y, .. } => Some(*y),
                _ => None,
            })
            .unwrap();
        assert!(
            rs[0].0.y > text_y + 10.0 && rs[0].0.y < text_y + 19.2,
            "below the baseline: {}",
            rs[0].0.y
        );
        assert!(rs[0].0.width > 5.0 && rs[0].0.height >= 1.0);
        let none = paint_html("<p>hi</p>", "", 200.0);
        assert!(rects(&none).is_empty());
        let through = paint_html(
            "<div class=u><p>hi</p></div>",
            ".u { text-decoration: line-through; }",
            200.0,
        );
        assert_eq!(
            rects(&through).len(),
            1,
            "a block's decoration reaches its descendants' text"
        );
        let coloured = paint_html(
            "<p class=u>hi</p>",
            ".u { text-decoration: underline #ff0000; }",
            200.0,
        );
        assert_eq!(rects(&coloured)[0].1, Color::Rgba(255, 0, 0, 255));
    }

    #[test]
    fn border_widths_accept_any_length_unit() {
        let frame = paint_html(
            "<div class=a>x</div>",
            ".a { border: 0.5em solid #000000; font-size: 20px; }",
            200.0,
        );
        let borders: Vec<_> = frame
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::BorderEdge { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        assert_eq!(borders.len(), 4);
        assert_eq!(borders[0].height, 10.0, "0.5em of 20px");
    }

    #[test]
    fn letter_spacing_places_each_character_where_layout_measured_it() {
        let frame = paint_html("<p>abc</p>", "p { letter-spacing: 5px; }", 400.0);
        let xs: Vec<f64> = frame
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Text { x, .. } => Some(*x),
                _ => None,
            })
            .collect();
        assert_eq!(xs.len(), 3, "one command per character");
        let a = blueice_font::measure_text_width("a", 16.0, false, false);
        let b = blueice_font::measure_text_width("b", 16.0, false, false);
        assert!((xs[1] - xs[0] - (a + 5.0)).abs() < 0.01);
        assert!((xs[2] - xs[1] - (b + 5.0)).abs() < 0.01);
        let plain = paint_html("<p>abc</p>", "", 400.0);
        let texts = plain
            .commands
            .iter()
            .filter(|c| matches!(c, PaintCommand::Text { .. }))
            .count();
        assert_eq!(texts, 1, "no spacing, one run");
    }

    #[test]
    fn border_radius_turns_the_background_into_a_rounded_rect() {
        let f = paint_html(
            "<div></div>",
            "div { width: 100px; height: 40px; background-color: red; border-radius: 8px 4px; }",
            320.0,
        );
        let radii = f.commands.iter().find_map(|c| match c {
            PaintCommand::RoundRect { radii, .. } => Some(*radii),
            _ => None,
        });
        assert_eq!(
            radii,
            Some([(8.0, 8.0), (4.0, 4.0), (8.0, 8.0), (4.0, 4.0)])
        );
        assert!(!f
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::Rect { .. })));
    }

    #[test]
    fn a_percentage_radius_is_relative_to_each_axis_and_overlap_scales_down() {
        let f = paint_html(
            "<div></div>",
            "div { width: 100px; height: 40px; background-color: red; border-radius: 50%; }",
            320.0,
        );
        let radii = f.commands.iter().find_map(|c| match c {
            PaintCommand::RoundRect { radii, .. } => Some(*radii),
            _ => None,
        });
        assert_eq!(radii.unwrap()[0], (50.0, 20.0));
        let f = paint_html(
            "<div></div>",
            "div { width: 100px; height: 40px; background-color: red; border-radius: 100px; }",
            320.0,
        );
        let radii = f.commands.iter().find_map(|c| match c {
            PaintCommand::RoundRect { radii, .. } => Some(*radii),
            _ => None,
        });
        assert_eq!(
            radii.unwrap()[0],
            (20.0, 20.0),
            "scaled so adjacent radii fit"
        );
    }

    #[test]
    fn a_uniform_border_on_a_rounded_box_is_one_ring() {
        let f = paint_html(
            "<div></div>",
            "div { width: 50px; height: 50px; border: 3px solid blue; border-radius: 6px; }",
            320.0,
        );
        assert!(f
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::RoundBorder { width, .. } if *width == 3.0)));
        assert!(!f
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::BorderEdge { .. })));
    }

    #[test]
    fn box_shadow_and_gradient_come_before_and_after_the_plain_background() {
        let f = paint_html(
            "<div></div>",
            "div { width: 50px; height: 50px; background-color: #ff0000; \
               background-image: linear-gradient(red, blue); box-shadow: 1px 2px 3px 4px #000; }",
            320.0,
        );
        let kinds: Vec<&str> = f
            .commands
            .iter()
            .map(|c| match c {
                PaintCommand::Shadow { .. } => "shadow",
                PaintCommand::Rect { .. } => "rect",
                PaintCommand::Gradient { .. } => "gradient",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, vec!["shadow", "rect", "gradient"]);
    }

    #[test]
    fn inset_shadows_are_not_painted_as_outer_ones() {
        let f = paint_html(
            "<div></div>",
            "div { width: 50px; height: 50px; box-shadow: inset 1px 1px 2px #000; }",
            320.0,
        );
        assert!(!f
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::Shadow { .. })));
    }

    fn solid(w: u32, h: u32) -> Arc<RasterImage> {
        Arc::new(RasterImage::new(w, h, vec![255; (w * h * 4) as usize]))
    }

    fn element_named(doc: &blueice_dom::Document, from: NodeId, tag: &str) -> Option<NodeId> {
        if matches!(doc.data(from), blueice_dom::NodeData::Element { tag_name, .. } if tag_name == tag)
        {
            return Some(from);
        }
        doc.children(from).find_map(|c| element_named(doc, c, tag))
    }

    /// Paints `html` with `image` as the content image (`<img>`) or the
    /// background image (`<div>`), returning only the image commands' rects.
    fn image_rects(html: &str, css: &str, image: Arc<RasterImage>, background: bool) -> Vec<Rect> {
        let doc = blueice_html::parse(html);
        let ua = ua_stylesheet();
        let author = blueice_css::parse(&format!("html,body,div,p {{ margin: 0; }} {css}")).rules;
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        let fragment = blueice_layout::layout(
            &doc,
            doc.root(),
            &styles,
            Constraints {
                available_width: 400.0,
                viewport_height: 720.0,
            },
        );
        let mut images = ImageMap::default();
        if background {
            let node = element_named(&doc, doc.root(), "div").unwrap();
            images.background.insert(node, image);
        } else {
            let node = element_named(&doc, doc.root(), "img").unwrap();
            images.content.insert(node, image);
        }
        paint_with_images(&fragment, &styles, &images)
            .commands
            .into_iter()
            .filter_map(|c| match c {
                PaintCommand::Image { rect, .. } => Some(rect),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_img_paints_its_image_inside_padding_and_border() {
        let r = image_rects(
            "<img width=40 height=20>",
            "img { padding: 3px; border: 2px solid red; }",
            solid(4, 2),
            false,
        );
        assert_eq!(r.len(), 1);
        assert_eq!(
            (r[0].x, r[0].y, r[0].width, r[0].height),
            (5.0, 5.0, 40.0, 20.0)
        );
    }

    #[test]
    fn object_fit_contain_letterboxes_and_cover_clips() {
        let contain = image_rects(
            "<img width=100 height=100>",
            "img { object-fit: contain; }",
            solid(40, 20),
            false,
        );
        assert_eq!(
            (contain[0].width, contain[0].height, contain[0].y),
            (100.0, 50.0, 25.0)
        );
        let cover = image_rects(
            "<img width=100 height=100>",
            "img { object-fit: cover; }",
            solid(40, 20),
            false,
        );
        assert_eq!((cover[0].width, cover[0].height), (200.0, 100.0));
    }

    #[test]
    fn a_background_image_repeats_by_default_and_not_with_no_repeat() {
        let tiled = image_rects(
            "<div></div>",
            "div { width: 50px; height: 20px; background-image: url(x.png); }",
            solid(20, 20),
            true,
        );
        assert_eq!(tiled.len(), 3, "three tiles cover 50px");
        let once = image_rects(
            "<div></div>",
            "div { width: 50px; height: 20px; background: url(x.png) no-repeat; }",
            solid(20, 20),
            true,
        );
        assert_eq!(once.len(), 1);
        assert_eq!((once[0].x, once[0].y), (0.0, 0.0));
    }

    #[test]
    fn background_size_and_position_place_the_tile() {
        let r = image_rects(
            "<div></div>",
            "div { width: 100px; height: 60px; background: url(x.png) no-repeat center / 40px 20px; }",
            solid(10, 10),
            true,
        );
        assert_eq!(
            (r[0].x, r[0].y, r[0].width, r[0].height),
            (30.0, 20.0, 40.0, 20.0)
        );
        let cover = image_rects(
            "<div></div>",
            "div { width: 100px; height: 60px; background: url(x.png) no-repeat; background-size: cover; }",
            solid(10, 10),
            true,
        );
        assert_eq!((cover[0].width, cover[0].height), (100.0, 100.0));
        let right = image_rects(
            "<div></div>",
            "div { width: 100px; height: 60px; background: url(x.png) no-repeat right bottom; }",
            solid(10, 10),
            true,
        );
        assert_eq!((right[0].x, right[0].y), (90.0, 50.0));
    }
}
