// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Block layout, per `research/layout.md` §4: a single-pass, top-down walk
//! that stacks block-level children in the block direction (collapsing their
//! vertical margins) and groups consecutive inline-level children into
//! anonymous line-box runs.
//!
//! Lengths resolve through [`crate::ctx::Style`], so `rem`, viewport units,
//! `calc()` and percentages work everywhere; `auto` side margins centre or
//! push a box; `min-`/`max-` width and height clamp; `position: relative`
//! offsets a box without moving its siblings; absolutely positioned boxes
//! are collected on the way up and placed against their containing block
//! (the nearest positioned ancestor, or the initial containing block) once
//! its size is known.

use crate::ctx::{Ctx, Display, Position, Style};
use crate::float::{self, FloatRect};
use crate::fragment::{Fragment, FragmentKind};
use crate::text::{default_line_height, StyleMap};
use blueice_css::Value;
use blueice_dom::{Document, NodeData, NodeId};
use std::collections::HashMap;

/// A margin that can collapse: the largest positive and most negative parts
/// contributing to it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Margin {
    pos: f64,
    neg: f64,
}

impl Margin {
    pub fn of(value: f64) -> Margin {
        Margin {
            pos: value.max(0.0),
            neg: value.min(0.0),
        }
    }
    pub fn join(self, other: Margin) -> Margin {
        Margin {
            pos: self.pos.max(other.pos),
            neg: self.neg.min(other.neg),
        }
    }
    pub fn value(self) -> f64 {
        self.pos + self.neg
    }
}

/// Border-box sizes imposed from outside (a flex item's resolved size, a
/// shrink-to-fit width); `None` leaves the dimension to the box's own style.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Forced {
    pub width: Option<f64>,
    pub height: Option<f64>,
}

/// What a block child needs to know about the box it sits in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Constraint {
    /// The containing block's content width: what percentages and `auto`
    /// margins resolve against.
    pub cb_width: f64,
    /// The containing block's content height when it is definite.
    pub cb_height: Option<f64>,
    /// The root element's box.
    pub root: bool,
}

/// An absolutely positioned box waiting for its containing block.
#[derive(Debug, Clone)]
pub(crate) struct PendingAbs {
    pub node: NodeId,
    /// Static position, in the coordinates of the fragment currently holding
    /// the pending box (its border-box origin).
    pub x: f64,
    pub y: f64,
}

/// What a block-level layout depends on besides the (immutable) document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct LayoutKey {
    pub(crate) node: NodeId,
    cb_width: u64,
    cb_height: Option<u64>,
    root: bool,
    forced_width: Option<u64>,
    forced_height: Option<u64>,
}

/// A laid-out block box plus what its parent needs to place it.
#[derive(Clone)]
pub(crate) struct Placed {
    pub fragment: Fragment,
    pub margin_top: Margin,
    pub margin_bottom: Margin,
    pub margin_left: f64,
    pub margin_right: f64,
    /// How far a right-to-left container pushes the box toward its right edge when the box is
    /// over-constrained: where it is drawn, not room it takes (its shrink-to-fit width is the same).
    pub shift: f64,
    pub pending_abs: Vec<PendingAbs>,
    /// No height, padding or border: its margins collapse through it.
    pub collapses_through: bool,
    /// The border-box width this box would take given unlimited room: its
    /// specified width, or its content plus padding and border (for
    /// shrink-to-fit sizing).
    pub preferred_width: f64,
    /// The farthest right edge of its in-flow content from its content-box
    /// origin.
    pub content_extent: f64,
    /// Floats that stick out of this box into its parent's formatting
    /// context, as margin boxes in this box's border-box coordinates.
    pub floats: Vec<crate::float::FloatRect>,
}

/// Whether the box establishes a new block formatting context: its margins do
/// not collapse with its children's.
fn is_bfc_root(style: &Style<'_>, display: Display, root: bool) -> bool {
    root || style.float().is_some()
        || style.is_out_of_flow()
        || style.clips_overflow()
        || style.is_flow_root()
        || !matches!(
            display,
            Display::Block | Display::ListItem | Display::Inline
        )
}

/// What an in-flow child of a block container is.
enum Item {
    Block(NodeId),
    Float(NodeId),
    Inline(NodeId),
    Abs(NodeId),
}

pub(crate) fn is_replaced_tag(tag: &str) -> bool {
    matches!(
        tag,
        "img" | "svg" | "canvas" | "video" | "iframe" | "embed" | "object"
    )
}

/// Whether an inline element has a block-level descendant reachable through
/// inline boxes alone: such an element splits its line, which this engine
/// renders by letting the element's children stand in for it.
fn has_block_descendant(ctx: &Ctx<'_>, node: NodeId) -> bool {
    ctx.children(node).into_iter().any(|child| {
        let Some(tag) = ctx.tag(child) else {
            return false;
        };
        let style = ctx.style(child);
        let display = style.display();
        if display == Display::None || style.is_out_of_flow() || style.float().is_some() {
            false
        } else if display == Display::Contents
            || (display == Display::Inline && !is_replaced_tag(tag))
        {
            has_block_descendant(ctx, child)
        } else if is_replaced_tag(tag) && display == Display::Inline {
            // A picture left inline is on the line like a letter.
            false
        } else {
            // A picture made `display: block` is a block in the inline (bbc.com's logos).
            !display.is_atomic_inline()
        }
    })
}

/// The children of `node` as layout sees them: `display: none` removed,
/// `display: contents` replaced by its own children.
fn flow_items(ctx: &Ctx<'_>, node: NodeId, out: &mut Vec<Item>) {
    for child in ctx.children(node) {
        match ctx.node(child) {
            NodeData::Text { .. } => out.push(Item::Inline(child)),
            NodeData::Document => {}
            NodeData::Element { tag_name, .. } => {
                let style = ctx.style(child);
                let display = style.display();
                if display == Display::None || display == Display::TableColumn {
                    continue;
                }
                if style.is_out_of_flow() {
                    out.push(Item::Abs(child));
                } else if display == Display::Contents {
                    flow_items(ctx, child, out);
                } else if style.float().is_some() {
                    out.push(Item::Float(child));
                } else if display == Display::Inline && !is_replaced_tag(tag_name) {
                    if has_block_descendant(ctx, child) {
                        flow_items(ctx, child, out);
                    } else {
                        out.push(Item::Inline(child));
                    }
                } else if display.is_atomic_inline()
                    || is_replaced_tag(tag_name) && display == Display::Inline
                {
                    out.push(Item::Inline(child));
                } else {
                    out.push(Item::Block(child));
                }
            }
        }
    }
}

pub(crate) struct Flow {
    pub(crate) children: Vec<Fragment>,
    /// Height of the in-flow content, including margins that did not pass
    /// through to the parent.
    pub(crate) height: f64,
    top_margin: Margin,
    bottom_margin: Margin,
    pub(crate) pending_abs: Vec<PendingAbs>,
    pub(crate) extent: f64,
    /// Nothing in flow took any height.
    empty: bool,
    /// Floats placed in this flow, as margin boxes in its content coordinates.
    floats: Vec<crate::float::FloatRect>,
}

#[allow(clippy::too_many_arguments, unused_assignments)]
pub(crate) fn layout_flow(
    ctx: &Ctx<'_>,
    node: NodeId,
    content_width: f64,
    content_height: Option<f64>,
    collapse_top: bool,
    collapse_bottom: bool,
    incoming: &[FloatRect],
) -> Flow {
    let mut items = Vec::new();
    // A picture (an SVG, a canvas, a video...) is drawn as one thing: what is inside it, such as
    // an SVG's `<desc>` or a canvas's fallback content, is not page content.
    if !ctx.tag(node).is_some_and(is_replaced_tag) {
        flow_items(ctx, node, &mut items);
    }

    let mut flow = Flow {
        children: Vec::new(),
        height: 0.0,
        top_margin: Margin::default(),
        bottom_margin: Margin::default(),
        pending_abs: Vec::new(),
        extent: 0.0,
        empty: true,
        floats: Vec::new(),
    };
    let mut cursor_y = 0.0;
    let mut pending = Margin::default();
    // Until something takes space, a first child's top margin may still pass
    // through to this box's own top margin.
    let mut top_open = true;
    let mut inline_run: Vec<NodeId> = Vec::new();
    // The top and text extent of the last line laid out, while a float that follows it may still
    // sit beside it.
    let mut last_line: Option<(f64, f64)> = None;

    let mut no_lines_yet = true;
    // Every float in force here: inherited ones, then this flow's own.
    let mut all_floats: Vec<FloatRect> = incoming.to_vec();
    macro_rules! flush_inline {
        () => {
            if !inline_run.is_empty() {
                let start = cursor_y + if top_open { 0.0 } else { pending.value() };
                let run = crate::inline::layout_run_around(
                    ctx,
                    node,
                    &inline_run,
                    content_width,
                    no_lines_yet,
                    Some(&crate::inline::FloatView {
                        floats: &all_floats,
                        top: start,
                    }),
                );
                inline_run.clear();
                flow.pending_abs
                    .extend(shift_pending(run.pending_abs, 0.0, start));
                if !run.lines.is_empty() {
                    if top_open && collapse_top {
                        flow.top_margin = flow.top_margin.join(pending);
                    } else {
                        cursor_y += pending.value();
                    }
                    pending = Margin::default();
                    top_open = false;
                    no_lines_yet = false;
                    flow.empty = false;
                    flow.extent = flow.extent.max(run.extent);
                    for mut line in run.lines {
                        line.y += cursor_y;
                        let text_right = line
                            .children
                            .iter()
                            .map(|c| c.x + c.width)
                            .fold(0.0f64, f64::max);
                        last_line = Some((line.y, text_right));
                        flow.children.push(line);
                    }
                    cursor_y += run.height;
                }
            }
        };
    }

    for item in items {
        match item {
            Item::Inline(child) => inline_run.push(child),
            Item::Abs(child) => {
                flow.pending_abs.push(PendingAbs {
                    node: child,
                    x: 0.0,
                    y: cursor_y + if top_open { 0.0 } else { pending.value() },
                });
            }
            Item::Float(child) => {
                flush_inline!();
                let beside_line = last_line.take();
                let constraint = Constraint {
                    cb_width: content_width,
                    cb_height: content_height,
                    root: false,
                };
                let style = ctx.style(child);
                let side = style.float().unwrap_or(crate::ctx::Side::Left);
                let forced_width = if style.raw("width").is_none() || style.is_auto("width") {
                    let (min, max) = crate::intrinsic::preferred_widths(ctx, child);
                    let margins = style.side("margin-left", content_width)
                        + style.side("margin-right", content_width);
                    Some(max.min(min.max((content_width - margins).max(0.0))))
                } else {
                    None
                };
                let placed = layout_block_level(
                    ctx,
                    child,
                    &constraint,
                    Forced {
                        width: forced_width,
                        height: None,
                    },
                );
                let (ml, mr) = (placed.margin_left, placed.margin_right);
                let (mt, mb) = (placed.margin_top.value(), placed.margin_bottom.value());
                let mut fragment = placed.fragment;
                let (w, h) = (ml + fragment.width + mr, mt + fragment.height + mb);
                let earliest = all_floats.iter().map(|f| f.top).fold(0.0, f64::max);
                let mut top = (cursor_y + pending.value()).max(earliest);
                // A right float after inline content that leaves it room starts at the top of
                // that content's line (CSS 2.1 9.5.1), not below it.
                if let (crate::ctx::Side::Right, Some((line_top, text_right))) = (side, beside_line)
                {
                    if text_right + w <= content_width + 0.01 {
                        top = line_top.max(earliest);
                    }
                }
                if style.clear() != crate::ctx::Clear::None {
                    top = top.max(float::clear_y(&all_floats, style.clear()));
                }
                let (fx, fy) = float::place(&all_floats, side, w, h, top, content_width);
                fragment.x = fx + ml;
                fragment.y = fy + mt;
                // A float is out of flow: its lines never give its parent a baseline.
                fragment.out_of_flow = true;
                let rect = FloatRect {
                    left: fx,
                    top: fy,
                    right: fx + w,
                    bottom: fy + h,
                    side,
                };
                all_floats.push(rect);
                flow.floats.push(rect);
                // Measuring for content width gives unlimited room: a right float then sits a
                // million pixels out, but what it asks for is its own width.
                flow.extent =
                    flow.extent
                        .max(if content_width >= crate::intrinsic::UNBOUNDED / 2.0 {
                            w
                        } else {
                            fx + w
                        });
                flow.pending_abs
                    .extend(shift_pending(placed.pending_abs, fragment.x, fragment.y));
                apply_relative(ctx, &style, &mut fragment, &constraint);
                flow.children.push(fragment);
            }
            Item::Block(child) => {
                flush_inline!();
                last_line = None;
                let constraint = Constraint {
                    cb_width: content_width,
                    cb_height: content_height,
                    root: false,
                };
                let child_style = ctx.style(child);
                let clear = child_style.clear();
                if clear != crate::ctx::Clear::None {
                    let target = float::clear_y(&all_floats, clear);
                    if target > cursor_y + pending.value() {
                        if top_open && collapse_top {
                            flow.top_margin = flow.top_margin.join(pending);
                        }
                        pending = Margin::default();
                        top_open = false;
                        no_lines_yet = false;
                        flow.empty = false;
                        cursor_y = target;
                    }
                }
                // A block that establishes its own formatting context (clipping overflow,
                // `flow-root`) does not run under a float: it takes the room beside it.
                let mut beside_left = 0.0;
                let constraint = if !all_floats.is_empty()
                    && child_style.display() == Display::Block
                    && (child_style.clips_overflow() || child_style.is_flow_root())
                    && child_style.px("width", content_width).is_none()
                {
                    let y = cursor_y
                        + if top_open {
                            0.0
                        } else {
                            pending
                                .join(Margin::of(child_style.side("margin-top", content_width)))
                                .value()
                        };
                    let (left, right) = float::free_span(&all_floats, y, y + 1.0, content_width);
                    beside_left = left;
                    Constraint {
                        cb_width: right - left,
                        ..constraint
                    }
                } else {
                    constraint
                };
                let child_floats = if !all_floats.is_empty()
                    && !is_bfc_root(&child_style, child_style.display(), false)
                {
                    let x = child_style.side("margin-left", content_width);
                    let y = cursor_y
                        + if top_open {
                            0.0
                        } else {
                            pending
                                .join(Margin::of(child_style.side("margin-top", content_width)))
                                .value()
                        };
                    float::translate(&all_floats, -x, -y)
                } else {
                    Vec::new()
                };
                *ctx.floats.borrow_mut() = child_floats;
                let mut placed = layout_child_block(ctx, child, &constraint);
                ctx.floats.borrow_mut().clear();
                let mut child_escaped = std::mem::take(&mut placed.floats);
                if placed.collapses_through {
                    pending = pending.join(placed.margin_top).join(placed.margin_bottom);
                    let mut fragment = placed.fragment;
                    fragment.x = placed.margin_left + placed.shift;
                    fragment.y = cursor_y + if top_open { 0.0 } else { pending.value() };
                    apply_relative(ctx, &child_style, &mut fragment, &constraint);
                    child_escaped = float::translate(&child_escaped, fragment.x, fragment.y);
                    all_floats.extend(child_escaped.iter().copied());
                    flow.floats.append(&mut child_escaped);
                    flow.pending_abs.extend(shift_pending(
                        placed.pending_abs,
                        fragment.x,
                        fragment.y,
                    ));
                    flow.children.push(fragment);
                    continue;
                }
                if top_open && collapse_top {
                    flow.top_margin = flow.top_margin.join(pending).join(placed.margin_top);
                } else {
                    cursor_y += pending.join(placed.margin_top).value();
                }
                top_open = false;
                no_lines_yet = false;
                flow.empty = false;
                let mut fragment = std::mem::replace(&mut placed.fragment, Fragment::empty_block());
                fragment.x = placed.margin_left + placed.shift + beside_left;
                fragment.y = cursor_y;
                flow.extent = flow
                    .extent
                    .max(placed.margin_left + placed.preferred_width + placed.margin_right);
                cursor_y += fragment.height;
                pending = placed.margin_bottom;
                apply_relative(ctx, &child_style, &mut fragment, &constraint);
                child_escaped = float::translate(&child_escaped, fragment.x, fragment.y);
                all_floats.extend(child_escaped.iter().copied());
                flow.floats.append(&mut child_escaped);
                flow.pending_abs
                    .extend(shift_pending(placed.pending_abs, fragment.x, fragment.y));
                flow.children.push(fragment);
            }
        }
    }
    flush_inline!();

    // Measuring for content width: a line and the floats beside it ask for room side by side,
    // so a line's text counts together with the floats that share its height.
    if content_width >= crate::intrinsic::UNBOUNDED / 2.0 && !flow.floats.is_empty() {
        for line in flow
            .children
            .iter()
            .filter(|c| matches!(c.kind, FragmentKind::Line))
        {
            let text = line
                .children
                .iter()
                .map(|c| c.x + c.width)
                .fold(0.0f64, f64::max);
            let beside: f64 = flow
                .floats
                .iter()
                .filter(|f| f.top < line.y + line.height && f.bottom > line.y)
                .map(|f| f.right - f.left)
                .sum();
            flow.extent = flow.extent.max(text + beside);
        }
    }

    if collapse_bottom && !top_open {
        flow.bottom_margin = pending;
    } else if top_open && collapse_top && collapse_bottom {
        // Nothing but collapsed-through margins: they all pass through.
        flow.top_margin = flow.top_margin.join(pending);
    } else {
        cursor_y += pending.value();
    }
    flow.height = cursor_y;
    flow
}

/// The marker of a `list-item`: its text, placed outside the box in the
/// padding area of the list, level with the first line.
fn list_marker(
    ctx: &Ctx<'_>,
    node: NodeId,
    style: &Style<'_>,
    children: &[Fragment],
    content_width: f64,
) -> Option<Fragment> {
    let kind = style.keyword("list-style-type").unwrap_or("disc");
    let text = match kind {
        "none" => return None,
        "disc" => "\u{2022}".to_string(),
        "circle" => "\u{25e6}".to_string(),
        "square" => "\u{25aa}".to_string(),
        other => {
            let ordinal = list_ordinal(ctx, node);
            let label = match other {
                "lower-alpha" | "lower-latin" => alpha(ordinal, b'a'),
                "upper-alpha" | "upper-latin" => alpha(ordinal, b'A'),
                "lower-roman" => roman(ordinal).to_lowercase(),
                "upper-roman" => roman(ordinal),
                "decimal-leading-zero" => format!("{ordinal:02}"),
                _ => ordinal.to_string(),
            };
            format!("{label}.")
        }
    };
    let font_size = style.font_size();
    let bold = style.text_bold();
    let italic = style.style.is_some_and(|s| s.is_italic());
    let rtl = style.is_rtl();
    // In a right-to-left list the marker hangs off the right edge, and "1." reads ".1".
    let text = if rtl {
        crate::bidi::visual_text(&text, true)
    } else {
        text
    };
    let width =
        blueice_font::measure_text_width_in(&text, font_size, bold, italic, style.web_face());
    // Level with the first text on the first line.
    fn first_text(children: &[Fragment], y: f64) -> Option<(f64, f64)> {
        for child in children {
            if matches!(child.kind, FragmentKind::Text(_)) {
                return Some((y + child.y, child.height));
            }
            if matches!(child.kind, FragmentKind::Line | FragmentKind::Block) {
                if let Some(found) = first_text(&child.children, y + child.y) {
                    return Some(found);
                }
            }
        }
        None
    }
    let (y, height) = first_text(children, 0.0).unwrap_or((0.0, default_line_height(font_size)));
    Some(Fragment {
        node: None,
        style_node: Some(node),
        kind: FragmentKind::Text(text),
        x: if rtl {
            content_width + font_size * 0.4
        } else {
            -(width + font_size * 0.4)
        },
        y,
        width,
        height,
        ..Fragment::empty_block()
    })
}

/// The 1-based position of a list item among its list's items, counting from
/// the list's `start` (and downward for `reversed`).
fn list_ordinal(ctx: &Ctx<'_>, node: NodeId) -> i64 {
    let Some(parent) = ctx.doc.parent(node) else {
        return 1;
    };
    let items: Vec<NodeId> = ctx
        .doc
        .children(parent)
        .filter(|&c| {
            matches!(ctx.doc.data(c), NodeData::Element { .. })
                && ctx.style(c).display() == Display::ListItem
        })
        .collect();
    let index = items.iter().position(|&i| i == node).unwrap_or(0) as i64;
    let reversed = ctx.attr(parent, "reversed").is_some();
    let start = ctx
        .attr(parent, "start")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(if reversed { items.len() as i64 } else { 1 });
    let value = ctx
        .attr(node, "value")
        .and_then(|v| v.trim().parse::<i64>().ok());
    match value {
        Some(v) => v,
        None if reversed => start - index,
        None => start + index,
    }
}

fn alpha(n: i64, base: u8) -> String {
    if n < 1 {
        return n.to_string();
    }
    let mut n = n;
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(base + (n % 26) as u8);
        n /= 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn roman(n: i64) -> String {
    if !(1..4000).contains(&n) {
        return n.to_string();
    }
    let mut n = n;
    let mut out = String::new();
    for (value, text) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= value {
            out.push_str(text);
            n -= value;
        }
    }
    out
}

/// Gives generated-content fragments `node: None` and their style's id in
/// `style_node`, so nothing downstream looks a node up that the DOM lacks.
pub(crate) fn detach_generated(fragment: &mut Fragment) {
    if fragment.node.is_some_and(blueice_css::is_pseudo_node) {
        fragment.style_node = fragment.node.take();
    }
    for child in &mut fragment.children {
        detach_generated(child);
    }
}

fn shift_pending(pending: Vec<PendingAbs>, dx: f64, dy: f64) -> Vec<PendingAbs> {
    pending
        .into_iter()
        .map(|p| PendingAbs {
            node: p.node,
            x: p.x + dx,
            y: p.y + dy,
        })
        .collect()
}

/// Lays out one block-level child according to its `display`.
pub(crate) fn layout_child_block(ctx: &Ctx<'_>, node: NodeId, c: &Constraint) -> Placed {
    layout_block_level(ctx, node, c, Forced::default())
}

/// The offsets `position: relative` applies, in pixels.
fn relative_offset(style: &Style<'_>, c: &Constraint) -> (f64, f64) {
    let horizontal_base = c.cb_width;
    let vertical_base = c.cb_height.unwrap_or(f64::NAN);
    let left = style.px("left", horizontal_base);
    let right = style.px("right", horizontal_base);
    let top = style.px("top", vertical_base);
    let bottom = style.px("bottom", vertical_base);
    (
        left.or(right.map(|r| -r)).unwrap_or(0.0),
        top.or(bottom.map(|b| -b)).unwrap_or(0.0),
    )
}

/// Moves a `position: relative` box by its offsets; siblings do not move.
fn apply_relative(ctx: &Ctx<'_>, style: &Style<'_>, fragment: &mut Fragment, c: &Constraint) {
    let _ = ctx;
    if style.position() == Position::Relative {
        let (dx, dy) = relative_offset(style, c);
        fragment.x += dx;
        fragment.y += dy;
    }
}

/// The `Fragment` flags every laid-out element box carries.
fn mark(style: &Style<'_>, fragment: &mut Fragment) {
    let position = style.position();
    fragment.positioned = position != Position::Static;
    fragment.fixed = position == Position::Fixed;
    fragment.z_index = if fragment.positioned {
        style.z_index()
    } else {
        None
    };
    fragment.clips = style.clips_overflow();
    fragment.hidden = !style.is_visible();
    (fragment.translate, fragment.transform) = crate::transform::resolve(style);
}

/// Lays out `node` as a block-level box inside the containing block `c`.
/// `forced_width` is a border-box width imposed from outside (a stretched
/// flex item); otherwise the width comes from `width`/`auto`.
pub(crate) fn layout_block_level(
    ctx: &Ctx<'_>,
    node: NodeId,
    c: &Constraint,
    forced: Forced,
) -> Placed {
    // A horizontal box in a vertical one is laid out in the page's own frame and turned in.
    if ctx.writing.get().is_vertical() && ctx.style(node).writing_mode() != ctx.writing.get() {
        return crate::vertical::layout_orthogonal(ctx, node, c, forced);
    }
    let incoming = std::mem::take(&mut *ctx.floats.borrow_mut());
    let key = LayoutKey {
        node,
        cb_width: c.cb_width.to_bits(),
        cb_height: c.cb_height.map(f64::to_bits),
        root: c.root,
        forced_width: forced.width.map(f64::to_bits),
        forced_height: forced.height.map(f64::to_bits),
    };
    if incoming.is_empty() {
        if let Some(hit) = ctx.layouts.borrow().get(&key) {
            return hit.clone();
        }
    }
    let placed = layout_block_level_uncached(ctx, node, c, forced, &incoming);
    if incoming.is_empty() {
        ctx.layouts.borrow_mut().insert(key, placed.clone());
    }
    placed
}

fn layout_block_level_uncached(
    ctx: &Ctx<'_>,
    node: NodeId,
    c: &Constraint,
    forced: Forced,
    incoming: &[FloatRect],
) -> Placed {
    let style = ctx.style(node);
    let display = style.display();
    let cbw = c.cb_width;
    let padding = style.padding(cbw);
    let border = style.border(cbw);
    let pb_h = padding.horizontal() + border.horizontal();
    let pb_v = padding.vertical() + border.vertical();
    // A picture whose width is given but whose height is `auto` (an absolutely positioned `svg`
    // with `width: 20%`) takes the height its aspect ratio leaves it.
    let mut forced = forced;
    if forced.width.is_some()
        && forced.height.is_none()
        && ctx.tag(node).is_some_and(is_replaced_tag)
        && !blueice_css::is_pseudo_node(node)
    {
        if let Some((_, h)) = crate::inline::replaced_size(ctx, node, &style, cbw, c.cb_height) {
            forced.height = Some(h + pb_v);
        }
    }
    // A picture laid out as a block (`img { display: block }` is every CSS reset's rule) is as
    // big as the picture says, not as wide as its container: the size it would have as an
    // inline box becomes the size forced on this one.
    if forced.width.is_none()
        && ctx.tag(node).is_some_and(is_replaced_tag)
        && !blueice_css::is_pseudo_node(node)
    {
        if let Some((w, h)) = crate::inline::replaced_size(ctx, node, &style, cbw, c.cb_height) {
            let sized = Forced {
                width: Some(w + pb_h),
                height: forced.height.or(Some(h + pb_v)),
            };
            let mut placed = layout_block_level_uncached(ctx, node, c, sized, incoming);
            // The forced width skipped the auto side margins below: a block-level picture
            // with `margin: 0 auto` is centred, with one auto margin it is pushed to the other side.
            let (auto_left, auto_right) =
                (style.is_auto("margin-left"), style.is_auto("margin-right"));
            if auto_left || auto_right {
                let fixed_left = if auto_left {
                    0.0
                } else {
                    style.side("margin-left", cbw)
                };
                let fixed_right = if auto_right {
                    0.0
                } else {
                    style.side("margin-right", cbw)
                };
                // While measuring for content width the room is a stand-in for unlimited.
                let free = if cbw >= crate::intrinsic::UNBOUNDED / 2.0 {
                    0.0
                } else {
                    (cbw - placed.fragment.width - fixed_left - fixed_right).max(0.0)
                };
                placed.margin_left = fixed_left;
                placed.margin_right = fixed_right;
                match (auto_left, auto_right) {
                    (true, true) => {
                        placed.margin_left += free / 2.0;
                        placed.margin_right += free - free / 2.0;
                    }
                    (true, false) => placed.margin_left += free,
                    _ => placed.margin_right += free,
                }
            }
            return placed;
        }
    }
    let border_box = style.is_border_box();
    let to_content_w = |v: f64| {
        if border_box {
            (v - pb_h).max(0.0)
        } else {
            v.max(0.0)
        }
    };
    let to_content_h = |v: f64| {
        if border_box {
            (v - pb_v).max(0.0)
        } else {
            v.max(0.0)
        }
    };

    // ---- horizontal: width and side margins ----
    // `<center>` (`text-align: -webkit-center`) also centers the tables and shrink-wrapped
    // blocks inside it, as long as the box's own side margins have not been set.
    let webkit_centered = matches!(display, Display::Table)
        && !blueice_css::is_pseudo_node(node)
        && ctx
            .doc
            .parent(node)
            .and_then(|parent| ctx.style(parent).style.and_then(|s| s.text_align.clone()))
            .is_some_and(|align| matches!(align.as_str(), "-webkit-center" | "-moz-center"))
        && style.side("margin-left", cbw) == 0.0
        && style.side("margin-right", cbw) == 0.0;
    let mut end_shift = 0.0;
    let container_is_rtl = !blueice_css::is_pseudo_node(node)
        && ctx
            .doc
            .parent(node)
            .is_some_and(|parent| ctx.style(parent).is_rtl());
    let auto_left = style.is_auto("margin-left") || webkit_centered;
    let auto_right = style.is_auto("margin-right") || webkit_centered;
    let mut margin_left = if auto_left {
        0.0
    } else {
        style.side("margin-left", cbw)
    };
    let mut margin_right = if auto_right {
        0.0
    } else {
        style.side("margin-right", cbw)
    };
    let min_width = style.px("min-width", cbw).map(to_content_w).unwrap_or(0.0);
    // Measuring max-content (a forced width of "unbounded") reads what the content asks for;
    // the box's own `max-width` caps the result afterwards, in its caller. Clamping here would
    // lay the content out at the cap and make a stretching grid or flex child as wide as it.
    let measuring = forced.width.is_some_and(|w| w >= 1.0e5);
    let max_width = style
        .px("max-width", cbw)
        .map(to_content_w)
        .filter(|_| !measuring);
    let clamp_width = |w: f64| {
        let w = max_width.map_or(w, |m| w.min(m));
        w.max(min_width)
    };
    let mut specified_width = match forced.width {
        Some(w) => Some((w - pb_h).max(0.0)),
        None => style.px("width", cbw).map(to_content_w),
    };
    if specified_width.is_none() {
        specified_width = crate::intrinsic::drop_down_width(ctx, node, &style)
            .or_else(|| crate::intrinsic::text_field_width(ctx, node, &style));
    }
    // `width: max-content | min-content | fit-content` size the box by its content.
    if specified_width.is_none() {
        let keyword = style
            .keyword("width")
            .map(|k| k.trim_start_matches("-webkit-").trim_start_matches("-moz-"));
        if let Some(kind @ ("max-content" | "min-content" | "fit-content" | "fit-available")) =
            keyword
        {
            let (min, max) = crate::intrinsic::preferred_widths(ctx, node);
            let room = (cbw - margin_left - margin_right).max(0.0);
            let border_box = match kind {
                "max-content" => max,
                "min-content" => min,
                _ => max.min(room.max(min)),
            };
            specified_width = Some((border_box - pb_h).max(0.0));
        }
    }
    // A `<button>` with `width: auto` is as wide as its content whatever its display: one made
    // `display: block`, `flex` or `grid` does not stretch to its container.
    if specified_width.is_none()
        && ctx.tag(node) == Some("button")
        && !blueice_css::is_pseudo_node(node)
        && matches!(
            style.display(),
            Display::Block | Display::Flex | Display::Grid
        )
    {
        let (min, max) = crate::intrinsic::preferred_widths(ctx, node);
        let room = (cbw - margin_left - margin_right).max(0.0);
        specified_width = Some((max.min(room.max(min)) - pb_h).max(0.0));
    }
    let (mut content_width, width_determined) = match specified_width {
        Some(w) => (clamp_width(w), true),
        None => {
            let available = (cbw - margin_left - margin_right - pb_h).max(0.0);
            let clamped = clamp_width(available);
            (clamped, clamped != available)
        }
    };
    if width_determined && forced.width.is_none() {
        let free = cbw - content_width - pb_h - margin_left - margin_right;
        match (auto_left, auto_right) {
            (true, true) => {
                margin_left = (free / 2.0).max(0.0);
                margin_right = free.max(0.0) - margin_left;
            }
            (true, false) => margin_left = free.max(0.0),
            (false, true) => margin_right = free.max(0.0),
            // Over-constrained: the end side gives way, which is the left of a right-to-left
            // container.
            (false, false) if container_is_rtl => end_shift = free,
            (false, false) => {}
        }
    }
    let margin_top = style.side("margin-top", cbw);
    let margin_bottom = style.side("margin-bottom", cbw);

    // ---- vertical: height ----
    let height_base = c.cb_height.unwrap_or(f64::NAN);
    let specified_height = match forced.height {
        Some(h) => Some((h - pb_v).max(0.0)),
        None => style.px("height", height_base).map(to_content_h),
    };
    let min_height = style
        .px("min-height", height_base)
        .map(to_content_h)
        .unwrap_or(0.0);
    // `aspect-ratio` on a box whose height is auto: its content-box height is at least the ratio's
    // (content never shrinks below itself, as `min-height: auto` has it). A picture is sized
    // above, where its own ratio is known.
    let min_height = match style.aspect_ratio() {
        Some((ratio, _))
            if specified_height.is_none()
                && !ctx.tag(node).is_some_and(is_replaced_tag)
                && !blueice_css::is_pseudo_node(node) =>
        {
            let box_width = content_width + if style.is_border_box() { pb_h } else { 0.0 };
            let box_height = box_width / ratio;
            min_height.max(if style.is_border_box() {
                (box_height - pb_v).max(0.0)
            } else {
                box_height
            })
        }
        _ => min_height,
    };
    let max_height = style.px("max-height", height_base).map(to_content_h);
    let clamp_height = |h: f64| {
        let h = max_height.map_or(h, |m| h.min(m));
        h.max(min_height)
    };
    let child_cb_height = specified_height.map(clamp_height);

    // A flex or grid item is a formatting root of its own.
    // A `display: contents` parent has no box: its children are the container's items.
    let is_item = !blueice_css::is_pseudo_node(node) && {
        let mut parent = ctx.parent(node);
        while let Some(p) = parent.filter(|p| ctx.style(*p).display() == Display::Contents) {
            parent = ctx.parent(p);
        }
        parent.is_some_and(|p| {
            matches!(
                ctx.style(p).display(),
                Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
            )
        })
    };
    let bfc = is_item || is_bfc_root(&style, display, c.root);
    let collapse_top = !bfc && padding.top == 0.0 && border.top == 0.0;
    let collapse_bottom = !bfc
        && padding.bottom == 0.0
        && border.bottom == 0.0
        && specified_height.is_none()
        && min_height == 0.0;

    let mut escaped_floats: Vec<FloatRect> = Vec::new();
    let mut flow_floats_height = 0.0f64;
    let generated = blueice_css::is_pseudo_node(node);
    let native = if generated {
        None
    } else {
        crate::native_text::control_text(ctx.doc, node)
    };
    let mut form = if generated {
        None
    } else {
        crate::native_text::form_control(ctx.doc, node)
    };
    let is_native = native.is_some() || form.is_some();

    let (
        mut children,
        mut content_flow_height,
        top_pass,
        bottom_pass,
        mut pending_abs,
        extent,
        empty,
    );
    if is_native {
        children = Vec::new();
        content_flow_height = 0.0;
        top_pass = Margin::default();
        bottom_pass = Margin::default();
        pending_abs = Vec::new();
        // A push button's content is its caption; everything else native is sized by its style.
        extent = match &form {
            Some(crate::NativeForm::Button(label)) => {
                let style = ctx.style(node);
                blueice_font::measure_text_width_in(
                    label,
                    style.font_size(),
                    style.text_bold(),
                    style.style.is_some_and(|s| s.is_italic()),
                    style.web_face(),
                )
            }
            _ => 0.0,
        };
        empty = false;
    } else if style.writing_mode().is_vertical() && !ctx.writing.get().is_vertical() {
        // A vertical box: its lines run down the page, so its content is laid out turned a
        // quarter and turned back (see `vertical`). Its own box stays in the page's frame.
        let flow = crate::vertical::layout_vertical_flow(
            ctx,
            node,
            style.writing_mode(),
            content_width,
            child_cb_height,
            (ctx.viewport_height - pb_v).max(1.0),
        );
        children = flow.children;
        content_flow_height = flow.height;
        top_pass = Margin::default();
        bottom_pass = Margin::default();
        pending_abs = flow.pending_abs;
        extent = content_width;
        empty = false;
    } else if matches!(display, Display::Table | Display::InlineTable) {
        let table = crate::table::layout_table(
            ctx,
            node,
            &crate::table::TableInput {
                available: content_width,
                specified: forced
                    .width
                    .is_none()
                    .then_some(specified_width)
                    .flatten()
                    .map(clamp_width),
                forced: forced.width.map(|w| (w - pb_h).max(0.0)),
                definite_height: child_cb_height,
            },
        );
        content_width = table.width;
        if forced.width.is_none() && (auto_left || auto_right) {
            // A specified width already shared its free room out above; start from the fixed
            // margins again, since the table's own width (min-content wins) may differ.
            if auto_left {
                margin_left = 0.0;
            }
            if auto_right {
                margin_right = 0.0;
            }
            let free = (cbw - content_width - pb_h - margin_left - margin_right).max(0.0);
            match (auto_left, auto_right) {
                (true, true) => {
                    margin_left = free / 2.0;
                    margin_right = free - margin_left;
                }
                (true, false) => margin_left = free,
                (false, true) => margin_right = free,
                (false, false) => {}
            }
        }
        children = table.children;
        content_flow_height = table.height;
        top_pass = Margin::default();
        bottom_pass = Margin::default();
        pending_abs = table.pending_abs;
        extent = table.width;
        empty = false;
    } else if matches!(
        display,
        Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
    ) {
        let input = crate::flex::FlexInput {
            content_width,
            definite_height: child_cb_height,
            min_height,
            max_height,
        };
        let flex = if matches!(display, Display::Grid | Display::InlineGrid) {
            crate::grid::layout_grid(ctx, node, &input)
        } else {
            crate::flex::layout_flex(ctx, node, &input)
        };
        children = flex.children;
        content_flow_height = flex.height;
        top_pass = Margin::default();
        bottom_pass = Margin::default();
        pending_abs = flex.pending_abs;
        extent = flex.extent;
        empty = false;
    } else {
        let flow = layout_flow(
            ctx,
            node,
            content_width,
            child_cb_height,
            collapse_top,
            collapse_bottom,
            &if bfc {
                Vec::new()
            } else {
                float::translate(
                    incoming,
                    -(border.left + padding.left),
                    -(border.top + padding.top),
                )
            },
        );
        let float_bottom = flow.floats.iter().map(|f| f.bottom).fold(0.0, f64::max);
        if bfc {
            // A formatting-context root contains its floats.
            flow_floats_height = float_bottom;
        } else {
            escaped_floats = float::translate(
                &flow.floats,
                border.left + padding.left,
                border.top + padding.top,
            );
        }
        children = flow.children;
        content_flow_height = flow.height.max(flow_floats_height);
        top_pass = flow.top_margin;
        bottom_pass = flow.bottom_margin;
        pending_abs = flow.pending_abs;
        extent = flow.extent;
        empty = flow.empty;
    }

    if display == Display::ListItem && !is_native && !generated {
        if let Some(marker) = list_marker(ctx, node, &style, &children, content_width) {
            children.insert(0, marker);
        }
    }

    let font_size = style.font_size();
    // One row of a drop-down or list box: the control's `line-height`, else its font's normal.
    let control_row = style
        .style
        .and_then(|s| s.line_height.as_ref())
        .and_then(|line_height| line_height_for(&style, line_height))
        .or_else(|| blueice_font::normal_line_height_in(font_size, style.web_face()))
        .unwrap_or_else(|| default_line_height(font_size).max(20.0));
    if let Some(crate::NativeForm::SelectList {
        options,
        first,
        row_height,
        ..
    }) = &mut form
    {
        *row_height = control_row;
        *first = options
            .iter()
            .position(|option| option.selected)
            .unwrap_or(0)
            .saturating_sub(crate::select_display_size(ctx.doc, node).min(1000) as usize - 1);
        content_flow_height =
            *row_height * crate::select_display_size(ctx.doc, node).min(1000) as f64;
    } else if matches!(form, Some(crate::NativeForm::Select(_))) {
        content_flow_height = control_row;
    }
    let option_placeholder = |node: NodeId| Fragment {
        node: Some(node),
        ..Fragment::empty_block()
    };
    if let Some(crate::NativeForm::SelectList { options, .. }) = &form {
        children.extend(options.iter().map(|option| option_placeholder(option.node)));
    } else if matches!(form, Some(crate::NativeForm::Select(_))) {
        children.extend(
            crate::select_options(ctx.doc, node)
                .iter()
                .map(|option| option_placeholder(option.node)),
        );
    }
    if let Some(value) = native {
        let line_height = style
            .style
            .and_then(|s| s.line_height.as_ref())
            .and_then(|line_height| line_height_for(&style, line_height))
            .or_else(|| blueice_font::normal_line_height_in(font_size, style.web_face()))
            .unwrap_or_else(|| default_line_height(font_size));
        let control_font = crate::native_text::ControlFont {
            size: font_size,
            line_height,
            bold: style.text_bold(),
            italic: style.style.is_some_and(|s| s.is_italic()),
            face: style.web_face(),
        };
        let lines = crate::native_text::lines(&value, node, content_width, control_font);
        content_flow_height += lines.len() as f64 * line_height;
        children.extend(lines);
        // The hint of an empty control sits where its text would, and takes no room of its own.
        children.extend(crate::native_text::placeholder_lines(
            &value,
            node,
            content_width,
            control_font,
        ));
    }

    // ---- final box ----
    // Size containment (`container-type: size`): the box's height is its own, not its content's.
    let size_contained = style.keyword("container-type") == Some("size");
    let intrinsic_height = if size_contained {
        0.0
    } else {
        content_flow_height
    };
    let content_height = clamp_height(specified_height.unwrap_or(intrinsic_height));
    let origin_x = border.left + padding.left;
    let origin_y = border.top + padding.top;
    // WebKit centres a button's content in the room a fixed height leaves it. (A flex or grid
    // button lays its own items out, so only a plain block-flow button needs this.)
    let button_centering = if ctx.tag(node) == Some("button")
        && specified_height.is_some()
        && !is_native
        && !matches!(
            display,
            Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
        ) {
        ((content_height - intrinsic_height) / 2.0).max(0.0)
    } else {
        0.0
    };
    let origin_y = origin_y + button_centering;
    for f in &mut children {
        f.x += origin_x;
        f.y += origin_y;
    }
    for p in &mut pending_abs {
        p.x += origin_x;
        p.y += origin_y;
    }

    let collapses_through = !bfc
        && !is_native
        && empty
        && specified_height.is_none()
        && min_height == 0.0
        && padding.vertical() == 0.0
        && border.vertical() == 0.0
        // Children that are themselves empty boxes (they collapsed through) do not count.
        && children.iter().all(|c| c.height == 0.0 && c.children.is_empty())
        && content_flow_height == 0.0;
    let mut fragment = Fragment {
        node: Some(node),
        kind: if is_native {
            FragmentKind::NativeControl {
                content_x: origin_x,
                content_y: origin_y,
                content_width,
                content_height,
                form,
            }
        } else {
            FragmentKind::Block
        },
        x: 0.0,
        y: 0.0,
        width: content_width + pb_h,
        height: content_height + pb_v,
        children,
        ..Fragment::empty_block()
    };
    mark(&style, &mut fragment);
    crate::update_select_option_bounds(&mut fragment);

    // Absolutely positioned descendants whose containing block is this box.
    let is_container = style.position() != Position::Static || c.root;
    let mut escaping = Vec::new();
    if is_container {
        let (container_x, container_y, container_w, container_h) = if c.root {
            (
                0.0,
                0.0,
                ctx.viewport_width.max(fragment.width),
                ctx.viewport_height.max(fragment.height),
            )
        } else {
            (
                border.left,
                border.top,
                content_width + padding.horizontal(),
                content_height + padding.vertical(),
            )
        };
        let mut placed_abs = Vec::new();
        let before = blueice_css::pseudo_node_id(node, blueice_css::PseudoElement::Before);
        for pending in std::mem::take(&mut pending_abs) {
            let fixed = ctx.style(pending.node).position() == Position::Fixed;
            if fixed && !c.root {
                escaping.push(pending);
            } else {
                let (vx, vy, vw, vh) = if fixed {
                    (0.0, 0.0, ctx.viewport_width, ctx.viewport_height)
                } else {
                    (container_x, container_y, container_w, container_h)
                };
                let (placed, inside_fixed) = layout_abs(ctx, &pending, (vx, vy, vw, vh));
                if pending.node == before {
                    // The generated first child keeps its order among siblings at the same z-index.
                    fragment.children.insert(0, placed);
                } else {
                    placed_abs.push(placed);
                }
                // Fixed boxes inside this absolutely positioned one belong to the viewport.
                // Below the root they keep climbing; at the root they are placed against it.
                for inner in inside_fixed {
                    if c.root {
                        placed_abs.push(
                            layout_abs(
                                ctx,
                                &inner,
                                (0.0, 0.0, ctx.viewport_width, ctx.viewport_height),
                            )
                            .0,
                        );
                    } else {
                        escaping.push(inner);
                    }
                }
            }
        }
        fragment.children.extend(placed_abs);
    } else {
        escaping = pending_abs;
    }

    let pass_top = if collapse_top {
        Margin::of(margin_top).join(top_pass)
    } else {
        Margin::of(margin_top)
    };
    let pass_bottom = if collapse_bottom {
        Margin::of(margin_bottom).join(bottom_pass)
    } else {
        Margin::of(margin_bottom)
    };
    let preferred_width = if specified_width.is_some() {
        content_width + pb_h
    } else {
        extent.max(0.0) + pb_h
    };
    Placed {
        fragment,
        margin_top: pass_top,
        margin_bottom: pass_bottom,
        margin_left,
        margin_right,
        shift: end_shift,
        pending_abs: escaping,
        collapses_through,
        preferred_width,
        content_extent: extent,
        floats: escaped_floats,
    }
}

/// An absolutely positioned box placed against `cb` (x, y, width, height in
/// the coordinates of the fragment that contains it).
fn layout_abs(
    ctx: &Ctx<'_>,
    pending: &PendingAbs,
    cb: (f64, f64, f64, f64),
) -> (Fragment, Vec<PendingAbs>) {
    let (cb_x, cb_y, cb_w, cb_h) = cb;
    let style = ctx.style(pending.node);
    let padding = style.padding(cb_w);
    let border = style.border(cb_w);
    let pb_h = padding.horizontal() + border.horizontal();
    let pb_v = padding.vertical() + border.vertical();
    let border_box = style.is_border_box();
    let to_w = |v: f64| {
        if border_box {
            (v - pb_h).max(0.0)
        } else {
            v.max(0.0)
        }
    };
    let to_h = |v: f64| {
        if border_box {
            (v - pb_v).max(0.0)
        } else {
            v.max(0.0)
        }
    };

    let left = style.px("left", cb_w);
    let right = style.px("right", cb_w);
    let top = style.px("top", cb_h);
    let bottom = style.px("bottom", cb_h);
    let auto_ml = style.is_auto("margin-left");
    let auto_mr = style.is_auto("margin-right");
    let mut ml = if auto_ml {
        0.0
    } else {
        style.side("margin-left", cb_w)
    };
    let mut mr = if auto_mr {
        0.0
    } else {
        style.side("margin-right", cb_w)
    };
    let mt = style.side("margin-top", cb_w);
    let mb = style.side("margin-bottom", cb_w);

    let min_w = style.px("min-width", cb_w).map(to_w).unwrap_or(0.0);
    let max_w = style.px("max-width", cb_w).map(to_w);
    let clamp_w = |w: f64| max_w.map_or(w, |m| w.min(m)).max(min_w);
    let specified_w = style.px("width", cb_w).map(to_w);
    let content_width = match (specified_w, left, right) {
        (Some(w), _, _) => clamp_w(w),
        // `width: max-content | min-content` is the content's own size, not what is left of the
        // containing block.
        (None, _, _) if matches!(style.keyword("width"), Some("max-content" | "min-content")) => {
            let (min_content, max_content) = crate::intrinsic::preferred_widths(ctx, pending.node);
            let wanted = if style.keyword("width") == Some("min-content") {
                min_content
            } else {
                max_content
            };
            clamp_w((wanted - pb_h).max(0.0))
        }
        (None, Some(l), Some(r)) => clamp_w((cb_w - l - r - ml - mr - pb_h).max(0.0)),
        _ => {
            // Shrink-to-fit: the preferred width, but no wider than what is
            // left of the containing block.
            let available =
                (cb_w - left.unwrap_or(0.0) - right.unwrap_or(0.0) - ml - mr - pb_h).max(0.0);
            let (min_content, max_content) = crate::intrinsic::preferred_widths(ctx, pending.node);
            clamp_w(max_content.min(available.max(min_content)) - pb_h).max(0.0)
        }
    };
    if let (true, Some(l), Some(r)) = (specified_w.is_some(), left, right) {
        let free = cb_w - l - r - content_width - pb_h - ml - mr;
        match (auto_ml, auto_mr) {
            (true, true) => {
                ml = (free / 2.0).max(0.0);
                mr = free.max(0.0) - ml;
            }
            (true, false) => ml = free.max(0.0),
            (false, true) => mr = free.max(0.0),
            _ => {}
        }
    }

    let specified_h = style.px("height", cb_h).map(to_h);
    let min_h = style.px("min-height", cb_h).map(to_h).unwrap_or(0.0);
    let max_h = style.px("max-height", cb_h).map(to_h);
    let clamp_h = |h: f64| max_h.map_or(h, |m| h.min(m)).max(min_h);
    let stretched_h = match (specified_h, top, bottom) {
        (None, Some(t), Some(b)) => Some(to_h((cb_h - t - b - mt - mb).max(0.0)).max(0.0)),
        _ => None,
    };
    let forced_height = specified_h.or(stretched_h);

    let constraint = Constraint {
        cb_width: cb_w,
        cb_height: Some(cb_h),
        root: false,
    };
    // Laid out as a block of the computed width; `Display` is blockified.
    let mut placed = layout_block_level(
        ctx,
        pending.node,
        &constraint,
        Forced {
            width: Some(content_width + pb_h),
            // Pinned by both vertical edges: the height is known before the content is laid
            // out, so a child's percentage height has something to be a percentage of.
            height: stretched_h.map(|h| clamp_h(h) + pb_v),
        },
    );
    let mut fragment = std::mem::replace(&mut placed.fragment, Fragment::empty_block());
    if let Some(h) = forced_height {
        fragment.height = clamp_h(h) + pb_v;
    } else {
        fragment.height = clamp_h((fragment.height - pb_v).max(0.0)) + pb_v;
    }
    let width = fragment.width;
    let height = fragment.height;
    fragment.x = match (left, right) {
        (Some(l), _) => cb_x + l + ml,
        (None, Some(r)) => cb_x + cb_w - r - mr - width,
        (None, None) => pending.x + ml,
    };
    fragment.y = match (top, bottom) {
        (Some(t), _) => cb_y + t + mt,
        (None, Some(b)) => cb_y + cb_h - b - mb - height,
        (None, None) => pending.y + mt,
    };
    fragment.positioned = true;
    fragment.out_of_flow = true;
    fragment.fixed = style.position() == Position::Fixed;
    fragment.z_index = style.z_index();
    // An abspos box's own descendants escape only if they are fixed: what is still pending
    // after its layout is exactly those (the ones it contains were placed inside it).
    let escaping = std::mem::take(&mut placed.pending_abs);
    (fragment, escaping)
}

fn line_height_for(style: &Style<'_>, value: &Value) -> Option<f64> {
    let font_size = style.font_size();
    match value {
        Value::Number(n) => Some(n * font_size),
        Value::Keyword(k) if k == "normal" => None,
        other => other.to_px(&style.length_context(font_size)),
    }
}

/// Compatibility entry point: lays out `node` at `available_width` against a
/// default viewport. Used by tests; real callers go through `layout`.
#[cfg(test)]
pub(crate) fn layout_block(
    doc: &Document,
    node: NodeId,
    styles: &StyleMap,
    available_width: f64,
) -> Fragment {
    let ctx = Ctx {
        doc,
        styles,
        viewport_width: available_width,
        viewport_height: 720.0,
        root_font_size: 16.0,
        intrinsic: Default::default(),
        content_widths: Default::default(),
        layouts: Default::default(),
        floats: Default::default(),
        pseudo: crate::ctx::generated_nodes(doc, styles),
        writing: Default::default(),
        orth_room: std::cell::Cell::new(available_width),
    };
    let c = Constraint {
        cb_width: available_width,
        cb_height: None,
        root: false,
    };
    let mut fragment = layout_block_level(&ctx, node, &c, Forced::default()).fragment;
    detach_generated(&mut fragment);
    fragment
}

/// Lays out the root element against the viewport.
/// Lays out the root box starting from `layouts`, the block layouts an earlier pass computed
/// that are still valid, and hands back every layout this pass holds for the next one.
pub(crate) fn layout_root_with(
    doc: &Document,
    node: NodeId,
    styles: &StyleMap,
    viewport_width: f64,
    viewport_height: f64,
    layouts: HashMap<LayoutKey, Placed>,
) -> (Fragment, HashMap<LayoutKey, Placed>) {
    let root_font_size = styles.get(&node).map_or(16.0, |s| s.font_size_px);
    let ctx = Ctx {
        doc,
        styles,
        viewport_width,
        viewport_height,
        root_font_size,
        intrinsic: Default::default(),
        content_widths: Default::default(),
        layouts: std::cell::RefCell::new(layouts),
        floats: Default::default(),
        pseudo: crate::ctx::generated_nodes(doc, styles),
        writing: Default::default(),
        orth_room: std::cell::Cell::new(viewport_width),
    };
    let c = Constraint {
        cb_width: viewport_width,
        cb_height: Some(viewport_height),
        root: true,
    };
    let mut fragment = layout_block_level(&ctx, node, &c, Forced::default()).fragment;
    detach_generated(&mut fragment);
    (fragment, ctx.layouts.into_inner())
}

/// Apply the list's scroll position and clip option hit/AX bounds to its content.
pub fn update_select_option_bounds(fragment: &mut Fragment) {
    let FragmentKind::NativeControl {
        content_x,
        content_y,
        content_width,
        content_height,
        form:
            Some(crate::NativeForm::SelectList {
                options,
                first,
                row_height,
                ..
            }),
    } = &fragment.kind
    else {
        return;
    };
    for (index, child) in fragment.children.iter_mut().enumerate() {
        if options.get(index).map(|option| option.node) != child.node {
            continue;
        }
        let top = (index as f64 - *first as f64) * *row_height;
        let bottom = (top + *row_height).min(*content_height);
        child.x = *content_x;
        child.y = *content_y + top.max(0.0);
        child.width = if bottom > top.max(0.0) {
            *content_width
        } else {
            0.0
        };
        child.height = (bottom - top.max(0.0)).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blueice_css::{cascade, ua_stylesheet, Origin};
    use std::collections::HashMap;

    fn find_by_tag(doc: &Document, root: NodeId, tag: &str) -> Option<NodeId> {
        if let NodeData::Element { tag_name, .. } = doc.data(root) {
            if tag_name == tag {
                return Some(root);
            }
        }
        doc.children(root).find_map(|c| find_by_tag(doc, c, tag))
    }

    fn styled(doc: &Document, html: &str, css: &str) -> (Document, StyleMap) {
        let _ = doc;
        let doc = blueice_html::parse(html);
        let ua = ua_stylesheet();
        // Tests here are about the algorithm, not the UA's default margins.
        let author = blueice_css::parse(&format!("html,body,div,p,ul,ol,li,h1,h2,h3,h4,h5,h6,pre,blockquote,figure,dl,dd,menu,fieldset,hr,section,address{{margin:0;padding:0}} {css}")).rules;
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        (doc, styles)
    }

    fn body_fragment(html: &str, css: &str, available_width: f64) -> Fragment {
        let placeholder = Document::new();
        let (doc, styles) = styled(&placeholder, html, css);
        let body = find_by_tag(&doc, doc.root(), "body").unwrap();
        layout_block(&doc, body, &styles, available_width)
    }

    #[test]
    fn a_shadow_host_lays_out_its_shadow_tree_with_its_children_in_the_slots() {
        // `<my-card><p>in</p><p slot=none>out</p></my-card>` drawing
        // `<div style="padding-left:10px"><slot></slot></div>`: the first paragraph is inside
        // the padding, the second (naming no slot) is not drawn at all.
        let mut doc = blueice_html::parse(
            "<body style='overflow:hidden'><my-card><p>in</p><p slot=none>out</p></my-card></body>",
        );
        let host = find_by_tag(&doc, doc.root(), "my-card").unwrap();
        let shadow = doc.create_node(NodeData::Element {
            tag_name: "#fragment".into(),
            attributes: vec![],
        });
        let div = doc.create_node(NodeData::Element {
            tag_name: "div".into(),
            attributes: vec![("style".into(), "padding-left:10px".into())],
        });
        doc.append_child(shadow, div);
        let slot = doc.create_node(NodeData::Element {
            tag_name: "slot".into(),
            attributes: vec![],
        });
        doc.append_child(div, slot);
        doc.attach_shadow(host, shadow);
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua)]);
        let body = find_by_tag(&doc, doc.root(), "body").unwrap();
        let f = layout_block(&doc, body, &styles, 400.0);
        fn collect(f: &Fragment, out: &mut Vec<(Option<NodeId>, f64, f64)>) {
            out.push((f.node, f.x, f.width));
            for c in &f.children {
                collect(c, out);
            }
        }
        let mut all = Vec::new();
        collect(&f, &mut all);
        let p_in = doc.children(host).next().unwrap();
        let p_out = doc.children(host).nth(1).unwrap();
        let drawn = |n| all.iter().find(|(node, ..)| *node == Some(n));
        let inside = drawn(p_in).expect("the slotted paragraph is drawn");
        assert_eq!(inside.1, 10.0, "inside the shadow div's padding");
        assert!(
            drawn(p_out).is_none(),
            "a child that names no slot is not drawn"
        );
    }

    #[test]
    fn a_block_level_picture_inside_an_inline_link_leaves_no_line_gap_under_it() {
        // bbc.com's logos: `<div><a href><svg style="display:block"></svg></a></div>`. The picture
        // is a block in an inline, so the link's box is split around it and no line is made.
        for html in [
            "<!doctype html><div><a href='#'><svg width=105 height=30 style='display:block'></svg></a></div>",
            "<!doctype html><div><span><img width=105 height=30 style='display:block'></span></div>",
        ] {
            let f = body_fragment(html, "", 400.0);
            assert_eq!(f.children[0].height, 30.0, "{html}");
        }
        // An inline picture is still on a line, with the room under it a baseline leaves.
        let f = body_fragment(
            "<!doctype html><div><a href='#'><svg width=105 height=30></svg></a></div>",
            "",
            400.0,
        );
        assert!(f.children[0].height > 30.0);
    }

    #[test]
    fn a_text_field_with_a_percentage_width_still_brings_its_default_width_to_a_max_content_row() {
        // github.com's sign-up form: `.ctas { width: max-content }` over an `<input style="width:100%">`.
        let f = body_fragment(
            "<!doctype html><div style='display:flex;width:max-content'><input style='display:flex;width:100%;border:0'></div>",
            "",
            1000.0,
        );
        assert!(f.children[0].width > 100.0, "{}", f.children[0].width);
    }

    #[test]
    fn a_flexing_item_with_a_percentage_basis_counts_for_its_content_in_a_max_content_row() {
        // Primer's TextInput: `input { display:flex; flex:1; width:100% }` inside a flex wrapper.
        for item in ["flex:1", "flex:auto", "flex:1 1 0%"] {
            let f = body_fragment(
                &format!("<!doctype html><div style='display:flex;width:max-content'><span style='display:flex'><input style='display:flex;{item};width:100%;border:0'></span></div>"),
                "",
                1000.0,
            );
            assert!(
                f.children[0].width > 100.0,
                "{item}: {}",
                f.children[0].width
            );
        }
    }

    #[test]
    fn github_sign_up_row_is_as_wide_as_its_field_and_button() {
        let html = "<!doctype html>\
            <div class=ctas><form class=form><section class=field><span class=wrap><input></span></section><button>Go</button></form><a class=b>Try</a></div>";
        let css = ".ctas{display:flex;align-items:stretch;gap:12px;width:max-content;max-width:100%} \
            .form{display:flex;flex-direction:column;flex:auto;width:auto;padding:4px;border:1px solid #888} \
            .field{flex:auto;width:100%;min-width:0;position:relative;display:block} \
            .wrap{display:flex}.wrap input{display:flex;flex:1;width:100%;border:0;padding:16px 12px 0 16px;min-width:0;box-sizing:border-box;height:41px} \
            a.b{display:block;height:53px;flex:auto}";
        let f = body_fragment(html, css, 1263.0);
        let ctas = f.children.iter().map(|c| c.width).collect::<Vec<_>>();
        assert!(ctas[0] > 205.0 && ctas[0] < 220.0, "{ctas:?}");
    }

    #[test]
    fn the_ch_unit_is_the_width_of_a_zero_in_the_elements_font() {
        // github.com's hero heading: `inline-size: 16ch`. `ch` was half an em whatever the font.
        let zero = blueice_font::measure_text_width_in("0", 16.0, false, false, None);
        let f = body_fragment("<!doctype html><div style='width:10ch'></div>", "", 400.0);
        assert!(
            (f.children[0].width - 10.0 * zero).abs() < 0.2,
            "{} vs {}",
            f.children[0].width,
            10.0 * zero
        );
        assert!(
            (zero - 8.0).abs() > 0.5,
            "the test font's zero is not half an em ({zero})"
        );
        let bold = blueice_font::measure_text_width_in("0", 32.0, true, false, None);
        let g = body_fragment(
            "<!doctype html><div style='width:2ch;font:bold 32px sans-serif'></div>",
            "",
            400.0,
        );
        assert!(
            (g.children[0].width - 2.0 * bold).abs() < 0.2,
            "{}",
            g.children[0].width
        );
    }

    #[test]
    fn width_keywords_size_a_block_by_its_content() {
        // github.com's sign-up row: `inline-size: max-content` on a flex container.
        let probe = |width: &str| {
            let f = body_fragment(
                &format!("<!doctype html><div style='display:flex;width:{width}'><span style='width:100px'></span><span style='width:60px'></span></div>"),
                "",
                400.0,
            );
            f.children[0].width
        };
        assert_eq!(probe("max-content"), 160.0);
        assert_eq!(probe("fit-content"), 160.0);
        assert_eq!(probe("auto"), 400.0);
        let f = body_fragment(
            "<!doctype html><div style='width:min-content'>aa bb</div>",
            "",
            400.0,
        );
        assert!(f.children[0].width < 60.0, "{}", f.children[0].width);
        // fit-content never exceeds the room while the content can wrap
        let long = "word ".repeat(200);
        let wide = body_fragment(
            &format!("<!doctype html><div style='width:fit-content'>{long}</div>"),
            "",
            400.0,
        );
        assert_eq!(wide.children[0].width, 400.0);
    }

    #[test]
    fn a_block_level_button_is_as_wide_as_its_content_not_its_container() {
        // bbc.com's "BBC in other languages": `<button>` made `display: flex`. A button with
        // `width: auto` shrinks to fit whatever its display, and `width` still wins.
        for display in ["block", "flex", "grid"] {
            let f = body_fragment(
                &format!("<!doctype html><button style='display:{display}'>Go</button>"),
                "",
                400.0,
            );
            let w = f.children[0].width;
            assert!(w > 10.0 && w < 120.0, "{display}: {w}");
        }
        let f = body_fragment(
            "<!doctype html><button style='display:flex;width:300px'>Go</button>",
            "",
            400.0,
        );
        assert_eq!(f.children[0].width, 300.0);
        // A long label still wraps inside the container rather than overflowing it.
        let long = "word ".repeat(200);
        let f = body_fragment(
            &format!("<!doctype html><button style='display:flex'>{long}</button>"),
            "",
            400.0,
        );
        assert!(f.children[0].width <= 400.0);
    }

    #[test]
    fn a_grid_items_picture_with_a_percentage_height_gives_the_grid_the_width_its_ratio_makes() {
        // bbc.com's logo again: an `h1` grid, 26px tall and as wide as its content, holding an svg
        // of ratio 104:27 with `width: auto; height: 100%`. The grid is 26 * 104 / 27 wide, not
        // the 104 the picture would be at its own size.
        let f = body_fragment(
            "<!doctype html><div style='display:inline-grid;height:27px'><svg style='display:block;width:auto;height:100%;-blueice-intrinsic-size:100 54'></svg></div>",
            "",
            400.0,
        );
        let grid = &f.children[0].children[0];
        let svg = &grid.children[0];
        assert_eq!(
            (svg.width, svg.height),
            (50.0, 27.0),
            "{} x {}",
            grid.width,
            grid.height
        );
        assert_eq!(grid.width, 50.0);
    }

    #[test]
    fn a_pictures_percentage_height_is_a_share_of_its_containing_blocks_height() {
        // bbc.com's logo: `.row svg { width: auto; height: 100% }` in a 26px-tall grid.
        for html in [
            "<!doctype html><div style='height:50px'><svg viewBox='0 0 100 50' style='display:block;width:auto;height:100%'></svg></div>",
            "<!doctype html><div style='height:50px;display:grid'><svg viewBox='0 0 100 50' style='display:block;width:auto;height:100%'></svg></div>",
            "<!doctype html><div style='height:50px'><img style='display:block;height:50%'></div>",
        ] {
            let f = body_fragment(html, "", 400.0);
            let picture = &f.children[0].children[0];
            let expect = if html.contains("height:50%") { 25.0 } else { 50.0 };
            assert_eq!(picture.height, expect, "{html}");
        }
    }

    #[test]
    fn aspect_ratio_sizes_a_box_and_a_picture_from_their_width() {
        // A picture takes its height from the ratio the style gives it, over the one it has.
        let f = body_fragment(
            "<img style='display:block;width:200px;-blueice-intrinsic-size:100 100;aspect-ratio:2/1'>",
            "",
            400.0,
        );
        assert_eq!((f.children[0].width, f.children[0].height), (200.0, 100.0));
        // `auto` first keeps the picture's own ratio when it has one, and is the ratio when not.
        let f = body_fragment(
            "<img style='display:block;width:200px;-blueice-intrinsic-size:100 100;aspect-ratio:auto 2/1'>",
            "",
            400.0,
        );
        assert_eq!(f.children[0].height, 200.0);
        let f = body_fragment(
            "<img style='display:block;width:200px;aspect-ratio:auto 2/1'>",
            "",
            400.0,
        );
        assert_eq!(f.children[0].height, 100.0);
        // An empty box is as tall as its ratio says; content taller than that wins.
        let f = body_fragment(
            "<div id=a style='width:200px;aspect-ratio:2/1'></div>",
            "",
            400.0,
        );
        assert_eq!(f.children[0].height, 100.0);
        let f = body_fragment(
            "<div style='width:200px;aspect-ratio:2/1'><div style='height:150px'></div></div>",
            "",
            400.0,
        );
        assert_eq!(f.children[0].height, 150.0);
        // Padding is outside the content box unless the box is `border-box`.
        let f = body_fragment(
            "<div style='width:200px;padding:10px;aspect-ratio:2/1'></div>",
            "",
            400.0,
        );
        assert_eq!(f.children[0].height, 120.0);
        let f = body_fragment(
            "<div style='width:200px;padding:10px;box-sizing:border-box;aspect-ratio:2/1'></div>",
            "",
            400.0,
        );
        assert_eq!(f.children[0].height, 100.0);
    }

    #[test]
    fn an_absolutely_positioned_svg_with_a_width_and_auto_height_keeps_its_aspect_ratio() {
        let f = body_fragment(
            "<div class=c><svg id=s width=100 height=100 viewBox='0 0 100 100'></svg></div>",
            ".c { position: relative; width: 400px; height: 50px } svg { position: absolute; right: 0; top: 0; width: 20%; height: auto }",
            400.0,
        );
        let svg = &f.children[0].children[0];
        assert_eq!((svg.width, svg.height), (80.0, 80.0));
    }

    #[test]
    fn a_fixed_height_button_centres_its_block_content_vertically() {
        // Google's "AI Mode" button: `height: 36px; padding: 0 8px` around a 20px-tall flex row.
        // WebKit centres a button's content in the room its height leaves.
        let f = body_fragment(
            "<button class=b><div class=c>x</div></button>",
            ".b { height: 36px; padding: 0 8px; border: 0 } .c { display: flex; height: 20px }",
            400.0,
        );
        let button = &f.children[0].children[0];
        assert_eq!(button.height, 36.0);
        assert_eq!(
            button.children[0].y, 8.0,
            "content sits in the middle of the button"
        );
    }

    /// The border-box width of the first `<input>` in a body.
    fn input_width(html: &str, css: &str) -> f64 {
        let f = body_fragment(html, css, 800.0);
        fn find(f: &Fragment, out: &mut Option<f64>) {
            if matches!(f.kind, FragmentKind::NativeControl { .. }) && out.is_none() {
                *out = Some(f.width);
            }
            for c in &f.children {
                find(c, out);
            }
        }
        let mut width = None;
        find(&f, &mut width);
        width.expect("an input")
    }

    #[test]
    fn a_system_ui_text_field_is_sized_by_its_character_count_and_font_size() {
        // Measured in Safari: size=20 at 11px is 141.875 of content, size=5 is 36.96875, and at
        // 16px 197.3125; the box adds 2 x 5 padding and 2 x 2 border (2/8 at 16px).
        let w = |css: &str, size: &str| input_width(&format!("<input type=text {size}>"), css);
        assert_eq!(w("input{font:11px system-ui}", "size=20"), 141.875 + 14.0);
        assert_eq!(w("input{font:11px system-ui}", "size=5"), 36.96875 + 14.0);
        assert_eq!(
            w("input{font:11px system-ui}", ""),
            141.875 + 14.0,
            "the default is 20"
        );
        assert_eq!(w("input{font:16px system-ui}", "size=20"), 197.3125 + 20.0);
    }

    #[test]
    fn a_text_fields_padding_is_a_quarter_and_a_half_em_in_whole_pixels() {
        // 11px -> 2/5, 13.333px -> 3/6, 16px -> 4/8 (WebKit's, measured).
        let h = |css: &str| {
            let f = body_fragment("<input type=text>", css, 800.0);
            fn find(f: &Fragment, out: &mut Option<(f64, f64)>) {
                if matches!(f.kind, FragmentKind::NativeControl { .. }) && out.is_none() {
                    *out = Some((f.width, f.height));
                }
                for c in &f.children {
                    find(c, out);
                }
            }
            let mut found = None;
            find(&f, &mut found);
            found.expect("an input")
        };
        let (w11, _) = h("input{font:11px system-ui}");
        let (w16, _) = h("input{font:16px system-ui}");
        assert_eq!(w11, 141.875 + 2.0 * 5.0 + 4.0);
        assert_eq!(w16, 197.3125 + 2.0 * 8.0 + 4.0);
    }

    #[test]
    fn a_text_fields_width_follows_the_family_the_page_chose() {
        // A family WebKit does not trust the average of (Helvetica, Times, Courier, ...) is
        // `size` average characters plus 2px; `system-ui` takes the measured averages. The page's
        // own family is read, not the default: at 16px Times is 8px an average character.
        let w = |css: &str| input_width("<input type=text size=20>", css);
        assert_eq!(w("input{font:16px times}"), 20.0 * 8.0 + 2.0 + 20.0);
        assert_eq!(
            w("input{font:16px courier}"),
            (20.0_f64 * 9.6).ceil() + 2.0 + 20.0
        );
        assert_ne!(w("input{font:16px times}"), w("input{font:16px system-ui}"));
    }

    #[test]
    fn a_drop_downs_width_is_its_widest_option_rounded_up_to_a_whole_pixel() {
        // WebKit's RenderMenuList: `m_optionsWidth = (int)ceilf(widest option)`, so rust-lang.org's
        // language picker is 136px, not 135.16.
        let w = |label: &str| {
            input_width_of(
                &format!("<select><option>{label}</option></select>"),
                "select{font:16px sans-serif;border:0;padding:0}",
            )
        };
        for label in ["Español", "English (US)", "Deutsch"] {
            let width = w(label);
            assert_eq!(width, width.round(), "{label}: {width}");
        }
    }

    /// The border-box width of the first native control of any kind in a body.
    fn input_width_of(html: &str, css: &str) -> f64 {
        let f = body_fragment(html, css, 800.0);
        fn find(f: &Fragment, out: &mut Option<f64>) {
            if matches!(f.kind, FragmentKind::NativeControl { .. }) && out.is_none() {
                *out = Some(f.width);
            }
            for c in &f.children {
                find(c, out);
            }
        }
        let mut width = None;
        find(&f, &mut width);
        width.expect("a control")
    }

    #[test]
    fn an_authors_width_still_wins_over_the_character_count() {
        assert_eq!(
            input_width(
                "<input type=text size=5>",
                "input{font:11px system-ui;width:200px}"
            ),
            214.0
        );
    }

    #[test]
    fn a_flex_item_svg_keeps_the_size_its_attributes_give() {
        // MDN's search button: a flex row holding a 24x24 `svg` (and a `::before` box).
        let f = body_fragment(
            "<button class=b><svg width=24 height=24 viewBox='0 0 24 24'></svg></button>",
            "*, ::after, ::before { box-sizing: border-box } .b { display: flex; align-items: center; padding: 4px 4px 4px 12px; border: 1px solid; width: 80px; justify-content: space-between } .b::before { content: ''; height: 18px; width: 15px; border-bottom: 2px solid }",
            400.0,
        );
        let button = &f.children[0];
        let svg = button.children.last().unwrap();
        assert_eq!(
            (svg.width, svg.height),
            (24.0, 24.0),
            "{:?}",
            button
                .children
                .iter()
                .map(|c| (c.width, c.height))
                .collect::<Vec<_>>()
        );
        assert_eq!(button.height, 34.0);
    }

    #[test]
    fn a_shadow_rooted_search_button_with_lit_markers_keeps_its_svg_height() {
        // MDN's server-rendered `mdn-search-button`, markers and whitespace included.
        let html = "<body style='overflow:hidden'><nav style='display:grid;grid-template-columns:min-content 1fr min-content;column-gap:16px'><div>l</div><div>m</div><div><mdn-search-button><template shadowrootmode=open><style>.b{align-items:center;border:1px solid;display:flex;justify-content:space-between;margin:0;padding:.25rem .25rem .25rem .75rem;width:5rem}.b:before{content:'';height:18px;width:15px;border-bottom:2px solid}</style><!--lit-part X--><!--lit-node 0--><button class=b title=s\n    >\n      <!--lit-part Y--><svg xmlns='http://www.w3.org/2000/svg' width=24 height=24 viewBox='0 0 24 24'><path d='m21 21'/></svg><!--/lit-part-->\n    </button><!--/lit-part--></template></mdn-search-button></div></nav></body>";
        let doc = blueice_html::parse(html);
        let ua = ua_stylesheet();
        let mut author = Vec::new();
        for node in doc.shadow_roots_for_test() {
            for k in doc.children(node) {
                if let NodeData::Element { tag_name, .. } = doc.data(k) {
                    if tag_name == "style" {
                        let text: String = doc
                            .children(k)
                            .filter_map(|t| match doc.data(t) {
                                NodeData::Text { data } => Some(data.clone()),
                                _ => None,
                            })
                            .collect();
                        let mut rules = blueice_css::parse(&text).rules;
                        for r in &mut rules {
                            r.scope = Some(node);
                        }
                        author.extend(rules);
                    }
                }
            }
        }
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        let body = find_by_tag(&doc, doc.root(), "body").unwrap();
        let f = layout_block(&doc, body, &styles, 400.0);
        fn find<'a>(f: &'a Fragment, doc: &Document, tag: &str) -> Option<&'a Fragment> {
            if f.node.is_some_and(
                |n| matches!(doc.data(n), NodeData::Element { tag_name, .. } if tag_name == tag),
            ) {
                return Some(f);
            }
            f.children.iter().find_map(|c| find(c, doc, tag))
        }
        let button = find(&f, &doc, "button").expect("button");
        let svg = find(&f, &doc, "svg").expect("svg");
        assert_eq!((svg.width, svg.height), (24.0, 24.0));
        assert_eq!(button.height, 34.0);
    }

    #[test]
    fn an_item_under_a_display_contents_child_of_a_grid_is_still_an_item() {
        // MDN: `<main style="display: contents"><div class=header><h1>` in a grid.
        let f = body_fragment(
            "<div class=g><main><div class=i><h1>t</h1></div></main></div>",
            ".g { display: grid; grid-template-columns: 1fr } main { display: contents } h1 { margin: 16px 0; height: 20px }",
            400.0,
        );
        let item = &f.children[0].children[0];
        assert_eq!((item.children[0].y, item.height), (16.0, 52.0));
    }

    #[test]
    fn an_empty_inline_before_a_block_makes_no_line_and_keeps_the_blocks_margin() {
        // MDN: `<mdn-survey></mdn-survey><h1>` in a grid item; Safari puts the h1 16px down.
        let f = body_fragment(
            "<div class=g><div class=i><x-s></x-s><h1>t</h1></div></div>",
            ".g { display: grid; grid-template-columns: 1fr } .i { grid-area: 1 / 1 } h1 { margin: 16px 0; height: 20px } x-s { margin-top: 8px }",
            400.0,
        );
        let item = &f.children[0].children[0];
        let h1 = item.children.last().unwrap();
        assert_eq!(
            (h1.y, item.height),
            (16.0, 52.0),
            "{:?}",
            item.children
                .iter()
                .map(|c| (c.y, c.height))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_grid_items_first_childs_margin_stays_inside_the_item() {
        let f = body_fragment(
            "<div class=g><div class=i><h1>t</h1></div></div>",
            ".g { display: grid; grid-template-columns: 1fr } .i { grid-area: 1 / 1 } h1 { margin: 16px 0; height: 20px }",
            400.0,
        );
        let item = &f.children[0].children[0];
        assert_eq!(
            item.children[0].y, 16.0,
            "the margin is inside the item, which is a formatting root"
        );
        assert_eq!(item.height, 52.0);
        // The same with named areas and a second row, as MDN's reference layout.
        let f = body_fragment(
            "<div class=g><div class=i><h1>t</h1><p>p</p></div><div class=j>j</div></div>",
            ".g { display: grid; grid-template-columns: 1fr 100px; grid-template-areas: 'header side' 'body side' } .i { grid-area: header } .j { grid-area: side } h1 { margin: 16px 0; height: 20px } p { margin: 0; height: 30px }",
            400.0,
        );
        let item = &f.children[0].children[0];
        assert_eq!(
            item.children[0].y,
            16.0,
            "named areas: {:?}",
            (item.y, item.height)
        );
        assert_eq!(item.height, 82.0);
    }

    #[test]
    fn plain_block_fills_available_width_with_zero_box_model() {
        let f = body_fragment("<div>x</div>", "", 800.0);
        let div = &f.children[0];
        assert_eq!(div.width, 800.0);
        assert_eq!(div.x, 0.0);
    }

    #[test]
    fn explicit_width_and_px_margin_are_respected() {
        // `overflow` makes body a block formatting context, so the div's margin
        // stays inside it instead of collapsing through (see the collapsing tests).
        let f = body_fragment(
            "<div>x</div>",
            "body { overflow: hidden; } div { width: 200px; margin: 10px; }",
            800.0,
        );
        let div = &f.children[0];
        assert_eq!(div.width, 200.0);
        assert_eq!(div.x, 10.0, "left margin offsets the box");
        assert_eq!(div.y, 10.0, "top margin offsets the box");
    }

    #[test]
    fn percentage_width_resolves_against_containing_block() {
        let f = body_fragment("<div>x</div>", "div { width: 50%; }", 800.0);
        assert_eq!(f.children[0].width, 400.0);
    }

    #[test]
    fn em_margin_resolves_against_the_elements_own_font_size() {
        let f = body_fragment(
            "<div>x</div>",
            "body { overflow: hidden; } div { font-size: 20px; margin-top: 2em; }",
            800.0,
        );
        assert_eq!(f.children[0].y, 40.0);
    }

    #[test]
    fn box_sizing_border_box_subtracts_padding_and_border_from_specified_width() {
        let f = body_fragment(
            "<div>x</div>",
            "div { width: 200px; padding: 10px; border-left-width: 5px; border-right-width: 5px; box-sizing: border-box; }",
            800.0,
        );
        assert_eq!(
            f.children[0].width, 200.0,
            "border-box width is the total, not content + extra"
        );
    }

    #[test]
    fn content_box_sizing_adds_padding_and_border_on_top_of_specified_width() {
        let f = body_fragment(
            "<div>x</div>",
            "div { width: 200px; padding: 10px; }",
            800.0,
        );
        assert_eq!(f.children[0].width, 220.0);
    }

    #[test]
    fn two_block_children_stack_vertically_by_height_plus_margins() {
        let f = body_fragment(
            "<div>a</div><div>b</div>",
            "div { height: 50px; margin-bottom: 10px; }",
            800.0,
        );
        assert_eq!(f.children.len(), 2);
        assert_eq!(f.children[0].y, 0.0);
        assert_eq!(
            f.children[1].y, 60.0,
            "second div starts after first's height + margin-bottom"
        );
    }

    // ---- interaction tests: added by a dedicated post-implementation
    // test-review pass (per TEST_PLAN.md's Definition of Done) -- each
    // of these combines two features whose own single-feature tests
    // above don't actually exercise together.

    #[test]
    fn padding_offsets_a_nested_block_child_not_just_inline_content() {
        // every existing padding/content-origin test above only checks
        // it against inline text; a block *child* needs the same
        // content_origin_x/y offset applied to it.
        let f = body_fragment("<div><p>x</p></div>", "div { padding: 10px; }", 800.0);
        let div = &f.children[0];
        let p = &div.children[0];
        assert_eq!(p.x, 10.0);
        assert_eq!(p.y, 10.0);
    }

    #[test]
    fn inline_run_flushes_before_a_following_block_sibling() {
        let f = body_fragment("<div>text<p>block</p></div>", "", 800.0);
        let div = &f.children[0];
        assert_eq!(
            div.children.len(),
            2,
            "one line fragment, then the p's block fragment"
        );
        let line = &div.children[0];
        assert_eq!(line.kind, FragmentKind::Line);
        let p = &div.children[1];
        assert_eq!(p.kind, FragmentKind::Block);
        assert_eq!(
            p.y,
            line.y + line.height,
            "p starts immediately after the flushed line, not overlapping it"
        );
    }

    #[test]
    fn inline_run_also_flushes_correctly_when_it_comes_after_a_block_sibling() {
        let f = body_fragment("<p>block</p>text", "", 800.0);
        let p = &f.children[0];
        assert_eq!(p.kind, FragmentKind::Block);
        let line = &f.children[1];
        assert_eq!(line.kind, FragmentKind::Line);
        assert_eq!(
            line.y,
            p.y + p.height,
            "trailing inline text starts after the preceding block, not at y=0"
        );
    }

    #[test]
    fn display_none_removes_the_element_and_its_subtree() {
        let f = body_fragment(
            "<div>a</div><div class=\"gone\"><span>x</span></div><div>b</div>",
            ".gone { display: none; }",
            800.0,
        );
        assert_eq!(
            f.children.len(),
            2,
            "the display:none div contributes no fragment at all"
        );
    }

    #[test]
    fn inline_text_produces_a_line_fragment_with_correct_word_positions() {
        let f = body_fragment("<p>hello world</p>", "", 800.0);
        let p = &f.children[0];
        assert_eq!(p.children.len(), 1, "one line, both words fit");
        let line = &p.children[0];
        assert_eq!(line.kind, FragmentKind::Line);
        assert_eq!(line.children.len(), 2);
        assert_eq!(
            line.children[0].kind,
            FragmentKind::Text("hello".to_string())
        );
        assert_eq!(
            line.children[1].kind,
            FragmentKind::Text("world".to_string())
        );
        assert!(
            line.children[1].x > line.children[0].x + line.children[0].width,
            "world starts after hello plus a space gap"
        );
    }

    #[test]
    fn narrow_container_wraps_inline_content_onto_multiple_lines() {
        let f = body_fragment("<p>aaaa bbbb cccc</p>", "", 40.0);
        let p = &f.children[0];
        assert!(
            p.children.len() > 1,
            "text must wrap across multiple lines in a narrow container"
        );
        for line in &p.children {
            assert_eq!(line.kind, FragmentKind::Line);
        }
    }

    #[test]
    fn nested_inline_element_words_are_tagged_with_their_own_node() {
        let placeholder = Document::new();
        let (doc, styles) = styled(&placeholder, "<p>a <b>bold</b> c</p>", "");
        let body = find_by_tag(&doc, doc.root(), "body").unwrap();
        let f = layout_block(&doc, body, &styles, 800.0);
        let p = &f.children[0];
        let b_node = find_by_tag(&doc, doc.root(), "b").unwrap();

        let line = &p.children[0];
        let bold_word = line
            .children
            .iter()
            .find(|w| w.kind == FragmentKind::Text("bold".to_string()))
            .unwrap();
        assert_eq!(
            bold_word.node,
            Some(b_node),
            "the word's style node is <b>, not <p>"
        );
    }

    #[test]
    fn empty_element_produces_a_zero_height_block() {
        let f = body_fragment("<div></div>", "", 800.0);
        assert_eq!(f.children[0].height, 0.0);
    }

    #[test]
    fn explicit_height_overrides_intrinsic_content_height() {
        let f = body_fragment("<div>hi</div>", "div { height: 500px; }", 800.0);
        assert_eq!(f.children[0].height, 500.0);
    }

    #[test]
    fn missing_style_falls_back_to_sane_defaults_without_panicking() {
        let mut doc = Document::new();
        let root = doc.root();
        let div = doc.create_node(NodeData::Element {
            tag_name: "div".to_string(),
            attributes: vec![],
        });
        doc.append_child(root, div);
        let styles: StyleMap = HashMap::new();
        let f = layout_block(&doc, div, &styles, 800.0);
        assert_eq!(f.width, 800.0);
    }

    #[test]
    fn whitespace_only_text_between_block_siblings_contributes_no_phantom_line() {
        let f = body_fragment("<div>a</div>\n  <div>b</div>", "", 800.0);
        assert_eq!(
            f.children.len(),
            2,
            "no extra Line fragment from the whitespace text node"
        );
    }

    #[test]
    fn line_height_number_multiplies_font_size() {
        let f = body_fragment("<p>hi</p>", "p { line-height: 2; }", 800.0);
        let line = &f.children[0].children[0];
        assert_eq!(line.height, 32.0);
    }

    // ---- margin collapsing, auto margins, min/max, units, positioning ----

    /// The body's fragment with `body { overflow: hidden }` so the body is a
    /// block formatting context and its children's margins stay measurable.
    fn contained(html: &str, css: &str) -> Fragment {
        body_fragment(html, &format!("body {{ overflow: hidden; }} {css}"), 800.0)
    }

    fn child_y(f: &Fragment) -> Vec<f64> {
        f.children.iter().map(|c| c.y).collect()
    }

    #[test]
    fn adjacent_sibling_margins_collapse_to_the_larger() {
        let f = contained(
            "<div>a</div><div>b</div>",
            "div { height: 20px; margin-top: 10px; margin-bottom: 10px; }",
        );
        assert_eq!(
            child_y(&f),
            vec![10.0, 40.0],
            "10 + 20 + max(10,10) + ... not 10+20+10+10"
        );
        let f = contained(
            "<div>a</div><div>b</div>",
            "div { height: 20px; } div:first-child { margin-bottom: 10px; } div + div { margin-top: 30px; }",
        );
        assert_eq!(
            child_y(&f),
            vec![0.0, 50.0],
            "the 30px margin wins over the 10px one"
        );
    }

    #[test]
    fn negative_margins_collapse_by_summing_the_extremes() {
        let f = contained(
            "<div>a</div><div>b</div>",
            "div { height: 20px; } div:first-child { margin-bottom: 20px; } div + div { margin-top: -5px; }",
        );
        assert_eq!(
            child_y(&f)[1],
            35.0,
            "20 + (-5) = 15 gap after the 20px box"
        );
        let f = contained(
            "<div>a</div><div>b</div>",
            "div { height: 20px; } div:first-child { margin-bottom: -5px; } div + div { margin-top: -8px; }",
        );
        assert_eq!(
            child_y(&f)[1],
            12.0,
            "two negatives collapse to the more negative"
        );
    }

    #[test]
    fn a_first_childs_margin_collapses_through_its_parent_unless_padding_blocks_it() {
        let f = contained(
            "<div class=o><div class=i>x</div></div>",
            ".i { margin-top: 20px; height: 10px; }",
        );
        assert_eq!(
            f.children[0].y, 20.0,
            "the parent is pushed down by the child's margin"
        );
        assert_eq!(
            f.children[0].children[0].y, 0.0,
            "and the child sits at the parent's top"
        );
        let f = contained(
            "<div class=o><div class=i>x</div></div>",
            ".o { padding-top: 1px; } .i { margin-top: 20px; height: 10px; }",
        );
        assert_eq!(f.children[0].y, 0.0);
        assert_eq!(
            f.children[0].children[0].y, 21.0,
            "padding keeps the margin inside"
        );
        let f = contained(
            "<div class=o><div class=i>x</div></div>",
            ".o { overflow: hidden; } .i { margin-top: 20px; height: 10px; }",
        );
        assert_eq!(
            f.children[0].children[0].y, 20.0,
            "a BFC root does not collapse with its child"
        );
    }

    #[test]
    fn a_last_childs_bottom_margin_collapses_through_an_auto_height_parent() {
        let f = contained(
            "<div class=o><div class=i>x</div></div><div class=n>y</div>",
            ".i { height: 10px; margin-bottom: 20px; } .n { height: 5px; }",
        );
        assert_eq!(
            f.children[0].height, 10.0,
            "the margin is not part of the parent's height"
        );
        assert_eq!(
            f.children[1].y, 30.0,
            "it separates the parent from the next sibling"
        );
        let f = contained(
            "<div class=o><div class=i>x</div></div><div class=n>y</div>",
            ".o { height: 40px; } .i { height: 10px; margin-bottom: 20px; } .n { height: 5px; }",
        );
        assert_eq!(
            f.children[1].y, 40.0,
            "a fixed height keeps the margin inside"
        );
    }

    #[test]
    fn empty_blocks_let_margins_collapse_through_them() {
        let f = contained(
            "<div class=a></div><div class=e></div><div class=b></div>",
            ".a { height: 10px; margin-bottom: 10px; } .e { margin-top: 30px; margin-bottom: 5px; } .b { height: 10px; margin-top: 20px; }",
        );
        assert_eq!(f.children[2].y, 40.0, "10 + max(10,30,5,20) = 40");
    }

    #[test]
    fn auto_side_margins_centre_or_push_a_box() {
        let f = contained("<div>x</div>", "div { width: 200px; margin: 0 auto; }");
        assert_eq!(f.children[0].x, 300.0);
        let f = contained("<div>x</div>", "div { width: 200px; margin-left: auto; }");
        assert_eq!(f.children[0].x, 600.0);
        let f = contained("<div>x</div>", "div { width: 200px; margin-right: auto; }");
        assert_eq!(f.children[0].x, 0.0);
        let f = contained("<div>x</div>", "div { margin: 0 auto; }");
        assert_eq!(
            (f.children[0].x, f.children[0].width),
            (0.0, 800.0),
            "auto width fills"
        );
        let f = contained("<div>x</div>", "div { max-width: 300px; margin: 0 auto; }");
        assert_eq!((f.children[0].x, f.children[0].width), (250.0, 300.0));
    }

    #[test]
    fn an_over_constrained_block_gives_way_on_its_end_side() {
        // In a right-to-left container a block narrower than its room sits at the right: the
        // margin on its end (left) side is the one that grows.
        let f = contained(
            "<div>x</div>",
            "body { direction: rtl } div { width: 200px; }",
        );
        assert_eq!(f.children[0].x, 600.0);
        let f = contained("<div>x</div>", "div { width: 200px; }");
        assert_eq!(f.children[0].x, 0.0);
        // auto margins still centre it, and an explicit margin still counts
        let f = contained(
            "<div>x</div>",
            "body { direction: rtl } div { width: 200px; margin: 0 auto; }",
        );
        assert_eq!(f.children[0].x, 300.0);
        let f = contained(
            "<div>x</div>",
            "body { direction: rtl } div { width: 200px; margin-right: 30px; }",
        );
        assert_eq!(f.children[0].x, 570.0);
        // the direction that counts is the container's, not the box's own
        let f = contained("<div>x</div>", "div { direction: rtl; width: 200px; }");
        assert_eq!(f.children[0].x, 0.0);
    }

    #[test]
    fn min_and_max_sizes_clamp_the_used_size() {
        let w = |css: &str| contained("<div>x</div>", css).children[0].width;
        assert_eq!(w("div { width: 50%; max-width: 300px; }"), 300.0);
        assert_eq!(w("div { width: 100px; min-width: 500px; }"), 500.0);
        assert_eq!(
            w("div { max-width: 100px; min-width: 200px; }"),
            200.0,
            "min beats max"
        );
        assert_eq!(
            w("div { width: 100px; padding: 10px; max-width: 100px; box-sizing: border-box; }"),
            100.0
        );
        let h = |css: &str| contained("<div>x</div>", css).children[0].height;
        assert_eq!(h("div { height: 10px; min-height: 40px; }"), 40.0);
        assert_eq!(h("div { height: 100px; max-height: 40px; }"), 40.0);
        assert_eq!(h("div { min-height: 100vh; }"), 720.0);
        assert_eq!(
            h("div { min-height: 50%; }"),
            19.1875,
            "a percentage min-height with an auto-height parent is ignored"
        );
    }

    #[test]
    fn rem_viewport_units_and_calc_are_lengths_everywhere() {
        let f = contained(
            "<div>x</div>",
            "div { width: calc(100% - 2rem); margin-top: 1rem; height: 10vh; }",
        );
        let div = &f.children[0];
        assert_eq!(div.width, 768.0);
        assert_eq!(div.y, 16.0);
        assert_eq!(div.height, 72.0, "10vh of the 720px test viewport");
        let f = contained(
            "<div>x</div>",
            "div { width: 50vw; padding: 1em; font-size: 10px; }",
        );
        assert_eq!(f.children[0].width, 400.0 + 20.0);
    }

    #[test]
    fn percentage_heights_need_a_definite_parent_height() {
        let f = contained(
            "<div class=o><div class=i>x</div></div>",
            ".o { height: 200px; } .i { height: 50%; }",
        );
        assert_eq!(f.children[0].children[0].height, 100.0);
        let f = contained(
            "<div class=o><div class=i>x</div></div>",
            ".i { height: 50%; }",
        );
        assert_eq!(
            f.children[0].children[0].height, 19.1875,
            "auto parent: height behaves as auto"
        );
    }

    #[test]
    fn border_styles_decide_whether_a_border_takes_space() {
        let f = contained("<div>x</div>", "div { border: 4px solid red; }");
        assert_eq!(f.children[0].width, 800.0);
        assert_eq!(f.children[0].height, 19.1875 + 8.0);
        let f = contained(
            "<div>x</div>",
            "div { border-width: 4px; border-style: none; }",
        );
        assert_eq!(f.children[0].height, 19.1875, "no style, no border");
    }

    #[test]
    fn relative_positioning_offsets_the_box_without_moving_siblings() {
        let f = contained(
            "<div class=a>a</div><div class=b>b</div>",
            ".a { position: relative; top: 5px; left: 7px; height: 10px; } .b { height: 10px; }",
        );
        assert_eq!((f.children[0].x, f.children[0].y), (7.0, 5.0));
        assert_eq!(
            f.children[1].y, 10.0,
            "the sibling is where it would have been"
        );
        assert!(f.children[0].positioned && !f.children[1].positioned);
        let f = contained(
            "<div class=a>a</div>",
            ".a { position: relative; bottom: 3px; right: 4px; top: auto; left: auto; height: 10px; }",
        );
        assert_eq!(
            (f.children[0].x, f.children[0].y),
            (-4.0, -3.0),
            "right/bottom push the other way"
        );
    }

    #[test]
    fn absolute_boxes_are_placed_against_the_positioned_ancestor() {
        let f = contained(
            "<div class=c><div class=x>x</div></div><div class=after>y</div>",
            ".c { position: relative; width: 200px; height: 100px; margin: 7px; } \
             .x { position: absolute; top: 10px; left: 20px; width: 50px; height: 30px; } \
             .after { height: 5px; }",
        );
        let container = &f.children[0];
        let abs = container.children.last().unwrap();
        assert_eq!(
            (abs.x, abs.y, abs.width, abs.height),
            (20.0, 10.0, 50.0, 30.0)
        );
        assert!(abs.positioned);
        assert_eq!(
            f.children[1].y,
            7.0 + 100.0 + 7.0,
            "the absolute box took no space"
        );
    }

    #[test]
    fn an_absolute_box_with_width_max_content_is_not_held_to_the_room_its_container_leaves() {
        // Wikipedia's hidden dropdown: `position:absolute; width:max-content; max-width:200px`
        // inside a 40px-wide relative box is as wide as its content (up to 200px).
        let f = contained(
            "<div class=c><div class=x><i class=w></i></div></div>",
            ".c { position: relative; width: 40px; } \
             .x { position: absolute; top: 0; left: 0; width: max-content; max-width: 200px; } \
             .w { display: block; width: 120px; height: 5px; }",
        );
        let abs = f.children[0].children.last().unwrap();
        assert_eq!(abs.width, 120.0);
    }

    #[test]
    fn absolute_boxes_anchor_to_any_edge_and_may_stretch() {
        let place = |css: &str| {
            let f = contained(
                "<div class=c><div class=x>x</div></div>",
                &format!(".c {{ position: relative; width: 200px; height: 100px; padding: 5px; border: 3px solid red; }} .x {{ position: absolute; {css} }}"),
            );
            let abs = f.children[0].children.last().unwrap().clone();
            (abs.x, abs.y, abs.width, abs.height)
        };
        // The containing block is the padding box: inside the 3px border.
        assert_eq!(
            place("right: 0; bottom: 0; width: 50px; height: 30px;"),
            (3.0 + 210.0 - 50.0, 3.0 + 110.0 - 30.0, 50.0, 30.0)
        );
        assert_eq!(
            place("left: 0; right: 0; top: 0; bottom: 0;"),
            (3.0, 3.0, 210.0, 110.0)
        );
        assert_eq!(
            place("left: 10px; width: 50px; height: 5px; margin-left: 4px;"),
            (17.0, 8.0, 50.0, 5.0)
        );
        assert_eq!(
            place("left: 0; right: 0; width: 100px; height: 10px; margin: 0 auto;").0,
            3.0 + 55.0
        );
    }

    #[test]
    fn an_absolute_box_with_no_positioned_ancestor_uses_the_initial_containing_block() {
        let doc = blueice_html::parse("<div style='height:50px'>a</div><p class=x>x</p>");
        let ua = ua_stylesheet();
        let author = blueice_css::parse(
            ".x { position: absolute; right: 0; bottom: 0; width: 100px; height: 10px; margin: 0; }",
        )
        .rules;
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        let root = crate::layout(
            &doc,
            doc.root(),
            &styles,
            crate::Constraints {
                available_width: 800.0,
                viewport_height: 600.0,
            },
        );
        let abs = root.children.last().unwrap();
        assert!(abs.positioned, "the box was placed in the root fragment");
        assert_eq!(
            (abs.x, abs.y),
            (700.0, 590.0),
            "against the 800x600 initial containing block"
        );
        let body = &root.children[0];
        assert!(
            body.children.iter().all(|c| !c.positioned),
            "and left the body"
        );
    }

    #[test]
    fn z_index_overflow_and_visibility_are_recorded_on_the_fragment() {
        let f = contained(
            "<div class=a>a</div><div class=b>b</div><div class=c>c</div>",
            ".a { position: relative; z-index: 3; } .b { overflow: hidden; } .c { visibility: hidden; }",
        );
        assert_eq!(f.children[0].z_index, Some(3));
        assert!(f.children[1].clips && !f.children[0].clips);
        assert!(f.children[2].hidden && !f.children[0].hidden);
        let plain = contained("<div class=a>a</div>", ".a { z-index: 3; }");
        assert_eq!(
            plain.children[0].z_index, None,
            "z-index applies to positioned boxes only"
        );
    }

    #[test]
    fn display_contents_replaces_the_element_with_its_children() {
        let f = contained(
            "<div class=w><p>a</p><p>b</p></div>",
            ".w { display: contents; padding: 50px; } p { height: 10px; }",
        );
        assert_eq!(
            f.children.len(),
            2,
            "no wrapper box, and its padding is not applied"
        );
        assert_eq!(child_y(&f), vec![0.0, 10.0]);
    }

    fn marker_of(html: &str, css: &str) -> Vec<String> {
        let f = layout_block_in(html, css);
        fn walk(f: &Fragment, out: &mut Vec<String>) {
            if let FragmentKind::Text(t) = &f.kind {
                if f.node.is_none() {
                    out.push(t.clone());
                }
            }
            for c in &f.children {
                walk(c, out);
            }
        }
        let mut out = Vec::new();
        walk(&f, &mut out);
        out
    }

    fn layout_block_in(html: &str, css: &str) -> Fragment {
        let doc = blueice_html::parse(html);
        let ua = blueice_css::ua_stylesheet();
        let author = blueice_css::parse(css).rules;
        let styles = blueice_css::cascade(
            &doc,
            &[
                (blueice_css::Origin::Ua, &ua),
                (blueice_css::Origin::Author, &author),
            ],
        );
        let body = find_by_tag(&doc, doc.root(), "body").unwrap();
        layout_block(&doc, body, &styles, 800.0)
    }

    fn first_child_of_body(f: &Fragment) -> &Fragment {
        &f.children[0]
    }

    #[test]
    fn a_size_container_takes_nothing_from_its_content_for_its_height() {
        // `container-type: size` is size containment: GitHub's feature grids size their content
        // from `100cqh`, so a height that followed the content chased itself shorter, 12px a pass.
        let html = "<div id=c><p style=\"margin:0;height:300px\">x</p></div>";
        let plain = layout_block_in(html, "p { display: block }");
        assert_eq!(
            first_child_of_body(&plain).height,
            300.0,
            "an ordinary box grows with its content"
        );
        let contained = layout_block_in(html, "#c { container-type: size }");
        assert_eq!(
            first_child_of_body(&contained).height,
            0.0,
            "a size container does not"
        );
        let given = layout_block_in(html, "#c { container-type: size; height: 80px }");
        assert_eq!(
            first_child_of_body(&given).height,
            80.0,
            "its own height still applies"
        );
        let inline = layout_block_in(html, "#c { container-type: inline-size }");
        assert_eq!(
            first_child_of_body(&inline).height,
            300.0,
            "inline-size contains only the width"
        );
    }

    #[test]
    fn unordered_items_get_bullets_and_ordered_items_count() {
        assert_eq!(
            marker_of("<ul><li>a</li><li>b</li></ul>", ""),
            vec!["\u{2022}", "\u{2022}"]
        );
        assert_eq!(
            marker_of("<ol start=3><li>a</li><li>b</li></ol>", ""),
            vec!["3.", "4."]
        );
        assert_eq!(
            marker_of("<ol><li>a</li></ol>", "ol { list-style: upper-roman; }"),
            vec!["I."]
        );
        assert_eq!(
            marker_of(
                "<ol><li>a<li>b</ol>",
                "ol { list-style-type: lower-alpha; }"
            ),
            vec!["a.", "b."]
        );
    }

    #[test]
    fn nested_lists_change_bullet_and_none_removes_it() {
        assert_eq!(
            marker_of("<ul><li><ul><li>x</li></ul></li></ul>", ""),
            vec!["\u{2022}", "\u{25e6}"]
        );
        assert!(marker_of("<ul><li>x</li></ul>", "ul { list-style: none; }").is_empty());
    }

    #[test]
    fn a_list_in_a_right_to_left_container_has_its_markers_and_indent_on_the_right() {
        let f = body_fragment(
            "<ul><li>a</li></ul>",
            "ul { direction: rtl; padding-inline-start: 40px }",
            200.0,
        );
        let ul = &f.children[0];
        let li = &ul.children[0];
        assert_eq!(li.x, 0.0, "the 40px indent is on the right, not the left");
        assert_eq!(li.width, 160.0);
        let marker = &li.children[0];
        assert!(
            marker.x >= li.width,
            "the bullet hangs off the right edge: {}",
            marker.x
        );
        let f = body_fragment(
            "<ol><li>a</li></ol>",
            "ol { direction: rtl; padding-inline-start: 40px }",
            200.0,
        );
        let FragmentKind::Text(text) = &f.children[0].children[0].children[0].kind else {
            panic!()
        };
        assert_eq!(text, ".1");
    }

    #[test]
    fn the_marker_sits_left_of_the_item_level_with_its_first_line() {
        let f = layout_block_in("<ul><li>x</li></ul>", "ul { margin: 0; }");
        let ul = &f.children[0];
        let li = &ul.children[0];
        let marker = &li.children[0];
        assert!(marker.x < 0.0);
        assert_eq!(marker.y, li.children[1].children[0].y);
    }
}
