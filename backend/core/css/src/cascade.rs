// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cascade: DOM + stylesheets (in origin order) -> a per-element
//! [`ComputedStyle`] map, per `phase-2-mvp-scope/PLAN.md`'s "MVP CSS
//! scope".
//!
//! Two origins only (`Origin::Ua < Origin::Author`), matching
//! `research/css-cascade.md` §4's recommendation that a from-scratch
//! two-tier subset of the real `UA < User < PresHints < Author <
//! Animations < Transitions` ordering both engines converge on is
//! spec-faithful, not a guess. Sort key is `(important, origin,
//! specificity, source_order)`, exactly mirroring how both Stylo
//! (`CascadeLevel`/`CascadeOrigin` bit-packing) and Blink
//! (`CascadePriority`'s origin/importance XOR trick) implement
//! "`!important` reverses origin precedence, but layer/source order
//! still breaks ties the normal way" as one comparable tuple rather
//! than a multi-step comparator.
//!
//! Only `color`, `font-family`, `font-size`, `font-style`, `line-height`,
//! and `text-align` get real inheritance + computed-value resolution
//! (em/percentage-of-parent-font-size, `currentColor`) -- per
//! `css-cascade.md` §4, that's the minimum a cascade needs to render
//! basic typography correctly, and everything else (box model,
//! position, flex) is stored as its *specified* value in
//! [`ComputedStyle::other`] for `blueice-layout` to resolve once it
//! exists, since resolving percentages/etc. against a containing block
//! is a layout concern, not a cascade one.

use crate::parser::{parse, Declaration, Rule};
use crate::selector::{
    matches, matches_pseudo_element, specificity, PseudoElement, SelectorKey, Specificity,
};
use crate::value::{Color, LengthContext, Value};
use blueice_dom::{Document, NodeData, NodeId};
use std::collections::HashMap;

mod incremental;
pub use incremental::{
    cascade_incremental, cascade_incremental_report, cascade_incremental_report_with_containers,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    Ua,
    Author,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComputedStyle {
    pub display: String,
    pub color: Color,
    pub font_size_px: f64,
    pub font_family: Option<String>,
    pub font_style: Option<String>,
    pub line_height: Option<Value>,
    pub text_align: Option<String>,
    /// Every other supported longhand's *specified* value (not
    /// inherited, not computed against a containing block or parent).
    pub other: HashMap<String, Value>,
    /// The element's resolved custom properties (`--name`), inherited from
    /// its parent and overlaid with its own.
    pub custom: crate::vars::SharedCustomProperties,
}

impl ComputedStyle {
    /// `font-weight: bold` or a numeric weight of 600 or above --
    /// centralized here (rather than duplicated in `blueice-paint` and
    /// `blueice-layout`, both of which need it: paint to pick a bold
    /// glyph, layout to measure text at the width that glyph will
    /// actually render at) since it's a real-CSS rule about a
    /// `ComputedStyle` value, not paint- or layout-specific logic.
    pub fn is_bold(&self) -> bool {
        matches!(self.other.get("font-weight"), Some(Value::Keyword(k)) if k == "bold")
            || matches!(self.other.get("font-weight"), Some(Value::Number(n)) if *n >= 600.0)
    }

    pub fn is_italic(&self) -> bool {
        matches!(self.font_style.as_deref(), Some("italic" | "oblique"))
    }

    /// `opacity`, clamped to CSS's own `[0.0, 1.0]` range -- added for
    /// `phase-1-ai-representation-layer/PLAN.md`'s `AiNode::opacity`
    /// field (a real gap `phase-2-mvp-scope/PLAN.md`'s cross-check
    /// found: nothing sourced this field before). Not inherited, per
    /// spec -- unset on an element defaults to fully opaque regardless
    /// of an ancestor's own `opacity`, matching the `other` map's
    /// general "specified value only" contract (see the struct docs);
    /// `blueice-paint` applies it as a flat per-element alpha multiply,
    /// not real group/layer compositing (out of MVP scope, see
    /// `blueice-paint`'s own module docs).
    pub fn opacity(&self) -> f32 {
        match self.other.get("opacity") {
            Some(Value::Number(n)) => (*n as f32).clamp(0.0, 1.0),
            _ => 1.0,
        }
    }

    pub(crate) fn initial() -> Self {
        ComputedStyle {
            display: "inline".to_string(),
            color: Color::Rgba(0, 0, 0, 255),
            font_size_px: 16.0,
            font_family: None,
            font_style: None,
            line_height: None,
            text_align: None,
            other: HashMap::new(),
            custom: Default::default(),
        }
    }
}

const INHERITED_PROPERTIES: &[&str] = &[
    "color",
    "font-family",
    "font-size",
    "font-style",
    "line-height",
    "text-align",
];

/// Properties real CSS inherits that don't have a dedicated
/// [`ComputedStyle`] field (unlike `color`/`font-family`/etc. above) --
/// handled generically by copying the parent's [`ComputedStyle::other`]
/// entry when the element itself doesn't set one, rather than adding a
/// bespoke field + fallback arm per property the way the others need.
const OTHER_INHERITED_PROPERTIES: &[&str] = &[
    "font-weight",
    "font-variant",
    "font-kerning",
    "font-variant-ligatures",
    "font-variant-caps",
    "font-variant-alternates",
    "font-variant-numeric",
    "font-variant-east-asian",
    "font-variant-position",
    "font-feature-settings",
    "text-spacing-trim",
    "font-stretch",
    "font-variation-settings",
    "font-optical-sizing",
    "font-synthesis",
    "font-synthesis-weight",
    "font-synthesis-style",
    "font-synthesis-small-caps",
    "-blueice-oblique-angle",
    "letter-spacing",
    "word-spacing",
    "text-transform",
    "text-indent",
    "text-align-last",
    "hanging-punctuation",
    "writing-mode",
    "text-orientation",
    "text-shadow",
    "text-rendering",
    "white-space",
    "word-break",
    "overflow-wrap",
    "word-wrap",
    "hyphens",
    "tab-size",
    "direction",
    "visibility",
    "cursor",
    "pointer-events",
    "list-style-type",
    "list-style-position",
    "list-style-image",
    "quotes",
    "border-collapse",
    "border-spacing",
    "caption-side",
    "empty-cells",
    "color-scheme",
    "fill",
    "stroke",
    "-webkit-text-size-adjust",
    "-webkit-font-smoothing",
];

/// The absolute-size keywords (CSS Fonts 4), in CSS pixels, at the default
/// medium of 16px.
fn font_size_keyword(word: &str) -> Option<f64> {
    Some(match word {
        "xx-small" => 9.0,
        "x-small" => 10.0,
        "small" => 13.0,
        "medium" => 16.0,
        "large" => 18.0,
        "x-large" => 24.0,
        "xx-large" => 32.0,
        "xxx-large" => 48.0,
        _ => return None,
    })
}

fn resolve_font_size(value: &Value, ctx: &LengthContext) -> Option<f64> {
    match value {
        Value::Keyword(word) if word == "smaller" => Some(ctx.font_size / 1.2),
        Value::Keyword(word) if word == "larger" => Some(ctx.font_size * 1.2),
        Value::Keyword(word) => font_size_keyword(word),
        // A percentage of the parent's font size, like `em`.
        other => other.to_px(ctx).filter(|px| *px >= 0.0),
    }
}

fn resolve_color(value: &Value, inherited_color: Color) -> Option<Color> {
    match value {
        Value::Color(Color::CurrentColor) => Some(inherited_color),
        Value::Color(c) => Some(*c),
        _ => None,
    }
}

struct Matched<'a> {
    origin: Origin,
    /// The rule's cascade layer, by order of first mention; `None` when unlayered.
    layer: Option<u32>,
    specificity: Specificity,
    source_order: usize,
    declaration: &'a Declaration,
}

/// The viewport `vw`/`vh` resolve against when a caller does not supply one.
const DEFAULT_VIEWPORT: (f64, f64) = (1280.0, 720.0);

/// Cascades `stylesheets` (in ascending origin precedence) against
/// every element in `doc`, returning each element [`NodeId`]'s computed
/// style. Non-element nodes (the document node, text nodes) never
/// appear in the returned map. Viewport units resolve against a 1280x720
/// viewport; use [`cascade_with_viewport`] to supply the real one.
pub fn cascade(
    doc: &Document,
    stylesheets: &[(Origin, &[Rule])],
) -> HashMap<NodeId, ComputedStyle> {
    cascade_with_viewport(doc, stylesheets, DEFAULT_VIEWPORT.0, DEFAULT_VIEWPORT.1)
}

/// [`cascade`] with the viewport that `vw`/`vh`/`vmin`/`vmax` font sizes and
/// custom-property-fed values resolve against.
pub fn cascade_with_viewport(
    doc: &Document,
    stylesheets: &[(Origin, &[Rule])],
    viewport_width: f64,
    viewport_height: f64,
) -> HashMap<NodeId, ComputedStyle> {
    cascade_with_containers(
        doc,
        stylesheets,
        viewport_width,
        viewport_height,
        &ContainerSizes::new(),
    )
}

/// The content-box size (width, height) of each query container, by element, as the last
/// layout measured it.
pub type ContainerSizes = HashMap<NodeId, (f64, f64)>;

/// [`cascade_with_viewport`] that also knows how big the page's query containers are
/// (`container-type`): `@container` rules apply, and `cq*` units resolve, against those
/// sizes. A container missing from `containers` has no known size yet, so a query against
/// it does not hold and its units fall back to the viewport. The caller measures layout,
/// passes the sizes back in, and repeats until they stop changing.
pub fn cascade_with_containers(
    doc: &Document,
    stylesheets: &[(Origin, &[Rule])],
    viewport_width: f64,
    viewport_height: f64,
    containers: &ContainerSizes,
) -> HashMap<NodeId, ComputedStyle> {
    // Quirks mode adds the UA rules that old pages were written against.
    let quirks = doc.quirks_mode().then(|| parse(QUIRKS_STYLESHEET_SOURCE));
    let mut with_quirks: Vec<(Origin, &[Rule])> = stylesheets.to_vec();
    if let Some(quirks) = &quirks {
        let at = with_quirks
            .iter()
            .rposition(|(o, _)| *o == Origin::Ua)
            .map_or(0, |i| i + 1);
        with_quirks.insert(at, (Origin::Ua, quirks));
    }
    let index = RuleIndex::build(&with_quirks);
    let mut styles = HashMap::new();
    let environment = Environment {
        viewport_width,
        viewport_height,
        containers,
    };
    cascade_subtree(
        doc,
        doc.root(),
        &index,
        &environment,
        None,
        16.0,
        &None,
        &mut styles,
    );
    styles
}

#[derive(Clone, Copy)]
struct Environment<'a> {
    viewport_width: f64,
    viewport_height: f64,
    containers: &'a ContainerSizes,
}

/// A query container above the element being styled, nearest first through `parent`.
struct ContainerLink {
    names: Vec<String>,
    /// `container-type: size`: the block axis can be queried too.
    block: bool,
    size: Option<(f64, f64)>,
    parent: ContainerChain,
}

type ContainerChain = Option<std::rc::Rc<ContainerLink>>;

/// `chain` with `node`'s own container (when its style makes it one) in front.
fn extend_chain(
    chain: &ContainerChain,
    node: NodeId,
    style: &ComputedStyle,
    environment: &Environment<'_>,
) -> ContainerChain {
    let block = match style.other.get("container-type") {
        Some(Value::Keyword(k)) if k == "size" => true,
        Some(Value::Keyword(k)) if k == "inline-size" => false,
        _ => return chain.clone(),
    };
    let names = match style.other.get("container-name") {
        Some(Value::Keyword(k)) if k != "none" => vec![k.clone()],
        Some(Value::List(list)) => list
            .iter()
            .filter_map(|v| match v {
                Value::Keyword(k) => Some(k.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Some(std::rc::Rc::new(ContainerLink {
        names,
        block,
        size: environment.containers.get(&node).copied(),
        parent: chain.clone(),
    }))
}

/// Whether `query` holds for the nearest container above that it can ask: one with a
/// matching name (when it names one) and the axis it queries.
fn container_query_holds(query: &crate::parser::ContainerQuery, chain: &ContainerChain) -> bool {
    let mut link = chain.as_deref();
    while let Some(candidate) = link {
        let named = query.name.as_ref().is_none_or(|wanted| {
            candidate
                .names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(wanted))
        });
        if named && (candidate.block || !query.needs_block) {
            return match candidate.size {
                Some((width, height)) => {
                    crate::media::matches_container_condition(&query.condition, width, height)
                }
                None => false,
            };
        }
        link = candidate.parent.as_deref();
    }
    false
}

/// Replaces the container query units in `value` with pixels of the nearest container that
/// has the axis (inline for `cqw`/`cqi`, block for `cqh`/`cqb`, each independently for
/// `cqmin`/`cqmax`). A unit with no such container takes the viewport's side instead.
fn resolve_container_units(
    value: &mut Value,
    chain: &ContainerChain,
    environment: &Environment<'_>,
) {
    use crate::value::{viewport_units, Length};
    let axis = |block: bool| -> Option<f64> {
        let mut link = chain.as_deref();
        while let Some(candidate) = link {
            if let (Some((w, h)), true) = (candidate.size, candidate.block || !block) {
                return Some(if block { h } else { w });
            }
            link = candidate.parent.as_deref();
        }
        None
    };
    let mut resolve = |length: &mut Length| {
        let (n, side) = match *length {
            Length::Cqw(n) | Length::Cqi(n) => {
                (n, Some(axis(false).unwrap_or(environment.viewport_width)))
            }
            Length::Cqh(n) | Length::Cqb(n) => {
                (n, Some(axis(true).unwrap_or(environment.viewport_height)))
            }
            Length::Cqmin(n) | Length::Cqmax(n) => {
                let inline = axis(false).unwrap_or(environment.viewport_width);
                let block = axis(true).unwrap_or(environment.viewport_height);
                let smaller = matches!(length, Length::Cqmin(_));
                (
                    n,
                    Some(if smaller {
                        inline.min(block)
                    } else {
                        inline.max(block)
                    }),
                )
            }
            _ => return,
        };
        if let Some(side) = side {
            *length = Length::Px(viewport_units(n, side));
        }
    };
    match value {
        Value::Length(length) => resolve(length),
        Value::List(items) => {
            for item in items {
                resolve_container_units(item, chain, environment);
            }
        }
        Value::Calc(calc) => calc.map_lengths(&mut resolve),
        _ => {}
    }
}

/// Every rule once, with the buckets that find the rules that can match an
/// element without testing them all: by the id, a class or the type its
/// rightmost compound requires, plus the rules that require none.
struct RuleIndex<'a> {
    rules: Vec<IndexedRule<'a>>,
    by_id: HashMap<&'a str, Vec<u32>>,
    by_class: HashMap<&'a str, Vec<u32>>,
    by_type: HashMap<&'a str, Vec<u32>>,
    universal: Vec<u32>,
    /// How the rules look at siblings, for restyling only what a change can reach.
    structure: incremental::StructureUse,
}

struct IndexedRule<'a> {
    origin: Origin,
    source_order: usize,
    /// The place of the rule's cascade layer in the layer order (first mention first); `None`
    /// for an unlayered rule.
    layer: Option<u32>,
    rule: &'a Rule,
}

impl<'a> RuleIndex<'a> {
    fn build(stylesheets: &'a [(Origin, &'a [Rule])]) -> Self {
        let mut index = RuleIndex {
            rules: Vec::new(),
            by_id: HashMap::new(),
            by_class: HashMap::new(),
            by_type: HashMap::new(),
            universal: Vec::new(),
            structure: Default::default(),
        };
        // Layers are ordered by where they are first named, across every sheet.
        let mut layer_order: HashMap<&'a str, u32> = HashMap::new();
        for (origin, rules) in stylesheets {
            for (source_order, rule) in rules.iter().enumerate() {
                let id = index.rules.len() as u32;
                let layer = rule.layer.as_deref().map(|name| {
                    let next = layer_order.len() as u32;
                    *layer_order.entry(name).or_insert(next)
                });
                index.rules.push(IndexedRule {
                    origin: *origin,
                    source_order,
                    layer,
                    rule,
                });
                for selector in &rule.selectors {
                    index.structure.scan(selector);
                }
                let mut keys: Vec<SelectorKey<'a>> =
                    rule.selectors.iter().map(|s| s.key()).collect();
                keys.dedup();
                for key in keys {
                    let bucket = match key {
                        SelectorKey::Id(name) => index.by_id.entry(name).or_default(),
                        SelectorKey::Class(name) => index.by_class.entry(name).or_default(),
                        SelectorKey::Type(name) => index.by_type.entry(name).or_default(),
                        SelectorKey::Universal => &mut index.universal,
                    };
                    if bucket.last() != Some(&id) {
                        bucket.push(id);
                    }
                }
            }
        }
        index
    }

    /// The rule ids that might match `node`, ascending and without repeats.
    fn candidates(&self, doc: &Document, node: NodeId) -> Vec<u32> {
        let NodeData::Element {
            tag_name,
            attributes,
        } = doc.data(node)
        else {
            return Vec::new();
        };
        let mut found: Vec<u32> = self.universal.clone();
        if let Some(rules) = self.by_type.get(tag_name.as_str()) {
            found.extend(rules);
        }
        for (name, value) in attributes {
            if name == "id" {
                if let Some(rules) = self.by_id.get(value.as_str()) {
                    found.extend(rules);
                }
            } else if name == "class" {
                for class in value.split_whitespace() {
                    if let Some(rules) = self.by_class.get(class) {
                        found.extend(rules);
                    }
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

#[allow(clippy::too_many_arguments)]
fn cascade_subtree(
    doc: &Document,
    node: NodeId,
    index: &RuleIndex<'_>,
    environment: &Environment<'_>,
    parent_style: Option<&ComputedStyle>,
    root_font_size: f64,
    chain: &ContainerChain,
    styles: &mut HashMap<NodeId, ComputedStyle>,
) {
    let is_element = matches!(doc.data(node), NodeData::Element { .. });
    let mut child_root_font_size = root_font_size;
    let mut own_chain = chain.clone();
    let own_style = if is_element {
        let style = compute_style_for(
            doc,
            node,
            index,
            environment,
            parent_style,
            root_font_size,
            None,
            chain,
        )
        .expect("an element always has a style");
        if doc.parent(node) == Some(doc.root()) {
            child_root_font_size = style.font_size_px;
        }
        own_chain = extend_chain(chain, node, &style, environment);
        // `::before` / `::after` get a style of their own, under ids no DOM
        // node has, when a rule gives them `content`.
        for which in [PseudoElement::Before, PseudoElement::After] {
            if let Some(pseudo) = compute_style_for(
                doc,
                node,
                index,
                environment,
                Some(&style),
                root_font_size,
                Some(which),
                &own_chain,
            ) {
                if matches!(pseudo.other.get("content"), Some(Value::Unparsed(_))) {
                    styles.insert(pseudo_node_id(node, which), pseudo);
                }
            }
        }
        styles.insert(node, style.clone());
        Some(style)
    } else {
        parent_style.cloned()
    };

    for child in doc.composed_children(node) {
        cascade_subtree(
            doc,
            child,
            index,
            environment,
            own_style.as_ref(),
            child_root_font_size,
            &own_chain,
            styles,
        );
    }
}

fn inline_style_declarations(doc: &Document, node: NodeId) -> Vec<Declaration> {
    let NodeData::Element { attributes, .. } = doc.data(node) else {
        return Vec::new();
    };
    let Some((_, style_attr)) = attributes.iter().find(|(k, _)| k == "style") else {
        return Vec::new();
    };
    crate::parser::parse_declarations(&crate::tokenizer::tokenize(style_attr))
}

/// The parent's value for `property`, as the specified value `inherit` stands
/// for, or `None` when the parent has none (the property's initial value).
fn parent_value(parent: &ComputedStyle, property: &str) -> Option<Value> {
    let keyword = |text: &Option<String>| text.clone().map(Value::Keyword);
    match property {
        "font-size" => Some(Value::Length(crate::value::Length::Px(parent.font_size_px))),
        "color" => Some(Value::Color(parent.color)),
        "display" => Some(Value::Keyword(parent.display.clone())),
        "font-family" => keyword(&parent.font_family),
        "font-style" => keyword(&parent.font_style),
        "text-align" => keyword(&parent.text_align),
        "line-height" => parent.line_height.clone(),
        other => parent.other.get(other).cloned(),
    }
}

fn is_inherited(property: &str) -> bool {
    INHERITED_PROPERTIES.contains(&property) || OTHER_INHERITED_PROPERTIES.contains(&property)
}

#[allow(clippy::too_many_arguments)]
fn compute_style_for(
    doc: &Document,
    node: NodeId,
    index: &RuleIndex<'_>,
    environment: &Environment<'_>,
    parent_style: Option<&ComputedStyle>,
    root_font_size: f64,
    pseudo: Option<PseudoElement>,
    chain: &ContainerChain,
) -> Option<ComputedStyle> {
    let mut matched: Vec<Matched> = Vec::new();
    for rule_id in index.candidates(doc, node) {
        let indexed = &index.rules[rule_id as usize];
        // A shadow tree's own styles reach that tree and its host, not the document around it.
        if let Some(scope) = indexed.rule.scope {
            if doc.tree_root(node) != scope && doc.shadow_root(node) != Some(scope) {
                continue;
            }
        }
        if !indexed
            .rule
            .containers
            .iter()
            .all(|query| container_query_holds(query, chain))
        {
            continue;
        }
        let best_specificity = indexed
            .rule
            .selectors
            .iter()
            .filter(|s| match pseudo {
                None => {
                    matches(doc, node, s)
                        // The host answers its own shadow tree's rules only through `:host`.
                        && indexed.rule.scope.is_none_or(|scope| {
                            doc.tree_root(node) == scope
                                || s.compounds.iter().any(|c| {
                                    c.simple_selectors
                                        .iter()
                                        .any(|x| matches!(x, crate::selector::SimpleSelector::Pseudo(crate::selector::PseudoClass::Host(_))))
                                })
                        })
                }
                Some(which) => {
                    s.pseudo_element() == Some(which) && matches_pseudo_element(doc, node, s)
                }
            })
            .map(specificity)
            .max();
        let Some(spec) = best_specificity else {
            continue;
        };
        for decl in &indexed.rule.declarations {
            matched.push(Matched {
                origin: indexed.origin,
                layer: indexed.layer,
                specificity: spec,
                source_order: indexed.source_order,
                declaration: decl,
            });
        }
    }

    // Presentational attributes (`align`, `bgcolor`...): author declarations of specificity
    // zero, placed before every rule so the stable sort below leaves each of them beaten by
    // any rule of the same origin and weight.
    let hint_declarations = if pseudo.is_some() {
        Vec::new()
    } else {
        crate::presentational::hints(doc, node)
    };
    for (i, decl) in hint_declarations.iter().enumerate() {
        matched.insert(
            i,
            Matched {
                origin: Origin::Author,
                layer: None,
                specificity: (0, 0, 0),
                source_order: 0,
                declaration: decl,
            },
        );
    }

    // Inline `style="..."` (plan §"MVP CSS scope": part of the Author
    // origin, same as a `<style>` sheet). Per spec it beats *any*
    // selector-based author rule regardless of specificity, but is
    // still beaten by an `!important` declaration from any origin --
    // achieved here by giving it a specificity no real selector can
    // reach, rather than a new sort-key tier.
    if pseudo.is_some() && matched.is_empty() {
        return None;
    }
    let inline_declarations = if pseudo.is_some() {
        Vec::new()
    } else {
        inline_style_declarations(doc, node)
    };
    for decl in &inline_declarations {
        matched.push(Matched {
            origin: Origin::Author,
            layer: None,
            specificity: (u32::MAX, 0, 0),
            source_order: usize::MAX,
            declaration: decl,
        });
    }

    // `!important` fully reverses origin precedence (module docs above):
    // within the `important` bucket, UA must outrank Author, the exact
    // opposite of the normal (non-important) bucket. `Origin`'s own
    // `Ord` only ever encodes the normal direction (`Ua < Author`), so
    // it can't be used directly here -- flip it specifically when
    // `important` is true, rather than relying on `m.origin` sorting
    // consistently across both buckets (it can't, by definition of what
    // "reverses" means).
    matched.sort_by_key(|m| {
        let origin_rank = m.origin as u8;
        let effective_origin_rank = if m.declaration.important {
            1 - origin_rank
        } else {
            origin_rank
        };
        // Layers: a normal declaration in a later layer wins and an unlayered one beats every
        // layer; `!important` reverses that (an earlier layer wins, unlayered is weakest).
        // Element-attached styles (`style=""`) sit above the layers either way.
        let attached = m.specificity.0 == u32::MAX;
        let layer_rank = match (m.layer, m.declaration.important) {
            _ if attached => u32::MAX,
            (None, false) => u32::MAX - 1,
            (Some(order), false) => order,
            (None, true) => 0,
            (Some(order), true) => u32::MAX - 1 - order,
        };
        (
            m.declaration.important,
            effective_origin_rank,
            layer_rank,
            m.specificity,
            m.source_order,
        )
    });

    let default = ComputedStyle::initial();
    let parent = parent_style.unwrap_or(&default);

    // Custom properties first: every `var()` below reads the finished set.
    let mut own_custom: HashMap<String, Vec<crate::tokenizer::Token>> = HashMap::new();
    for m in &matched {
        if m.declaration.property.starts_with("--") {
            if let Value::Unparsed(tokens) = &m.declaration.value {
                own_custom.insert(m.declaration.property.clone(), tokens.clone());
            }
        }
    }
    let custom = crate::vars::resolve(&parent.custom, own_custom);

    // Winning value per property, later (higher precedence) declarations
    // overriding earlier ones. A `var()` declaration is substituted and then
    // parsed here -- a shorthand may expand to several longhands -- and is
    // dropped entirely when a reference cannot be satisfied.
    // The direction flow-relative properties resolve against: the winning `direction`
    // declaration, or the parent's.
    let rtl = match matched
        .iter()
        .rev()
        .find(|m| m.declaration.property == "direction")
        .map(|m| &m.declaration.value)
    {
        Some(Value::Keyword(k)) if k == "rtl" => true,
        Some(Value::Keyword(k)) if k == "ltr" => false,
        _ => matches!(parent.other.get("direction"), Some(Value::Keyword(k)) if k == "rtl"),
    };
    let mut winners: HashMap<String, Value> = HashMap::new();
    for m in &matched {
        let property = m.declaration.property.as_str();
        if property.starts_with("--") {
            continue;
        }
        match &m.declaration.value {
            Value::Unparsed(tokens) => {
                let Some(substituted) = crate::vars::substitute(tokens, &custom) else {
                    continue;
                };
                let longhands = if crate::parser::is_direction_relative(property) {
                    crate::parser::expand_logical_inline(property, &substituted, rtl)
                } else {
                    crate::parser::expand_property(property, &substituted)
                };
                for (longhand, value) in longhands {
                    winners.insert(longhand, value);
                }
            }
            value => {
                winners.insert(property.to_string(), value.clone());
            }
        }
    }

    // CSS-wide keywords: `inherit`, `initial`, `unset` (and `revert`, which
    // with no user origin behaves like `unset`).
    let wide: Vec<(String, String)> = winners
        .iter()
        .filter_map(|(property, value)| match value {
            Value::Keyword(k)
                if matches!(k.as_str(), "inherit" | "initial" | "unset" | "revert") =>
            {
                Some((property.clone(), k.clone()))
            }
            _ => None,
        })
        .collect();
    // Properties explicitly returned to their initial value must not pick the
    // parent's value back up through ordinary inheritance below.
    let mut reset: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (property, keyword) in wide {
        let inherit = keyword == "inherit" || (keyword != "initial" && is_inherited(&property));
        match inherit.then(|| parent_value(parent, &property)).flatten() {
            Some(value) => {
                winners.insert(property, value);
            }
            None => {
                winners.remove(&property);
                reset.insert(property);
            }
        }
    }

    for value in winners.values_mut() {
        resolve_container_units(value, chain, environment);
    }

    let mut style = ComputedStyle::initial();
    style.custom = custom;

    let font_context = LengthContext {
        zero_advance: 0.0,
        font_size: parent.font_size_px,
        root_font_size,
        viewport_width: environment.viewport_width,
        viewport_height: environment.viewport_height,
        percent_base: parent.font_size_px,
    };
    style.font_size_px = winners
        .get("font-size")
        .and_then(|v| resolve_font_size(v, &font_context))
        .unwrap_or(parent.font_size_px);

    style.color = winners
        .get("color")
        .and_then(|v| resolve_color(v, parent.color))
        .unwrap_or(parent.color);

    style.display = winners
        .get("display")
        .and_then(|v| {
            if let Value::Keyword(k) = v {
                Some(k.clone())
            } else {
                None
            }
        })
        .unwrap_or_else(|| default.display.clone());

    let inherited_keyword = |property: &str, fallback: &Option<String>| {
        winners
            .get(property)
            .and_then(|v| {
                if let Value::Keyword(k) = v {
                    Some(k.clone())
                } else {
                    None
                }
            })
            // `initial` returns the property to its initial value, not to the parent's.
            .or_else(|| {
                (!reset.contains(property))
                    .then(|| fallback.clone())
                    .flatten()
            })
    };
    style.font_family = inherited_keyword("font-family", &parent.font_family);
    style.font_style = inherited_keyword("font-style", &parent.font_style);
    // `oblique <angle>` is more than a keyword: the angle goes on in `other`.
    let oblique_angle = match winners.get("font-style") {
        Some(Value::Unparsed(tokens)) => {
            let angle = oblique_angle(tokens);
            if angle.is_some() {
                style.font_style = Some("oblique".to_string());
            }
            Some(angle)
        }
        Some(_) => Some(None),
        None => None,
    };
    style.text_align = inherited_keyword("text-align", &parent.text_align);

    // A length (`1.5em`, `150%`) is worked out against this element's own font size and
    // inherited as pixels; a bare number stays a factor of each descendant's size.
    style.line_height = match winners.get("line-height") {
        Some(Value::Length(crate::value::Length::Em(n))) => Some(Value::Length(
            crate::value::Length::Px(n * style.font_size_px),
        )),
        Some(Value::Length(crate::value::Length::Rem(n))) => {
            Some(Value::Length(crate::value::Length::Px(n * root_font_size)))
        }
        Some(Value::Percentage(p)) => Some(Value::Length(crate::value::Length::Px(
            p / 100.0 * style.font_size_px,
        ))),
        Some(other) => Some(other.clone()),
        None => parent.line_height.clone(),
    };

    for (prop, value) in &winners {
        let prop = prop.as_str();
        if INHERITED_PROPERTIES.contains(&prop) || prop == "display" {
            continue;
        }
        // currentColor can appear on any color-valued property
        // (background-color, border-*-color, ...), not just `color`
        // itself -- resolve it here against the color already computed
        // above, rather than leaving it unresolved in `other`.
        let resolved = match value {
            Value::Color(Color::CurrentColor) => Value::Color(style.color),
            other => other.clone(),
        };
        style.other.insert(prop.to_string(), resolved);
    }
    for prop in OTHER_INHERITED_PROPERTIES {
        if !style.other.contains_key(*prop) && !reset.contains(*prop) {
            if let Some(v) = parent.other.get(*prop) {
                style.other.insert(prop.to_string(), v.clone());
            }
        }
    }

    match oblique_angle {
        Some(Some(angle)) => {
            style
                .other
                .insert("-blueice-oblique-angle".to_string(), Value::Number(angle));
        }
        Some(None) => {
            style.other.remove("-blueice-oblique-angle");
        }
        None => {}
    }
    // A form control is never plain `inline`: it is a box of its own.
    if pseudo.is_none()
        && style.display == "inline"
        && matches!(doc.data(node), NodeData::Element { tag_name, .. } if matches!(tag_name.as_str(), "button" | "input" | "select" | "textarea"))
    {
        style.display = "inline-block".to_string();
    }
    // A comment node (kept for scripts that read Lit's markers) draws nothing.
    if matches!(doc.data(node), NodeData::Element { tag_name, .. } if tag_name == "#comment") {
        style.display = "none".to_string();
    }
    Some(style)
}

/// The angle in degrees of `oblique <angle>` (tokens of a `font-style` value).
fn oblique_angle(tokens: &[crate::tokenizer::Token]) -> Option<f64> {
    use crate::tokenizer::Token;
    let words: Vec<&Token> = tokens
        .iter()
        .filter(|t| !matches!(t, Token::Whitespace))
        .collect();
    match words.as_slice() {
        [Token::Ident(word), Token::Dimension(n, unit)] if word.eq_ignore_ascii_case("oblique") => {
            let degrees = match unit.to_ascii_lowercase().as_str() {
                "deg" => *n,
                "grad" => n * 0.9,
                "rad" => n.to_degrees(),
                "turn" => n * 360.0,
                _ => return None,
            };
            Some(degrees.clamp(-90.0, 90.0))
        }
        _ => None,
    }
}

/// The id under which a node's generated `::before` / `::after` box is
/// styled: no DOM node ever has one (the top bits are set).
pub fn pseudo_node_id(node: NodeId, which: PseudoElement) -> NodeId {
    NodeId::from_u64(PSEUDO_BIT | (node.as_u64() << 1) | u64::from(which == PseudoElement::After))
}

/// The id of the text a pseudo-element's `content` generates.
pub fn pseudo_text_node_id(pseudo: NodeId) -> NodeId {
    NodeId::from_u64(pseudo.as_u64() | PSEUDO_TEXT_BIT)
}

const PSEUDO_BIT: u64 = 1 << 62;
const PSEUDO_TEXT_BIT: u64 = 1 << 61;

/// Whether `id` names a generated pseudo-element box or its text.
pub fn is_pseudo_node(id: NodeId) -> bool {
    id.as_u64() & PSEUDO_BIT != 0
}

/// The element that generated pseudo-element `id` (or its text).
pub fn pseudo_owner(id: NodeId) -> NodeId {
    NodeId::from_u64((id.as_u64() & !(PSEUDO_BIT | PSEUDO_TEXT_BIT)) >> 1)
}

/// The pseudo-element side of `id`.
pub fn pseudo_kind(id: NodeId) -> PseudoElement {
    if id.as_u64() & 1 == 1 {
        PseudoElement::After
    } else {
        PseudoElement::Before
    }
}

/// A built-in default stylesheet giving the Phase 2 HTML element list
/// sensible `display` values and a handful of typographic defaults
/// (headings, bold/italic text-level elements) -- expressed as ordinary
/// CSS text, parsed through the same parser as an author stylesheet,
/// rather than a separate hardcoded Rust representation. Table-related
/// elements get `display: block` (see `phase-2-mvp-scope/PLAN.md`:
/// table layout itself is deferred, so there's no `table`/`table-row`/
/// `table-cell` display value for them to use yet).
pub const UA_STYLESHEET_SOURCE: &str = r#"
/* Display types, after the HTML Standard's "Rendering" section. */
html, body, div, p, ul, ol, li, section, article, header, footer, nav,
main, aside, figure, figcaption, blockquote, pre, form, fieldset, legend,
address, hgroup, details, summary, dialog, dl, dt, dd, menu, center,
h1, h2, h3, h4, h5, h6, hr, search, optgroup {
  display: block;
}
li { display: list-item; }
table { display: table; border-spacing: 2px; box-sizing: border-box; }
center { text-align: -webkit-center; }
caption { display: table-caption; text-align: center; }
thead { display: table-header-group; }
tbody { display: table-row-group; }
tfoot { display: table-footer-group; }
tr { display: table-row; }
td, th { display: table-cell; padding: 1px; vertical-align: inherit; }
col, colgroup { display: table-column; }
thead, tbody, tfoot, tr { vertical-align: middle; }
th { text-align: center; }
button, input, select, textarea {
  display: inline-block;
  /* WebKit's `font: -webkit-small-control`: a form control does not take its parent's font. */
  font-family: system-ui;
  font-size: 11px;
  font-weight: 400;
  font-style: normal;
  line-height: normal;
}
/* The MVP block algorithm deliberately treats inline-block as a block box.
 * Give editable inputs a visible, stable control box within that model so a
 * value written through the AI action path is observable in the same frame as
 * the rest of the page. This is a narrow text-input default, not an attempt
 * to reproduce platform-native form controls. */
input, textarea, select {
  box-sizing: content-box;
  /* Safari's text field: 20 characters of the control font at 11px is 141.9px of content. */
  width: 12.894em;
  height: auto;
  padding: 2px 5px;
  border: 2px solid #d4d4d4;
  background-color: #ffffff;
}
textarea { width: 14.27em; height: 2.3636em; padding: 2px 5px; border-width: 1px; }
/* A text field is as wide as its `size` characters of its font (layout works that out), with
 * padding of a quarter and a half em, in whole pixels. */
input:not([type]), input[type=""], input[type="text"], input[type="search"], input[type="email"],
input[type="url"], input[type="tel"], input[type="password"] { width: auto; padding: 0.25em 0.5em; }
/* A drop-down is as wide as its longest option (layout reads the labels) and one line tall, not a text field's size. */
select { box-sizing: border-box; width: auto; height: auto; padding: 0; border: 1px solid #444444; }
/* A closed disclosure widget shows only its summary. */
details:not([open]) > :not(summary) { display: none; }
/* A slot draws what is assigned to it, with no box of its own. */
slot { display: contents; }
/* A dialog that is not open takes no part in the page. */
dialog:not([open]) { display: none; }
/* A push button is as wide as its caption (the layout reads the label), not the width of a
 * text field. */
input[type="submit"], input[type="button"], input[type="reset"], button {
  box-sizing: border-box;
}
input[type="submit"], input[type="button"], input[type="reset"] {
  width: auto;
  padding: 1px 6px;
}
/* A push button: Safari draws it natively (a pale rounded frame); this is the same size, a 2px frame. */
button {
  padding: 0 6px 1px;
  border: 2px solid #d4d4d4;
  background-color: #ffffff;
}
button, input[type="submit"], input[type="button"], input[type="reset"] {
  border-radius: 5px;
  text-align: center;
}
/* Safari: a 12px box, no padding or border, 3px above and below. */
input[type="checkbox"], input[type="radio"] { box-sizing: border-box; width: 12px; height: 12px; padding: 0; border: 0; margin: 3px 3px 3px 4px; }
input[type="range"] { width: 12em; height: 1.5em; padding: 0; border: 0; }
[hidden], input[type="hidden"] { display: none; }
area, base, basefont, datalist, head, link, meta, noembed, noframes, param,
rp, script, style, template, title {
  display: none;
}
/* Text-level semantics. */
b, strong, th { font-weight: bold; }
i, em, cite, dfn, var, address { font-style: italic; }
u, ins { text-decoration: underline; }
s, strike, del { text-decoration: line-through; }
a:link { color: #0000ee; text-decoration: underline; }
small { font-size: 0.83em; }
big { font-size: 1.17em; }
sub { font-size: 0.83em; vertical-align: sub; }
sup { font-size: 0.83em; vertical-align: super; }
code, kbd, samp, tt, pre, textarea { font-family: monospace; }
pre { white-space: pre; }
th { text-align: center; }
/* Flow content. */
body { margin: 8px; }
p, blockquote, figure, dl, menu, ul, ol, pre { margin-top: 1em; margin-bottom: 1em; }
blockquote, figure { margin-left: 40px; margin-right: 40px; }
dd { margin-inline-start: 40px; }
ul, ol, menu { padding-inline-start: 40px; }
ul, menu { list-style-type: disc; }
ol { list-style-type: decimal; }
ul ul, ol ul { list-style-type: circle; }
ul ul ul, ol ul ul, ul ol ul, ol ol ul { list-style-type: square; }
ul ul, ul ol, ol ul, ol ol { margin-top: 0; margin-bottom: 0; }
hr { margin: 0.5em auto; border: 1px solid #9a9a9a; height: 0; overflow: hidden; }
fieldset { margin: 0 2px; padding: 0.35em 0.75em 0.625em; border: 2px solid #c0c0c0; }
h1 { font-size: 2em; font-weight: bold; margin-top: 0.67em; margin-bottom: 0.67em; }
h2 { font-size: 1.5em; font-weight: bold; margin-top: 0.83em; margin-bottom: 0.83em; }
h3 { font-size: 1.17em; font-weight: bold; margin-top: 1em; margin-bottom: 1em; }
h4 { font-size: 1em; font-weight: bold; margin-top: 1.33em; margin-bottom: 1.33em; }
h5 { font-size: 0.83em; font-weight: bold; margin-top: 1.67em; margin-bottom: 1.67em; }
h6 { font-size: 0.67em; font-weight: bold; margin-top: 2.33em; margin-bottom: 2.33em; }
/* Directionality, after the HTML Standard's "Bidirectional text" rendering rules. */
[dir=ltr] { direction: ltr; unicode-bidi: isolate; }
[dir=rtl] { direction: rtl; unicode-bidi: isolate; }
[dir=auto] { unicode-bidi: isolate; }
bdi, output { unicode-bidi: isolate; }
bdo { unicode-bidi: bidi-override; }
bdo[dir] { unicode-bidi: isolate-override; }
textarea[dir=auto], pre[dir=auto] { unicode-bidi: plaintext; }
/* Form controls and their text always run horizontally. */
button, input, select, textarea { writing-mode: horizontal-tb; }
"#;

/// What a quirks-mode document adds to the UA stylesheet: a table does not inherit the text
/// properties of what surrounds it (the "tables inherit" quirk), so a `<center>`/`text-align` on an
/// ancestor does not reach its cells' text.
const QUIRKS_STYLESHEET_SOURCE: &str = "table { text-align: initial; line-height: normal; white-space: normal; font-weight: normal; font-style: normal; font-variant: normal; } form { margin-bottom: 1em; }";

pub fn ua_stylesheet() -> Vec<Rule> {
    parse(UA_STYLESHEET_SOURCE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Length;

    fn elem(doc: &mut Document, parent: NodeId, tag: &str, attrs: &[(&str, &str)]) -> NodeId {
        let id = doc.create_node(NodeData::Element {
            tag_name: tag.to_string(),
            attributes: attrs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        });
        doc.append_child(parent, id);
        id
    }

    #[test]
    fn an_unlayered_rule_beats_a_layered_one_whatever_the_order_or_specificity() {
        // github.com: primer's `@layer primer-brand { .fullWidth { width: 100% } }` is linked
        // before the page's own sheet, and loses to it though the page's rule is plainer.
        let mut doc = Document::new();
        let root = doc.root();
        let p = elem(&mut doc, root, "p", &[("id", "x"), ("class", "a")]);
        for css in [
            "@layer base { #x { color: red } } .a { color: blue }",
            ".a { color: blue } @layer base { #x { color: red } }",
        ] {
            let sheet = parse(css);
            let styles = cascade(&doc, &[(Origin::Author, &sheet)]);
            assert_eq!(styles[&p].color, Color::Rgba(0, 0, 255, 255), "{css}");
        }
    }

    #[test]
    fn a_later_layer_beats_an_earlier_one_and_important_reverses_that() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = elem(&mut doc, root, "p", &[("id", "x")]);
        let red = Color::Rgba(255, 0, 0, 255);
        let blue = Color::Rgba(0, 0, 255, 255);
        let check = |css: &str, want: Color| {
            let sheet = parse(css);
            let styles = cascade(&doc, &[(Origin::Author, &sheet)]);
            assert_eq!(styles[&p].color, want, "{css}");
        };
        // declared order is the layer order, even when a layer's rules come later
        check(
            "@layer a, b; @layer b { p { color: blue } } @layer a { #x { color: red } }",
            blue,
        );
        check(
            "@layer b { p { color: blue } } @layer a { p { color: red } }",
            red,
        );
        // a layer reopened keeps its first place
        check("@layer a { p { color: red } } @layer b { p { color: blue } } @layer a { p { color: red } }", blue);
        // important: the earlier layer wins, and layered beats unlayered
        check("@layer a, b; @layer a { p { color: red !important } } @layer b { p { color: blue !important } }", red);
        check(
            "@layer a { p { color: red !important } } p { color: blue !important }",
            red,
        );
        // nested and anonymous layers
        check(
            "@layer outer { @layer inner { p { color: red } } } p { color: blue }",
            blue,
        );
        check(
            "@layer { p { color: red } } @layer { p { color: blue } }",
            blue,
        );
    }

    #[test]
    fn author_beats_ua_at_equal_specificity_by_origin_order() {
        let mut doc = Document::new();
        let root = doc.root();

        let p = elem(&mut doc, root, "p", &[]);
        let ua = parse("p { color: red; }");
        let author = parse("p { color: blue; }");
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        assert_eq!(styles[&p].color, Color::Rgba(0, 0, 255, 255));
    }

    #[test]
    fn origin_outranks_specificity_author_always_beats_ua() {
        // real CSS semantics, not a simplification: origin is the
        // *first* sort key, before specificity -- otherwise a browser's
        // own UA stylesheet could never be reliably overridden by an
        // author's lower-specificity rules.
        let mut doc = Document::new();
        let root = doc.root();

        let p = elem(&mut doc, root, "p", &[("id", "x")]);
        let ua = parse("#x { color: red; }");
        let author = parse("p { color: blue; }");
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        assert_eq!(
            styles[&p].color,
            Color::Rgba(0, 0, 255, 255),
            "author's rule wins even though UA's #id is more specific"
        );
    }

    #[test]
    fn higher_specificity_wins_within_the_same_origin() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = elem(&mut doc, root, "p", &[("id", "x")]);
        let author = parse("#x { color: red; } p { color: blue; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&p].color, Color::Rgba(255, 0, 0, 255));
    }

    #[test]
    fn important_reverses_origin_precedence() {
        let mut doc = Document::new();
        let root = doc.root();

        let p = elem(&mut doc, root, "p", &[]);
        let ua = parse("p { color: red !important; }");
        let author = parse("p { color: blue; }");
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        assert_eq!(styles[&p].color, Color::Rgba(255, 0, 0, 255));
    }

    #[test]
    fn ua_important_beats_author_important() {
        // Regression: `!important` must fully reverse origin precedence,
        // not just beat non-important rules -- when *both* sides are
        // `!important`, UA must still win over Author.
        let mut doc = Document::new();
        let root = doc.root();

        let p = elem(&mut doc, root, "p", &[]);
        let ua = parse("p { color: red !important; }");
        let author = parse("p { color: blue !important; }");
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        assert_eq!(styles[&p].color, Color::Rgba(255, 0, 0, 255));
    }

    #[test]
    fn later_rule_wins_at_equal_specificity_and_origin() {
        let mut doc = Document::new();
        let root = doc.root();

        let p = elem(&mut doc, root, "p", &[]);
        let author = parse("p { color: red; } p { color: blue; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&p].color, Color::Rgba(0, 0, 255, 255));
    }

    #[test]
    fn color_inherits_from_parent_when_not_set() {
        let mut doc = Document::new();
        let root = doc.root();

        let div = elem(&mut doc, root, "div", &[]);
        let p = elem(&mut doc, div, "p", &[]);
        let author = parse("div { color: green; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&p].color, Color::Rgba(0, 128, 0, 255));
    }

    #[test]
    fn a_closed_details_shows_only_its_summary_and_an_open_one_shows_everything() {
        let mut doc = Document::new();
        let root = doc.root();
        let closed = elem(&mut doc, root, "details", &[]);
        let closed_summary = elem(&mut doc, closed, "summary", &[]);
        let closed_body = elem(&mut doc, closed, "ul", &[]);
        let open = elem(&mut doc, root, "details", &[("open", "")]);
        let open_body = elem(&mut doc, open, "ul", &[]);
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua)]);
        assert_eq!(styles[&closed_summary].display, "block");
        assert_eq!(styles[&closed_body].display, "none");
        assert_eq!(styles[&open_body].display, "block");
    }

    #[test]
    fn a_line_height_in_ems_is_fixed_at_the_declaring_element_and_inherited_as_a_length() {
        // Wikipedia's `.infobox { font-size: 88%; line-height: 1.5em }`: a heading in the box with a
        // bigger font still has the box's 1.5 x 10px line, not 1.5 x its own size.
        let mut doc = Document::new();
        let root = doc.root();
        let outer = elem(&mut doc, root, "div", &[]);
        let inner = elem(&mut doc, outer, "p", &[]);
        let author = parse("div { font-size: 10px; line-height: 1.5em } p { font-size: 20px }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        let px = |id: &NodeId| match styles[id].line_height {
            Some(Value::Length(crate::value::Length::Px(v))) => v,
            ref other => panic!("not a pixel length: {other:?}"),
        };
        assert_eq!(px(&outer), 15.0);
        assert_eq!(px(&inner), 15.0);
        // A bare number is kept as a factor: it scales with each element's own size.
        let author = parse("div { font-size: 10px; line-height: 1.5 } p { font-size: 20px }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&inner].line_height, Some(Value::Number(1.5)));
    }

    #[test]
    fn a_supports_mask_image_block_overrides_the_base_mask() {
        // Wikipedia's icons: `.vector-icon { mask-image: <1px png> }` at screen, then
        // `@supports ((-webkit-mask-image: none) or (mask-image: none)) { .icon { mask-image: <svg> } }`.
        let mut doc = Document::new();
        let root = doc.root();
        let icon = elem(&mut doc, root, "span", &[("class", "vector-icon icon")]);
        let author = parse(
            "@media screen { .vector-icon { mask-image: url(base.png) } } \
             @supports not ((-webkit-mask-image: none) or (mask-image: none)) { .icon { background-image: url(plain.svg) } } \
             @supports ((-webkit-mask-image: none) or (mask-image: none)) { .icon { mask-image: url(real.svg); background-color: red } }",
        );
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        let mask = format!("{:?}", styles[&icon].other.get("mask-image"));
        assert!(mask.contains("real.svg"), "{mask}");
        assert!(
            !styles[&icon].other.contains_key("background-image")
                || format!("{:?}", styles[&icon].other.get("background-image")).contains("none")
        );
    }

    #[test]
    fn a_default_button_has_safaris_padding_and_a_frame_of_two_pixels() {
        let mut doc = Document::new();
        let root = doc.root();
        let button = elem(&mut doc, root, "button", &[]);
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua)]);
        let other = &styles[&button].other;
        assert_eq!(
            other.get("padding-left"),
            Some(&Value::Length(crate::value::Length::Px(6.0)))
        );
        assert_eq!(
            other.get("border-top-width"),
            Some(&Value::Length(crate::value::Length::Px(2.0)))
        );
        assert!(other.contains_key("border-top-left-radius"));
    }

    #[test]
    fn a_shadow_trees_nodes_are_styled_and_inherit_through_the_composed_tree() {
        // `<host style="color:red"><span slot=x/></host>` drawing `<div><slot name=x/></div>`:
        // the div inherits from the host, the slotted span from the slot (so also the host).
        let mut doc = Document::new();
        let root = doc.root();
        let host = elem(
            &mut doc,
            root,
            "my-card",
            &[("style", "color: rgb(255,0,0)")],
        );
        let span = elem(&mut doc, host, "span", &[("slot", "x")]);
        let shadow = doc.create_node(NodeData::Element {
            tag_name: "#fragment".into(),
            attributes: vec![],
        });
        let div = elem(&mut doc, shadow, "div", &[]);
        let slot = elem(&mut doc, div, "slot", &[("name", "x")]);
        doc.attach_shadow(host, shadow);
        let author = parse(
            "slot { display: contents } :host { padding-left: 7px } div { margin-left: 3px }",
        );
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        let red = Color::Rgba(255, 0, 0, 255);
        assert_eq!(styles[&div].color, red);
        assert_eq!(styles[&slot].color, red);
        assert_eq!(
            styles[&span].color, red,
            "a slotted node inherits through its slot"
        );
        assert_eq!(
            styles[&div].other.get("margin-left"),
            Some(&Value::Length(crate::value::Length::Px(3.0)))
        );
        assert_eq!(
            styles[&host].other.get("padding-left"),
            Some(&Value::Length(crate::value::Length::Px(7.0))),
            ":host reaches the host"
        );
    }

    #[test]
    fn a_shadow_trees_own_rules_do_not_reach_the_document_around_it() {
        let mut doc = Document::new();
        let root = doc.root();
        let outside = elem(&mut doc, root, "div", &[]);
        let host = elem(&mut doc, root, "my-card", &[]);
        let shadow = doc.create_node(NodeData::Element {
            tag_name: "#fragment".into(),
            attributes: vec![],
        });
        let inside = elem(&mut doc, shadow, "div", &[]);
        doc.attach_shadow(host, shadow);
        let mut author = parse("div { margin-left: 3px } :host { padding-left: 7px }");
        for rule in &mut author {
            rule.scope = Some(shadow);
        }
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        let px = |n: &NodeId, prop: &str| styles[n].other.get(prop).cloned();
        assert_eq!(
            px(&inside, "margin-left"),
            Some(Value::Length(crate::value::Length::Px(3.0)))
        );
        assert_eq!(
            px(&outside, "margin-left"),
            None,
            "a shadow tree's `div` rule is not the page's"
        );
        assert_eq!(
            px(&host, "padding-left"),
            Some(Value::Length(crate::value::Length::Px(7.0)))
        );
    }

    #[test]
    fn a_shadow_trees_plain_selectors_do_not_match_its_own_host() {
        // MDN's `mdn-button class=button` carries its own shadow `.button { padding: .5em }`:
        // that rule is for the button inside, the host is reached only through `:host`.
        let mut doc = Document::new();
        let root = doc.root();
        let host = elem(&mut doc, root, "mdn-button", &[("class", "button")]);
        let shadow = doc.create_node(NodeData::Element {
            tag_name: "#fragment".into(),
            attributes: vec![],
        });
        let inner = elem(&mut doc, shadow, "button", &[("class", "button")]);
        doc.attach_shadow(host, shadow);
        let mut author = parse(".button { padding-left: 9px } :host { margin-left: 3px } :host(.button) { margin-right: 4px }");
        for rule in &mut author {
            rule.scope = Some(shadow);
        }
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert!(styles[&inner].other.contains_key("padding-left"));
        assert!(
            !styles[&host].other.contains_key("padding-left"),
            "a plain selector is not about the host"
        );
        assert!(styles[&host].other.contains_key("margin-left"));
        assert!(styles[&host].other.contains_key("margin-right"));
    }

    #[test]
    fn a_dialog_that_is_not_open_is_not_displayed() {
        let mut doc = Document::new();
        let root = doc.root();
        let closed = elem(&mut doc, root, "dialog", &[]);
        let open = elem(&mut doc, root, "dialog", &[("open", "")]);
        let styles = cascade(&doc, &[(Origin::Ua, &ua_stylesheet())]);
        assert_eq!(styles[&closed].display, "none");
        assert_eq!(styles[&open].display, "block");
    }

    #[test]
    fn an_is_list_holding_a_descendant_selector_matches_inside_a_descendant_rule() {
        // MDN's nested CSS, written out: `:is(.a .b) h1 { margin: 1rem 0 }`.
        let doc = blueice_html::parse("<div class=a><div class=b><h1 id=t>x</h1></div></div>");
        let author = parse(":is(.a .b) h1 { margin-top: 16px }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        let h1 = styles
            .keys()
            .copied()
            .find(
                |n| matches!(doc.data(*n), NodeData::Element { tag_name, .. } if tag_name == "h1"),
            )
            .unwrap();
        assert!(styles[&h1].other.contains_key("margin-top"));
    }

    #[test]
    fn a_comment_node_draws_nothing_and_is_not_an_element_sibling() {
        let mut doc = Document::new();
        let root = doc.root();
        let parent = elem(&mut doc, root, "div", &[]);
        let note = elem(&mut doc, parent, "#comment", &[("data", "lit-part")]);
        let first = elem(&mut doc, parent, "p", &[]);
        let empty = elem(&mut doc, root, "span", &[]);
        elem(&mut doc, empty, "#comment", &[("data", "lit-part")]);
        let author = parse("p:first-child { margin-left: 4px } span:empty { margin-left: 5px }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&note].display, "none");
        assert!(
            styles[&first].other.contains_key("margin-left"),
            "the comment is not a first child"
        );
        assert!(
            styles[&empty].other.contains_key("margin-left"),
            "a comment does not make an element non-empty"
        );
    }

    #[test]
    fn push_buttons_are_border_box_and_text_fields_content_box() {
        // Safari: `height: 30px` on a submit button is 30px tall in all; on a text field it is the
        // content (padding and border come on top).
        let mut doc = Document::new();
        let root = doc.root();
        let submit = elem(&mut doc, root, "input", &[("type", "submit")]);
        let button = elem(&mut doc, root, "button", &[]);
        let text = elem(&mut doc, root, "input", &[("type", "text")]);
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua)]);
        let box_sizing = |n: &NodeId| match styles[n].other.get("box-sizing") {
            Some(Value::Keyword(k)) => k.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(box_sizing(&submit), "border-box");
        assert_eq!(box_sizing(&button), "border-box");
        assert_eq!(box_sizing(&text), "content-box");
    }

    #[test]
    fn custom_property_names_are_case_sensitive() {
        // Google: `:root { --Mhs7de: 14px } body { font-size: var(--Mhs7de) }`; `--a` and `--A`
        // are different properties.
        let mut doc = Document::new();
        let root = doc.root();
        let p = elem(&mut doc, root, "p", &[]);
        let author = parse("p { --Mhs7de: 14px; --mhs7de: 30px; font-size: var(--Mhs7de) }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&p].font_size_px, 14.0);
    }

    #[test]
    fn font_inherit_takes_every_font_longhand_from_the_parent() {
        // Pages reset controls with `button, input { font: inherit }`.
        let mut doc = Document::new();
        let root = doc.root();
        let outer = elem(&mut doc, root, "div", &[]);
        let button = elem(&mut doc, outer, "button", &[]);
        let author =
            parse("div { font: italic 700 20px/30px Georgia, serif } button { font: inherit }");
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        assert_eq!(styles[&button].font_size_px, 20.0);
        assert_eq!(
            styles[&button].font_family.as_deref(),
            Some("georgia,serif")
        );
        assert_eq!(styles[&button].font_style.as_deref(), Some("italic"));
        assert!(styles[&button].is_bold());
        assert_eq!(
            styles[&button].line_height,
            Some(Value::Length(crate::value::Length::Px(30.0)))
        );
    }

    #[test]
    fn a_form_control_that_is_display_inline_is_laid_out_as_an_inline_block() {
        // WebKit makes `<button>`, `<input>`, `<select>` and `<textarea>` inline-block whatever
        // `display: inline` a page gives them (python.org's `.search-button`).
        let mut doc = Document::new();
        let root = doc.root();
        let button = elem(&mut doc, root, "button", &[]);
        let span = elem(&mut doc, root, "span", &[]);
        let author = parse("button, span { display: inline }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&button].display, "inline-block");
        assert_eq!(styles[&span].display, "inline");
    }

    #[test]
    fn the_font_shorthand_sets_style_weight_size_line_height_and_family() {
        // python.org: `body { font: normal 100%/1.625 SourceSansProRegular, Arial, sans-serif }`.
        let mut doc = Document::new();
        let root = doc.root();
        let a = elem(&mut doc, root, "div", &[]);
        let b = elem(&mut doc, root, "p", &[]);
        let author = parse(
            "div { font: normal 150%/1.625 SourceSansProRegular, Arial, sans-serif } \
             p { font-weight: 700; font: italic bold 12px/20px 'Helvetica Neue', serif }",
        );
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(
            styles[&a].font_family.as_deref(),
            Some("sourcesansproregular,arial,sans-serif")
        );
        assert_eq!(styles[&a].font_size_px, 24.0);
        assert_eq!(styles[&a].line_height, Some(Value::Number(1.625)));
        assert_eq!(
            styles[&b].font_family.as_deref(),
            Some("helvetica neue,serif")
        );
        assert_eq!(styles[&b].font_size_px, 12.0);
        assert_eq!(styles[&b].font_style.as_deref(), Some("italic"));
        assert!(styles[&b].is_bold());
        assert_eq!(
            styles[&b].line_height,
            Some(Value::Length(crate::value::Length::Px(20.0)))
        );
    }

    #[test]
    fn display_does_not_inherit() {
        let mut doc = Document::new();
        let root = doc.root();

        let div = elem(&mut doc, root, "div", &[]);
        let span = elem(&mut doc, div, "span", &[]);
        let author = parse("div { display: none; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(
            styles[&span].display, "inline",
            "span keeps the cascade's initial value, not div's display: none"
        );
    }

    #[test]
    fn font_weight_inherits_into_a_nested_element_with_no_font_weight_of_its_own() {
        // real CSS inheritance, caught by a review pass while wiring
        // bold text into rendering: <b><span>x</span></b> must make the
        // span's own text bold too, even though nothing ever targets
        // `span` directly with a font-weight declaration -- font-weight
        // has no dedicated ComputedStyle field the way color/font-style
        // do, so it needs the generic OTHER_INHERITED_PROPERTIES path.
        let mut doc = Document::new();
        let root = doc.root();
        let b = elem(&mut doc, root, "b", &[]);
        let span = elem(&mut doc, b, "span", &[]);
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua)]);
        assert_eq!(
            styles[&b].other.get("font-weight"),
            Some(&Value::Keyword("bold".to_string()))
        );
        assert_eq!(
            styles[&span].other.get("font-weight"),
            Some(&Value::Keyword("bold".to_string())),
            "span must inherit bold from its <b> ancestor"
        );
    }

    #[test]
    fn font_weight_set_directly_overrides_inheritance() {
        let mut doc = Document::new();
        let root = doc.root();
        let b = elem(&mut doc, root, "b", &[]);
        let span = elem(&mut doc, b, "span", &[]);
        let ua = ua_stylesheet();
        let author = parse("span { font-weight: normal; }");
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        assert_eq!(
            styles[&span].other.get("font-weight"),
            Some(&Value::Keyword("normal".to_string()))
        );
    }

    #[test]
    fn em_font_size_resolves_against_parent_computed_font_size() {
        let mut doc = Document::new();
        let root = doc.root();

        let div = elem(&mut doc, root, "div", &[]);
        let span = elem(&mut doc, div, "span", &[]);
        let author = parse("div { font-size: 20px; } span { font-size: 2em; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&div].font_size_px, 20.0);
        assert_eq!(styles[&span].font_size_px, 40.0);
    }

    #[test]
    fn font_size_inherits_when_not_set() {
        let mut doc = Document::new();
        let root = doc.root();

        let div = elem(&mut doc, root, "div", &[]);
        let span = elem(&mut doc, div, "span", &[]);
        let author = parse("div { font-size: 20px; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&span].font_size_px, 20.0);
    }

    #[test]
    fn nested_em_compounds_through_ancestors() {
        let mut doc = Document::new();
        let root = doc.root();

        let div = elem(&mut doc, root, "div", &[]);
        let span = elem(&mut doc, div, "span", &[]);
        let b = elem(&mut doc, span, "b", &[]);
        let author =
            parse("div { font-size: 10px; } span { font-size: 2em; } b { font-size: 2em; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&span].font_size_px, 20.0);
        assert_eq!(styles[&b].font_size_px, 40.0);
    }

    #[test]
    fn current_color_resolves_to_the_elements_own_color() {
        let mut doc = Document::new();
        let root = doc.root();

        let p = elem(&mut doc, root, "p", &[]);
        let author = parse("p { color: green; background-color: currentColor; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(
            styles[&p].other.get("background-color"),
            Some(&Value::Color(Color::Rgba(0, 128, 0, 255)))
        );
    }

    #[test]
    fn non_inherited_properties_land_in_other_and_are_specified_not_computed() {
        let mut doc = Document::new();
        let root = doc.root();

        let p = elem(&mut doc, root, "p", &[]);
        let author = parse("p { width: 50%; margin: 10px; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(
            styles[&p].other.get("width"),
            Some(&Value::Percentage(50.0))
        );
        assert_eq!(
            styles[&p].other.get("margin-top"),
            Some(&Value::Length(Length::Px(10.0)))
        );
    }

    #[test]
    fn inline_start_and_end_properties_follow_the_elements_direction() {
        let mut doc = Document::new();
        let root = doc.root();
        let ltr = elem(&mut doc, root, "p", &[]);
        let rtl = elem(&mut doc, root, "div", &[]);
        let child = elem(&mut doc, rtl, "span", &[]);
        let author = parse(
            "p, span { margin-inline-start: 10px; padding-inline-end: 3px; } \
             div { direction: rtl; } \
             div { margin-inline: 1px 2px; }",
        );
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        let px = |n: NodeId, p: &str| styles[&n].other.get(p).cloned();
        assert_eq!(
            px(ltr, "margin-left"),
            Some(Value::Length(Length::Px(10.0)))
        );
        assert_eq!(
            px(ltr, "padding-right"),
            Some(Value::Length(Length::Px(3.0)))
        );
        assert_eq!(px(ltr, "margin-right"), None);
        // the span inherits its parent's right-to-left direction
        assert_eq!(
            px(child, "margin-right"),
            Some(Value::Length(Length::Px(10.0)))
        );
        assert_eq!(
            px(child, "padding-left"),
            Some(Value::Length(Length::Px(3.0)))
        );
        assert_eq!(px(child, "margin-left"), None);
        // a two-value shorthand is start then end
        assert_eq!(
            px(rtl, "margin-right"),
            Some(Value::Length(Length::Px(1.0)))
        );
        assert_eq!(px(rtl, "margin-left"), Some(Value::Length(Length::Px(2.0))));
    }

    #[test]
    fn a_later_physical_declaration_beats_an_earlier_logical_one_for_the_same_side() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = elem(&mut doc, root, "p", &[]);
        let author = parse("p { direction: rtl; margin-inline-start: 10px; margin-right: 4px; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(
            styles[&p].other.get("margin-right"),
            Some(&Value::Length(Length::Px(4.0)))
        );
    }

    #[test]
    fn non_matching_selector_contributes_nothing() {
        let mut doc = Document::new();
        let root = doc.root();

        let p = elem(&mut doc, root, "p", &[]);
        let author = parse("span { color: red; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(
            styles[&p].color,
            Color::Rgba(0, 0, 0, 255),
            "initial black, span's rule never matched"
        );
    }

    #[test]
    fn text_node_is_never_a_key_in_the_computed_style_map() {
        let mut doc = Document::new();
        let text = doc.create_node(NodeData::Text {
            data: "hi".to_string(),
        });
        doc.append_child(doc.root(), text);
        let styles = cascade(&doc, &[]);
        assert!(!styles.contains_key(&text));
    }

    #[test]
    fn ua_stylesheet_gives_block_and_inline_defaults() {
        let mut doc = Document::new();
        let root = doc.root();

        let div = elem(&mut doc, root, "div", &[]);
        let span = elem(&mut doc, div, "span", &[]);
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua)]);
        assert_eq!(styles[&div].display, "block");
        assert_eq!(styles[&span].display, "inline");
    }

    #[test]
    fn ua_stylesheet_gives_headings_bold_and_larger() {
        let mut doc = Document::new();
        let root = doc.root();

        let body = elem(&mut doc, root, "body", &[]);
        let h1 = elem(&mut doc, body, "h1", &[]);
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua)]);
        assert_eq!(
            styles[&h1].font_size_px, 32.0,
            "2em against the initial 16px"
        );
        assert_eq!(
            styles[&h1].other.get("font-weight"),
            Some(&Value::Keyword("bold".to_string()))
        );
    }

    #[test]
    fn ua_stylesheet_gives_i_and_em_italic() {
        let mut doc = Document::new();
        let root = doc.root();

        let body = elem(&mut doc, root, "body", &[]);
        let i = elem(&mut doc, body, "i", &[]);
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua)]);
        assert_eq!(styles[&i].font_style, Some("italic".to_string()));
    }

    #[test]
    fn author_stylesheet_overrides_ua_defaults() {
        let mut doc = Document::new();
        let root = doc.root();

        let div = elem(&mut doc, root, "div", &[]);
        let ua = ua_stylesheet();
        let author = parse("div { display: inline; }");
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        assert_eq!(styles[&div].display, "inline");
    }

    #[test]
    fn inline_style_attribute_beats_any_selector_based_author_rule() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = elem(&mut doc, root, "p", &[("style", "color: green;")]);
        let author = parse("#nomatch p, p { color: red; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&p].color, Color::Rgba(0, 128, 0, 255));
    }

    #[test]
    fn important_stylesheet_rule_still_beats_inline_style() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = elem(&mut doc, root, "p", &[("style", "color: green;")]);
        let author = parse("p { color: red !important; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(styles[&p].color, Color::Rgba(255, 0, 0, 255));
    }

    #[test]
    fn important_inline_style_beats_important_stylesheet_rule_from_same_origin() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = elem(
            &mut doc,
            root,
            "p",
            &[("style", "color: green !important;")],
        );
        let author = parse("p { color: red !important; }");
        let styles = cascade(&doc, &[(Origin::Author, &author)]);
        assert_eq!(
            styles[&p].color,
            Color::Rgba(0, 128, 0, 255),
            "later/more-specific tie broken in inline's favor"
        );
    }

    #[test]
    fn element_with_no_style_attribute_is_unaffected() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = elem(&mut doc, root, "p", &[]);
        let styles = cascade(&doc, &[]);
        assert_eq!(styles[&p].color, Color::Rgba(0, 0, 0, 255));
    }

    #[test]
    fn is_bold_recognizes_the_bold_keyword() {
        let mut doc = Document::new();
        let root = doc.root();
        let b = elem(&mut doc, root, "b", &[]);
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua)]);
        assert!(styles[&b].is_bold());
    }

    #[test]
    fn is_bold_recognizes_numeric_weights_of_600_or_above_but_not_below() {
        let mut doc = Document::new();
        let root = doc.root();
        let heavy = elem(&mut doc, root, "div", &[("style", "font-weight: 700;")]);
        let light = elem(&mut doc, root, "div", &[("style", "font-weight: 400;")]);
        let styles = cascade(&doc, &[]);
        assert!(styles[&heavy].is_bold());
        assert!(!styles[&light].is_bold());
    }

    #[test]
    fn is_italic_recognizes_the_italic_keyword() {
        let mut doc = Document::new();
        let root = doc.root();
        let i = elem(&mut doc, root, "i", &[]);
        let ua = ua_stylesheet();
        let styles = cascade(&doc, &[(Origin::Ua, &ua)]);
        assert!(styles[&i].is_italic());
    }

    #[test]
    fn neither_bold_nor_italic_by_default() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = elem(&mut doc, root, "p", &[]);
        let styles = cascade(&doc, &[]);
        assert!(!styles[&p].is_bold());
        assert!(!styles[&p].is_italic());
    }

    #[test]
    fn opacity_defaults_to_fully_opaque() {
        let mut doc = Document::new();
        let root = doc.root();
        let div = elem(&mut doc, root, "div", &[]);
        let styles = cascade(&doc, &[]);
        assert_eq!(styles[&div].opacity(), 1.0);
    }

    #[test]
    fn opacity_reads_a_declared_value() {
        let mut doc = Document::new();
        let root = doc.root();
        let div = elem(&mut doc, root, "div", &[("style", "opacity: 0.5;")]);
        let styles = cascade(&doc, &[]);
        assert_eq!(styles[&div].opacity(), 0.5);
    }

    #[test]
    fn opacity_clamps_to_the_valid_zero_to_one_range() {
        let mut doc = Document::new();
        let root = doc.root();
        let over = elem(&mut doc, root, "div", &[("style", "opacity: 2;")]);
        let under = elem(&mut doc, root, "div", &[("style", "opacity: -1;")]);
        let styles = cascade(&doc, &[]);
        assert_eq!(styles[&over].opacity(), 1.0);
        assert_eq!(styles[&under].opacity(), 0.0);
    }

    #[test]
    fn opacity_is_not_inherited() {
        let mut doc = Document::new();
        let root = doc.root();
        let parent = elem(&mut doc, root, "div", &[("style", "opacity: 0.3;")]);
        let child = doc.create_node(NodeData::Element {
            tag_name: "span".to_string(),
            attributes: vec![],
        });
        doc.append_child(parent, child);
        let styles = cascade(&doc, &[]);
        assert_eq!(
            styles[&child].opacity(),
            1.0,
            "opacity must not inherit from an ancestor"
        );
    }

    // ---- custom properties, var(), CSS-wide keywords, units, the rule index ----

    /// Cascades `css` against `html` and returns the style of the first element
    /// with the given tag.
    #[test]
    fn a_table_in_quirks_mode_does_not_inherit_its_surroundings_text_properties() {
        let page = "<center style='text-align: center; font-weight: bold; white-space: pre'><table><tr><td>x</td></tr></table></center>";
        // without a doctype the quirk applies: the cell is start-aligned, normal weight
        let quirky = style_of(page, "", "td");
        assert_eq!(quirky.text_align.as_deref(), None);
        assert!(!quirky.is_bold());
        // with one it inherits as usual
        let standard = style_of(&format!("<!doctype html>{page}"), "", "td");
        assert_eq!(standard.text_align.as_deref(), Some("center"));
        assert!(standard.is_bold());
        // an author rule on the table still wins over the quirk
        let authored = style_of(page, "table { text-align: right }", "td");
        assert_eq!(authored.text_align.as_deref(), Some("right"));
    }

    #[test]
    fn a_form_in_quirks_mode_has_a_bottom_margin_of_one_em() {
        // WebKit's quirks.css: `form { margin-bottom: 1em }`; Hacker News' footer relies on it.
        let page = "<form style='font-size: 20px'>x</form>";
        let quirky = style_of(page, "", "form");
        assert_eq!(
            quirky.other.get("margin-bottom"),
            Some(&Value::Length(Length::Em(1.0)))
        );
        let standard = style_of(&format!("<!doctype html>{page}"), "", "form");
        assert_ne!(
            standard.other.get("margin-bottom"),
            Some(&Value::Length(Length::Em(1.0)))
        );
        let authored = style_of(page, "form { margin-bottom: 3px }", "form");
        assert_eq!(
            authored.other.get("margin-bottom"),
            Some(&Value::Length(Length::Px(3.0)))
        );
    }

    fn style_of(html: &str, css: &str, tag: &str) -> ComputedStyle {
        let doc = blueice_html::parse(html);
        let ua = ua_stylesheet();
        let author = parse(css);
        let styles = cascade_with_viewport(
            &doc,
            &[(Origin::Ua, &ua), (Origin::Author, &author)],
            1000.0,
            500.0,
        );
        let node = styles
            .keys()
            .copied()
            .filter(
                |n| matches!(doc.data(*n), NodeData::Element { tag_name, .. } if tag_name == tag),
            )
            .min_by_key(|n| n.as_u64())
            .unwrap();
        styles[&node].clone()
    }

    #[test]
    fn an_oblique_font_style_keeps_its_angle_and_is_slanted() {
        let angle = |css: &str| {
            let s = style_of("<p>x</p><span>y</span>", css, "p");
            (
                s.font_style.clone(),
                s.is_italic(),
                s.other.get("-blueice-oblique-angle").cloned(),
            )
        };
        assert_eq!(
            angle("p { font-style: oblique 10deg }"),
            (Some("oblique".into()), true, Some(Value::Number(10.0)))
        );
        assert_eq!(
            angle("p { font-style: oblique -20deg }").2,
            Some(Value::Number(-20.0))
        );
        assert_eq!(
            angle("p { font-style: oblique }"),
            (Some("oblique".into()), true, None)
        );
        assert_eq!(angle("p { font-style: italic }").2, None);
        // Inherited from a parent, and replaced by a later keyword.
        let child = |css: &str| {
            style_of("<div><p>x</p></div>", css, "p")
                .other
                .get("-blueice-oblique-angle")
                .cloned()
        };
        assert_eq!(
            child("div { font-style: oblique 8deg }"),
            Some(Value::Number(8.0))
        );
        assert_eq!(
            child("div { font-style: oblique 8deg } p { font-style: italic }"),
            None
        );
    }

    #[test]
    fn font_variation_settings_and_optical_sizing_are_kept_and_inherited() {
        let p = style_of(
            "<div><p>x</p></div>",
            "div { font-variation-settings: \"wght\" 650, \"wdth\" 80; font-optical-sizing: none; font-stretch: 75% }",
            "p",
        );
        assert!(
            matches!(p.other.get("font-variation-settings"), Some(Value::Unparsed(t)) if t.contains(&crate::tokenizer::Token::QuotedString("wdth".into())))
        );
        assert_eq!(
            p.other.get("font-optical-sizing"),
            Some(&Value::Keyword("none".into()))
        );
        assert_eq!(p.other.get("font-stretch"), Some(&Value::Percentage(75.0)));
    }
    fn px(n: f64) -> Value {
        Value::Length(Length::Px(n))
    }

    #[test]
    fn var_substitutes_into_values_and_shorthands() {
        let style = style_of(
            "<p>x</p>",
            "p { --gap: 4px; --c: #102030; margin: var(--gap) 2px; color: var(--c); width: calc(var(--gap) * 3); }",
            "p",
        );
        assert_eq!(style.other["margin-top"], px(4.0));
        assert_eq!(style.other["margin-right"], px(2.0));
        assert_eq!(style.color, Color::Rgba(0x10, 0x20, 0x30, 255));
        assert!(matches!(style.other["width"], Value::Calc(_)));
    }

    #[test]
    fn elements_with_no_custom_properties_of_their_own_share_their_parents_table() {
        let html = "<div><p>a</p><section><p>b</p></section></div>";
        let css = "div { --x: 10px; --y: 2px; } section { --x: 30px; }";
        let doc = blueice_html::parse(html);
        let ua = ua_stylesheet();
        let author = parse(css);
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        let by_tag = |tag: &str| {
            let mut ids: Vec<NodeId> = styles
                .keys()
                .copied()
                .filter(|n| matches!(doc.data(*n), NodeData::Element { tag_name, .. } if tag_name == tag))
                .collect();
            ids.sort_by_key(|n| n.as_u64());
            ids
        };
        let (div, ps, section) = (by_tag("div")[0], by_tag("p"), by_tag("section")[0]);
        assert!(
            std::sync::Arc::ptr_eq(&styles[&div].custom, &styles[&ps[0]].custom),
            "a child with nothing of its own reuses the table"
        );
        assert!(
            !std::sync::Arc::ptr_eq(&styles[&div].custom, &styles[&section].custom),
            "an element that sets one gets its own"
        );
        assert!(
            std::sync::Arc::ptr_eq(&styles[&section].custom, &styles[&ps[1]].custom),
            "and its children share that"
        );
        assert_eq!(styles[&section].custom["--x"], styles[&ps[1]].custom["--x"]);
        assert_eq!(styles[&div].custom.len(), 2);
    }

    #[test]
    fn custom_properties_inherit_and_can_be_overridden_per_element() {
        let html = "<div><p>a</p><section><p>b</p></section></div>";
        let css = "div { --x: 10px; } section { --x: 30px; } p { width: var(--x); }";
        let doc = blueice_html::parse(html);
        let ua = ua_stylesheet();
        let author = parse(css);
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        let mut widths: Vec<(u64, Value)> = styles
            .iter()
            .filter(|(n, _)| matches!(doc.data(**n), NodeData::Element { tag_name, .. } if tag_name == "p"))
            .map(|(n, s)| (n.as_u64(), s.other["width"].clone()))
            .collect();
        widths.sort_by_key(|(id, _)| *id);
        assert_eq!(widths[0].1, px(10.0), "inherited from div");
        assert_eq!(widths[1].1, px(30.0), "section overrides for its subtree");
    }

    #[test]
    fn var_uses_its_fallback_and_an_unsatisfied_reference_drops_the_declaration() {
        let style = style_of(
            "<p>x</p>",
            "p { width: 7px; width: var(--nope, 9px); height: 5px; height: var(--nope); }",
            "p",
        );
        assert_eq!(style.other["width"], px(9.0), "fallback applies");
        assert_eq!(
            style.other["height"],
            px(5.0),
            "an invalid var() declaration leaves the earlier value standing... as if never declared"
        )
    }

    #[test]
    fn a_registered_property_has_its_initial_value_until_something_sets_it() {
        // Tailwind v4 relies on `@property` for every `--tw-*` default.
        let css = "@property --y { syntax: '*'; inherits: false; initial-value: 7px; }\
                   @property --z { syntax: '*'; inherits: true; initial-value: 3px; }\
                   @property --none { syntax: '*'; inherits: false; }\
                   p { width: var(--y); height: var(--z); min-width: var(--none, 1px); }\
                   .set { --y: 20px; } section { --y: 50px; --z: 9px; }";
        let doc = blueice_html::parse("<p>a</p><p class=set>b</p><section><p>c</p></section>");
        let ua = ua_stylesheet();
        let author = parse(css);
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        let mut widths: Vec<(u64, Value, Value, Value)> = styles
            .iter()
            .filter(|(n, _)| matches!(doc.data(**n), NodeData::Element { tag_name, .. } if tag_name == "p"))
            .map(|(n, s)| {
                (
                    n.as_u64(),
                    s.other["width"].clone(),
                    s.other["height"].clone(),
                    s.other["min-width"].clone(),
                )
            })
            .collect();
        widths.sort_by_key(|(id, ..)| *id);
        assert_eq!(widths[0].1, px(7.0), "the initial value");
        assert_eq!(widths[0].2, px(3.0));
        assert_eq!(widths[0].3, px(1.0), "no initial value: the fallback");
        assert_eq!(widths[1].1, px(20.0), "an element that sets it wins");
        // `inherits: false`: the section's 50px does not reach its child; `inherits: true`: 9px does.
        assert_eq!(widths[2].1, px(7.0), "not inherited");
        assert_eq!(widths[2].2, px(9.0), "inherited");
    }

    #[test]
    fn var_cycles_make_the_property_invalid() {
        let style = style_of(
            "<p>x</p>",
            "p { --a: var(--b); --b: var(--a); width: var(--a, 3px); }",
            "p",
        );
        assert_eq!(
            style.other["width"],
            px(3.0),
            "the cycle is invalid, so the fallback is used"
        );
    }

    #[test]
    fn important_and_specificity_apply_to_custom_properties() {
        let style = style_of(
            "<p id=a class=b>x</p>",
            "#a { --w: 1px; } .b { --w: 2px !important; } p { --w: 3px; } p { width: var(--w); }",
            "p",
        );
        assert_eq!(style.other["width"], px(2.0));
    }

    #[test]
    fn inherit_initial_and_unset() {
        let css = "div { color: #123456; width: 40px; visibility: hidden; } \
                   p { color: inherit; width: inherit; visibility: initial; }";
        let style = style_of("<div><p>x</p></div>", css, "p");
        assert_eq!(style.color, Color::Rgba(0x12, 0x34, 0x56, 255));
        assert_eq!(
            style.other["width"],
            px(40.0),
            "inherit copies a non-inherited property"
        );
        assert!(
            !style.other.contains_key("visibility"),
            "initial discards the inherited value"
        );
        let unset = style_of(
            "<div><p>x</p></div>",
            "div { color: red; width: 9px; } p { color: unset; width: unset; }",
            "p",
        );
        assert_eq!(
            unset.color,
            Color::Rgba(255, 0, 0, 255),
            "unset inherits an inherited property"
        );
        assert!(
            !unset.other.contains_key("width"),
            "unset resets a non-inherited one"
        );
    }

    #[test]
    fn visibility_and_other_text_properties_inherit() {
        let style = style_of(
            "<div><p>x</p></div>",
            "div { visibility: hidden; letter-spacing: 2px; white-space: nowrap; cursor: pointer; }",
            "p",
        );
        assert_eq!(
            style.other["visibility"],
            Value::Keyword("hidden".to_string())
        );
        assert_eq!(style.other["letter-spacing"], px(2.0));
        assert_eq!(
            style.other["white-space"],
            Value::Keyword("nowrap".to_string())
        );
    }

    #[test]
    fn font_size_resolves_rem_viewport_units_keywords_and_calc() {
        let rem = |css: &str| style_of("<html><body><p>x</p></body></html>", css, "p").font_size_px;
        assert_eq!(
            rem("html { font-size: 20px; } p { font-size: 2rem; }"),
            40.0
        );
        assert_eq!(
            rem("p { font-size: 1.5rem; }"),
            24.0,
            "default root is 16px"
        );
        assert_eq!(rem("p { font-size: 4vw; }"), 40.0, "1000px wide viewport");
        assert_eq!(rem("p { font-size: 10vh; }"), 50.0);
        assert_eq!(rem("p { font-size: large; }"), 18.0);
        assert_eq!(
            rem("body { font-size: 20px; } p { font-size: smaller; }"),
            20.0 / 1.2
        );
        assert_eq!(
            rem("body { font-size: 20px; } p { font-size: 150%; }"),
            30.0
        );
        assert_eq!(
            rem("body { font-size: 10px; } p { font-size: calc(1em + 2px); }"),
            12.0
        );
        assert_eq!(rem("body { font-size: 10px; } p { font-size: 2em; }"), 20.0);
    }

    #[test]
    fn rem_inside_the_root_font_size_uses_the_initial_size() {
        let doc = blueice_html::parse("<html><body>x</body></html>");
        let ua = ua_stylesheet();
        let author = parse("html { font-size: 2rem; }");
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        let html = *styles
            .keys()
            .find(|n| doc.parent(**n) == Some(doc.root()))
            .unwrap();
        assert_eq!(
            styles[&html].font_size_px, 32.0,
            "rem on the root is relative to the 16px initial"
        );
    }

    #[test]
    fn indexed_matching_agrees_with_testing_every_rule() {
        // Many rules reachable only through different index buckets, plus
        // multi-selector rules and attribute/pseudo selectors the index cannot key.
        let css = "* { margin: 1px; } p { padding: 2px; } .a { color: red; } #x { width: 5px; } \
                   .a.b, #y, span { height: 6px; } [title] { opacity: 0.5; } :first-child { top: 1px; } \
                   div > .c { left: 3px; } .zz { right: 9px; }";
        let html =
            "<div><p id=x class='a b' title=t>1</p><span class=c>2</span><b id=y>3</b></div>";
        let doc = blueice_html::parse(html);
        let ua = ua_stylesheet();
        let author = parse(css);
        let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
        let get = |tag: &str| {
            let node = styles
                .keys()
                .copied()
                .find(|n| matches!(doc.data(*n), NodeData::Element { tag_name, .. } if tag_name == tag))
                .unwrap();
            styles[&node].clone()
        };
        let p = get("p");
        assert_eq!(p.other["margin-top"], px(1.0), "universal");
        assert_eq!(p.other["padding-top"], px(2.0), "type");
        assert_eq!(p.color, Color::Rgba(255, 0, 0, 255), "class");
        assert_eq!(p.other["width"], px(5.0), "id");
        assert_eq!(
            p.other["height"],
            px(6.0),
            "a multi-selector rule matched through its .a.b selector"
        );
        assert_eq!(p.other["opacity"], Value::Number(0.5), "attribute");
        assert_eq!(p.other["top"], px(1.0), "pseudo-class");
        assert!(!p.other.contains_key("right"));
        let span = get("span");
        assert_eq!(
            span.other["height"],
            px(6.0),
            "same rule through its type selector"
        );
        assert_eq!(
            span.other["left"],
            px(3.0),
            "descendant chain keyed on its rightmost class"
        );
        assert_eq!(get("b").other["height"], px(6.0), "same rule through #y");
    }

    // ---- container queries ----

    fn all_elements(doc: &Document) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![doc.root()];
        while let Some(n) = stack.pop() {
            if matches!(doc.data(n), NodeData::Element { .. }) {
                out.push(n);
            }
            let mut kids: Vec<NodeId> = doc.children(n).collect();
            kids.reverse();
            stack.extend(kids);
        }
        out
    }

    fn container_page(css: &str) -> (Document, NodeId, NodeId) {
        let doc = blueice_html::parse("<div id=c><section id=mid><p id=t>x</p></section></div>");
        let find = |id: &str| {
            all_elements(&doc).into_iter()
                .find(|n| matches!(doc.data(*n), NodeData::Element { attributes, .. } if attributes.iter().any(|(k, v)| k == "id" && v == id)))
                .unwrap()
        };
        let (c, t) = (find("c"), find("t"));
        let _ = css;
        (doc, c, t)
    }

    fn container_cascade(
        css: &str,
        sizes: &[(&str, (f64, f64))],
    ) -> (HashMap<NodeId, ComputedStyle>, NodeId) {
        let (doc, c, t) = container_page(css);
        let rules = parse(css);
        let mut map = ContainerSizes::new();
        for (_, size) in sizes {
            map.insert(c, *size);
        }
        let styles =
            cascade_with_containers(&doc, &[(Origin::Author, &rules)], 1000.0, 800.0, &map);
        (styles, t)
    }

    const CONTAINER_CSS: &str = "#c { container-type: inline-size } \
        @container (min-width: 300px) { p { color: #ff0000 } } p { width: 50cqw }";

    #[test]
    fn a_container_rule_applies_when_the_ancestor_container_is_wide_enough() {
        let (styles, t) = container_cascade(CONTAINER_CSS, &[("c", (400.0, 10.0))]);
        assert_eq!(styles[&t].color, Color::Rgba(255, 0, 0, 255));
        assert_eq!(styles[&t].other["width"], px(200.0));
    }

    #[test]
    fn a_container_rule_does_not_apply_when_the_container_is_too_narrow() {
        let (styles, t) = container_cascade(CONTAINER_CSS, &[("c", (200.0, 10.0))]);
        assert_ne!(styles[&t].color, Color::Rgba(255, 0, 0, 255));
        assert_eq!(styles[&t].other["width"], px(100.0));
    }

    #[test]
    fn with_no_measured_size_a_query_fails_and_cq_units_use_the_viewport() {
        let (styles, t) = container_cascade(CONTAINER_CSS, &[]);
        assert_ne!(styles[&t].color, Color::Rgba(255, 0, 0, 255));
        assert_eq!(styles[&t].other["width"], px(500.0));
    }

    #[test]
    fn no_container_at_all_means_no_match_and_viewport_units() {
        let (styles, t) = container_cascade(
            "@container (min-width: 1px) { p { color: #ff0000 } } p { width: 10cqh }",
            &[("c", (400.0, 10.0))],
        );
        assert_ne!(styles[&t].color, Color::Rgba(255, 0, 0, 255));
        assert_eq!(styles[&t].other["width"], px(80.0));
    }

    #[test]
    fn an_inline_size_container_has_no_block_axis_so_height_queries_skip_it() {
        let (styles, t) = container_cascade(
            "#c { container-type: inline-size } @container (min-height: 5px) { p { color: #ff0000 } } p { height: 10cqh }",
            &[("c", (400.0, 100.0))],
        );
        assert_ne!(styles[&t].color, Color::Rgba(255, 0, 0, 255));
        assert_eq!(
            styles[&t].other["height"],
            px(80.0),
            "cqh falls back to the viewport"
        );
    }

    #[test]
    fn a_size_container_answers_height_queries_and_cqh() {
        let (styles, t) = container_cascade(
            "#c { container-type: size } @container (min-height: 50px) { p { color: #ff0000 } } p { height: calc(10cqh + 1px) }",
            &[("c", (400.0, 100.0))],
        );
        assert_eq!(styles[&t].color, Color::Rgba(255, 0, 0, 255));
        assert_eq!(
            styles[&t].other["height"],
            Value::Calc(crate::Calc::Sum(
                Box::new(crate::Calc::Length(Length::Px(10.0))),
                Box::new(crate::Calc::Length(Length::Px(1.0))),
            ))
        );
    }

    #[test]
    fn a_named_query_skips_containers_with_other_names() {
        let doc = blueice_html::parse("<div id=outer><div id=inner><p id=t>x</p></div></div>");
        let find = |id: &str| {
            all_elements(&doc).into_iter()
                .find(|n| matches!(doc.data(*n), NodeData::Element { attributes, .. } if attributes.iter().any(|(k, v)| k == "id" && v == id)))
                .unwrap()
        };
        let (outer, inner, t) = (find("outer"), find("inner"), find("t"));
        let rules = parse(
            "#outer { container: wide / inline-size } #inner { container: narrow / inline-size } \
             @container wide (min-width: 500px) { p { color: #ff0000 } }",
        );
        let mut map = ContainerSizes::new();
        map.insert(outer, (800.0, 0.0));
        map.insert(inner, (100.0, 0.0));
        let styles =
            cascade_with_containers(&doc, &[(Origin::Author, &rules)], 1000.0, 800.0, &map);
        assert_eq!(styles[&t].color, Color::Rgba(255, 0, 0, 255));
    }

    #[test]
    fn the_container_itself_is_not_matched_by_its_own_query() {
        let doc = blueice_html::parse("<div id=c>x</div>");
        let c = all_elements(&doc)
            .into_iter()
            .find(
                |n| matches!(doc.data(*n), NodeData::Element { tag_name, .. } if tag_name == "div"),
            )
            .unwrap();
        let rules = parse(
            "div { container-type: size } @container (min-width: 1px) { div { color: #ff0000 } }",
        );
        let mut map = ContainerSizes::new();
        map.insert(c, (400.0, 100.0));
        let styles =
            cascade_with_containers(&doc, &[(Origin::Author, &rules)], 1000.0, 800.0, &map);
        assert_ne!(styles[&c].color, Color::Rgba(255, 0, 0, 255));
    }

    #[test]
    fn nested_container_rules_need_every_condition() {
        let css = "#c { container-type: inline-size } \
            @container (min-width: 100px) { @container (max-width: 300px) { p { color: #ff0000 } } }";
        let (inside, t) = container_cascade(css, &[("c", (200.0, 0.0))]);
        assert_eq!(inside[&t].color, Color::Rgba(255, 0, 0, 255));
        let (outside, t) = container_cascade(css, &[("c", (400.0, 0.0))]);
        assert_ne!(outside[&t].color, Color::Rgba(255, 0, 0, 255));
    }

    #[test]
    fn range_syntax_and_not_work_in_a_container_condition() {
        let css = "#c { container-type: inline-size } \
            @container (200px <= width < 500px) { p { color: #ff0000 } } \
            @container not (width > 300px) { p { width: 7px } }";
        let (styles, t) = container_cascade(css, &[("c", (250.0, 0.0))]);
        assert_eq!(styles[&t].color, Color::Rgba(255, 0, 0, 255));
        assert_eq!(styles[&t].other["width"], px(7.0));
        let (styles, t) = container_cascade(css, &[("c", (600.0, 0.0))]);
        assert_ne!(styles[&t].color, Color::Rgba(255, 0, 0, 255));
        assert!(!styles[&t].other.contains_key("width"));
    }

    #[test]
    fn an_incremental_restyle_answers_container_queries_with_the_measured_sizes() {
        // GitHub has both `container-type` elements and `@container` rules, so refusing the
        // incremental path for any such page meant a 3 s full cascade per script change.
        let mut doc = blueice_html::parse("<div id=c><p>x</p><i>y</i></div>");
        let ua = ua_stylesheet();
        let author = parse(
            "#c { container-type: inline-size } \
             @container (min-width: 100px) { p { color: #ff0000 } } \
             p.k { width: 7px }",
        );
        let sheets: [(Origin, &[Rule]); 2] = [(Origin::Ua, &ua), (Origin::Author, &author)];
        let all = all_elements(&doc);
        let find = |tag: &str| {
            *all.iter()
                .find(|n| matches!(doc.data(**n), NodeData::Element { tag_name, .. } if tag_name == tag))
                .unwrap()
        };
        let (c, p, i) = (find("div"), find("p"), find("i"));
        let mut sizes = ContainerSizes::new();
        sizes.insert(c, (200.0, 0.0));
        let mut styles = cascade_with_containers(&doc, &sheets, 1280.0, 720.0, &sizes);
        let red = Color::Rgba(255, 0, 0, 255);
        assert_eq!(styles[&p].color, red, "the query holds at 200px");
        doc.take_changes();
        if let NodeData::Element { attributes, .. } = doc.data_mut(p) {
            attributes.push(("class".to_string(), "k".to_string()));
        }
        let changes = doc.take_changes();
        assert!(cascade_incremental_report_with_containers(
            &doc,
            &sheets,
            1280.0,
            720.0,
            &sizes,
            &mut styles,
            &changes,
            &mut Vec::new()
        ));
        let full = cascade_with_containers(&doc, &sheets, 1280.0, 720.0, &sizes);
        assert_eq!(
            styles[&p], full[&p],
            "the changed element, inside its container"
        );
        assert_eq!(styles[&p].color, red, "still inside the container's query");
        assert_eq!(styles[&i], full[&i]);
        assert_eq!(styles, full);
    }

    #[test]
    fn containers_that_no_rule_asks_about_do_not_stop_an_incremental_restyle() {
        // A container only matters to a style through `@container` rules and cq units; a page
        // that has the property (GitHub's hero does) but neither restyles as any other page.
        let mut doc =
            blueice_html::parse("<div id=c style=\"container-type:inline-size\"><p>x</p></div>");
        let ua = ua_stylesheet();
        let author = parse("p.k { color: #00ff00 } p { width: 10px }");
        let sheets: [(Origin, &[Rule]); 2] = [(Origin::Ua, &ua), (Origin::Author, &author)];
        let mut styles = cascade(&doc, &sheets);
        doc.take_changes();
        let p = all_elements(&doc)
            .into_iter()
            .find(|n| matches!(doc.data(*n), NodeData::Element { tag_name, .. } if tag_name == "p"))
            .unwrap();
        if let NodeData::Element { attributes, .. } = doc.data_mut(p) {
            attributes.push(("class".to_string(), "k".to_string()));
        }
        let changes = doc.take_changes();
        assert!(cascade_incremental(
            &doc,
            &sheets,
            1280.0,
            720.0,
            &mut styles,
            &changes
        ));
        let full = cascade(&doc, &sheets);
        assert_eq!(styles[&p], full[&p], "the same style a full cascade gives");
        assert_eq!(styles[&p].color, Color::Rgba(0, 255, 0, 255));
    }

    /// A page with one shadow host: `<div id=wrap><my-card></my-card></div><p></p>`, the card's
    /// shadow tree holding a `<span>`; its styles, and the ids of what the tests change.
    fn shadow_page() -> (Document, NodeId, NodeId, NodeId, NodeId) {
        let mut doc = Document::new();
        let root = doc.root();
        let wrap = elem(&mut doc, root, "div", &[("id", "wrap")]);
        let host = elem(&mut doc, wrap, "my-card", &[]);
        let p = elem(&mut doc, root, "p", &[]);
        let shadow = doc.create_node(NodeData::Element {
            tag_name: "#fragment".into(),
            attributes: vec![],
        });
        let inner = elem(&mut doc, shadow, "span", &[]);
        doc.attach_shadow(host, shadow);
        let _ = inner;
        (doc, wrap, host, p, shadow)
    }

    fn add_class(doc: &mut Document, node: NodeId) {
        if let NodeData::Element { attributes, .. } = doc.data_mut(node) {
            attributes.push(("class".to_string(), "k".to_string()));
        }
    }

    #[test]
    fn a_change_away_from_every_shadow_tree_is_still_restyled_incrementally() {
        // GitHub attaches shadow roots while it boots; every restyle after that was a full
        // cascade, 3 s each, because one shadow root anywhere ruled the incremental path out.
        let (mut doc, _wrap, _host, p, _shadow) = shadow_page();
        let ua = ua_stylesheet();
        let author = parse("p.k { color: #00ff00 }");
        let sheets: [(Origin, &[Rule]); 2] = [(Origin::Ua, &ua), (Origin::Author, &author)];
        let mut styles = cascade(&doc, &sheets);
        doc.take_changes();
        add_class(&mut doc, p);
        let changes = doc.take_changes();
        assert!(cascade_incremental(
            &doc,
            &sheets,
            1280.0,
            720.0,
            &mut styles,
            &changes
        ));
        let full = cascade(&doc, &sheets);
        assert_eq!(styles[&p], full[&p]);
        assert_eq!(styles[&p].color, Color::Rgba(0, 255, 0, 255));
    }

    #[test]
    fn a_change_at_or_above_a_shadow_host_needs_the_full_cascade() {
        // The host's style is what its shadow tree inherits, and the incremental path does
        // not walk the composed tree: the host itself, and anything that contains it.
        for pick in 0..2 {
            let (mut doc, wrap, host, _p, _shadow) = shadow_page();
            let ua = ua_stylesheet();
            let author = parse("my-card.k { color: #00ff00 } #wrap.k { color: #00ff00 }");
            let sheets: [(Origin, &[Rule]); 2] = [(Origin::Ua, &ua), (Origin::Author, &author)];
            let mut styles = cascade(&doc, &sheets);
            doc.take_changes();
            add_class(&mut doc, if pick == 0 { host } else { wrap });
            let changes = doc.take_changes();
            assert!(
                !cascade_incremental(&doc, &sheets, 1280.0, 720.0, &mut styles, &changes),
                "{}",
                if pick == 0 {
                    "the host"
                } else {
                    "its ancestor"
                }
            );
        }
    }

    #[test]
    fn a_change_inside_a_shadow_tree_needs_the_full_cascade() {
        let (mut doc, _wrap, _host, _p, shadow) = shadow_page();
        let span = doc.children(shadow).next().unwrap();
        let ua = ua_stylesheet();
        let author = parse("span.k { color: #00ff00 }");
        let sheets: [(Origin, &[Rule]); 2] = [(Origin::Ua, &ua), (Origin::Author, &author)];
        let mut styles = cascade(&doc, &sheets);
        doc.take_changes();
        add_class(&mut doc, span);
        let changes = doc.take_changes();
        assert!(!cascade_incremental(
            &doc,
            &sheets,
            1280.0,
            720.0,
            &mut styles,
            &changes
        ));
    }
}
