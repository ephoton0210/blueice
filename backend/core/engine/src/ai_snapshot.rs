// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Extracts a `blueice_ipc::AiSnapshot` from a live [`Page`], per
//! `phase-1-ai-representation-layer/PLAN.md`'s schema and
//! `phase-5-ai-representation-output/PLAN.md`'s "implement extraction
//! from the shared render pass" checklist item -- reads `Page`'s own
//! `doc`/`fragment`/`styles`/`hovered`/`focused` state through its
//! `pub(crate)` accessors rather than a second, independently-timed
//! pass over anything, so a snapshot always describes exactly what the
//! next [`Page::render`] would also paint.
//!
//! **Inclusion rule** (`spike.md`'s finding, unchanged here): only
//! elements with an inherently semantic role (headings, links, form
//! controls, lists/items, paragraphs, images) or an explicit
//! `role`/`aria-label` attribute are represented at all, and only if
//! they actually have a fragment (excludes `display:none` subtrees,
//! which layout drops entirely, and purely inline elements with no box
//! of their own). A bare `<div>`/`<span>` with neither is exactly the
//! kind of purely-decorative node `spike.md`'s `#banner-overlay`
//! example found should be absent, not a gap to fix.
//!
//! **Name computation** is a deliberately small subset of the real
//! HTML accessible-name algorithm -- in priority order, `aria-label`,
//! then an element-specific rule, then `title`, then subtree text
//! content -- not a full implementation. Covers the common real-world
//! cases (`alt` on images, `<label for>` association, `placeholder`,
//! link/button text) without the full spec's precedence edge cases.
//!
//! **Occlusion** is checked purely geometrically against `Page`'s
//! existing DOM/paint order (later-in-order overlaps earlier-in-order
//! -> the earlier one is occluded) -- consistent with
//! `phase-2-mvp-scope/PLAN.md`'s own non-goal ("no compositing layers
//! or stacking contexts beyond plain DOM/paint order"), not a new
//! limitation introduced here. A `position: absolute` element that a
//! real browser would stacking-promote above later normal-flow
//! siblings isn't modeled specially, for the same reason.

use crate::page::{find_fragment_bounds, Page};
use blueice_dom::{Document, NodeData, NodeId};
use blueice_ipc::{AiNode, AiSnapshot, NameFrom, NodeState, Role};
use std::collections::{HashMap, HashSet};

pub(crate) fn build(page: &Page, generation: u64, tab_id: u64) -> AiSnapshot {
    let doc = page.doc();
    let mut nodes = Vec::new();
    collect(page, doc, doc.root(), None, &mut nodes);
    link_children(&mut nodes);
    compute_occlusion(&mut nodes);
    let accessibility = Some(page.accessibility_snapshot(&nodes));
    AiSnapshot {
        frame_source: 0, // the session fills this from its live frame directory
        generation,
        tab_id,
        url: page.url().map(str::to_string),
        scroll_y: page.scroll_y(),
        nodes,
        accessibility,
    }
}

fn collect(
    page: &Page,
    doc: &Document,
    node: NodeId,
    nearest_represented_ancestor: Option<u64>,
    out: &mut Vec<AiNode>,
) {
    let represented = to_ai_node(page, doc, node, nearest_represented_ancestor);
    let next_ancestor = represented
        .as_ref()
        .map(|n| n.id)
        .or(nearest_represented_ancestor);
    if let Some(ai_node) = represented {
        out.push(ai_node);
    }
    for child in doc.children(node) {
        collect(page, doc, child, next_ancestor, out);
    }
}

fn link_children(nodes: &mut [AiNode]) {
    let id_to_index: HashMap<u64, usize> =
        nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let child_links: Vec<(usize, u64)> = nodes
        .iter()
        .filter_map(|n| {
            n.parent
                .and_then(|p| id_to_index.get(&p))
                .map(|&pi| (pi, n.id))
        })
        .collect();
    for (parent_index, child_id) in child_links {
        nodes[parent_index].children.push(child_id);
    }
}

fn to_ai_node(page: &Page, doc: &Document, node: NodeId, parent: Option<u64>) -> Option<AiNode> {
    let NodeData::Element {
        tag_name,
        attributes,
    } = doc.data(node)
    else {
        return None;
    };
    let role = if tag_name == "summary" && doc.details_for_summary(node).is_some() {
        Role::Button
    } else {
        infer_role(tag_name, attributes)?
    };
    let bounds = find_fragment_bounds(page.fragment(), node, 0.0, 0.0)?;
    let (name, name_from) = compute_name(doc, node, tag_name, attributes, None, None);
    // Only a content-derived name can differ from the page's own words:
    // attributes (`aria-label`, `alt`, `placeholder`, `title`) are never
    // translated. The original is offered only while a translation is showing.
    let original_name = if page.translation_shown() && name_from == Some(NameFrom::Contents) {
        compute_name(doc, node, tag_name, attributes, Some(page), None)
            .0
            .filter(|original| Some(original) != name.as_ref())
    } else {
        None
    };
    let opacity = page.styles().get(&node).map(|s| s.opacity()).unwrap_or(1.0);
    Some(AiNode {
        id: node.as_u64(),
        parent,
        children: Vec::new(),
        role,
        name,
        name_from,
        original_name,
        state: compute_state(page, node, tag_name, attributes),
        bounds,
        opacity,
        occluded: false,
        occluded_by: None,
        occluded_fraction: 0.0,
    })
}

/// The platform name excludes hidden and protected descendant text while the
/// inspection representation retains its existing source-observability contract.
pub(crate) fn native_name(page: &Page, node: NodeId) -> Option<String> {
    let NodeData::Element {
        tag_name,
        attributes,
    } = page.doc().data(node)
    else {
        return None;
    };
    if attr(attributes, "aria-labelledby").is_some() {
        let label = native_author_label(page, node, &native_label_index(page), None);
        if !label.text.is_empty() {
            return Some(label.text);
        }
    }
    compute_name(page.doc(), node, tag_name, attributes, None, Some(page)).0
}

/// Bounded public author names shared by the native tree and live announcements.
/// This intentionally excludes hidden/protected references rather than adopting
/// the complete accessible-name algorithm's hidden-reference exception.
#[derive(Clone, Default)]
pub(crate) struct NativeAuthorLabel {
    pub text: String,
    pub sources: Vec<NodeId>,
    pub attributes: [Option<String>; 2],
    pub truncated: bool,
}

pub(crate) fn native_label_index(page: &Page) -> HashMap<String, NodeId> {
    let mut index = HashMap::new();
    let mut pending = vec![(page.doc().root(), 0)];
    let mut visited = 0;
    while let Some((node, depth)) = pending.pop() {
        visited += 1;
        if visited > 50_000 {
            break;
        }
        if depth > 256 {
            continue;
        }
        if let NodeData::Element { attributes, .. } = page.doc().data(node) {
            if let Some(id) = attr(attributes, "id") {
                index.entry(id.to_string()).or_insert(node);
            }
        }
        pending.extend(
            page.doc()
                .children(node)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .map(|child| (child, depth + 1)),
        );
    }
    index
}

pub(crate) fn native_author_label(
    page: &Page,
    node: NodeId,
    index: &HashMap<String, NodeId>,
    live_region: Option<NodeId>,
) -> NativeAuthorLabel {
    const LIMIT: usize = 4096;
    let mut result = NativeAuthorLabel::default();
    let NodeData::Element { attributes, .. } = page.doc().data(node) else {
        return result;
    };
    if !page.accessibility_safe_content(node) {
        return result;
    }
    result.attributes = ["aria-labelledby", "aria-label"]
        .map(|name| attr(attributes, name).map(|value| value.chars().take(LIMIT).collect()));
    let mut remaining = LIMIT;
    fn append(
        result: &mut NativeAuthorLabel,
        remaining: &mut usize,
        text: &str,
        source: NodeId,
        container: NodeId,
    ) {
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized.is_empty() {
            return;
        }
        if !result.text.is_empty() && *remaining > 0 {
            result.text.push(' ');
            *remaining -= 1;
        }
        let mut chars = normalized.chars();
        let part: String = chars.by_ref().take(*remaining).collect();
        result.truncated |= chars.next().is_some();
        *remaining -= part.chars().count();
        if !part.is_empty() {
            result.text.push_str(&part);
            result.sources.extend([source, container]);
        }
    }
    if let Some(ids) = attr(attributes, "aria-labelledby") {
        let mut seen = HashSet::new();
        let mut visited = 0;
        for (offset, id) in ids.split_ascii_whitespace().enumerate() {
            if offset >= 256 {
                result.truncated = true;
                break;
            }
            let Some(&reference) = index.get(id) else {
                continue;
            };
            if !seen.insert(reference)
                || !page.accessibility_safe_content(reference)
                || live_region
                    .is_some_and(|region| !page.accessibility_author_content(reference, region))
            {
                continue;
            }
            let mut pending = vec![(reference, 0)];
            while let Some((current, depth)) = pending.pop() {
                visited += 1;
                if visited > 50_000 || depth > 256 {
                    result.truncated = true;
                    break;
                }
                if !page.accessibility_safe_content(current)
                    || live_region
                        .is_some_and(|region| !page.accessibility_author_content(current, region))
                {
                    continue;
                }
                match page.doc().data(current) {
                    NodeData::Text { data } => append(
                        &mut result,
                        &mut remaining,
                        data,
                        current,
                        page.doc().parent(current).unwrap_or(current),
                    ),
                    NodeData::Element {
                        tag_name,
                        attributes,
                    } => {
                        if let Some(label) = attr(attributes, "aria-label") {
                            append(&mut result, &mut remaining, label, current, current);
                            continue;
                        }
                        if matches!(tag_name.as_str(), "input" | "select") {
                            if let Some(value) = page.native_control_public_value(current) {
                                append(&mut result, &mut remaining, &value, current, current);
                            }
                            continue;
                        }
                        if tag_name == "img" {
                            if let Some(alt) = attr(attributes, "alt") {
                                append(&mut result, &mut remaining, alt, current, current);
                            }
                        }
                    }
                    _ => {}
                }
                pending.extend(
                    page.doc()
                        .children(current)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .map(|child| (child, depth + 1)),
                );
            }
        }
    }
    if result.text.is_empty() {
        if let Some(label) = attr(attributes, "aria-label") {
            append(&mut result, &mut remaining, label, node, node);
        }
    }
    result.sources.sort_by_key(|id| id.as_u64());
    result.sources.dedup();
    result
}

fn attr<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn has_attr(attributes: &[(String, String)], name: &str) -> bool {
    attributes.iter().any(|(k, _)| k == name)
}

fn infer_role(tag: &str, attributes: &[(String, String)]) -> Option<Role> {
    if let Some(level) = tag
        .strip_prefix('h')
        .and_then(|rest| rest.parse::<u8>().ok())
        .filter(|l| (1..=6).contains(l))
    {
        return Some(Role::Heading { level });
    }
    match tag {
        "a" if attr(attributes, "href").is_some() => Some(Role::Link),
        "button" => Some(Role::Button),
        "input" => Some(
            match attr(attributes, "type")
                .unwrap_or("text")
                .to_ascii_lowercase()
                .as_str()
            {
                "checkbox" | "radio" => Role::CheckBox,
                "range" => Role::Slider,
                "submit" | "button" | "reset" | "file" => Role::Button,
                _ => Role::TextBox,
            },
        ),
        "textarea" => Some(Role::TextBox),
        "select" => Some(Role::ComboBox),
        "option" => Some(Role::Option),
        "ul" | "ol" => Some(Role::List),
        "li" => Some(Role::ListItem),
        "p" => Some(Role::Paragraph),
        "img" => Some(Role::Image),
        _ if attr(attributes, "role").is_some() || attr(attributes, "aria-label").is_some() => {
            Some(Role::Generic)
        }
        _ => None,
    }
}

/// `originals`, when given, makes text nodes that live translation replaced
/// read as their original text instead of what is shown.
fn compute_name(
    doc: &Document,
    node: NodeId,
    tag: &str,
    attributes: &[(String, String)],
    originals: Option<&Page>,
    native: Option<&Page>,
) -> (Option<String>, Option<NameFrom>) {
    if let Some(label) = attr(attributes, "aria-label") {
        return (
            Some(label.to_string()),
            Some(NameFrom::Attribute("aria-label".to_string())),
        );
    }
    if tag == "option" {
        if let Some(label) = attr(attributes, "label").filter(|label| !label.is_empty()) {
            return (
                Some(label.to_string()),
                Some(NameFrom::Attribute("label".into())),
            );
        }
    }
    if tag == "img" {
        return match attr(attributes, "alt") {
            Some(alt) => (
                Some(alt.to_string()),
                Some(NameFrom::Attribute("alt".to_string())),
            ),
            None => (None, None),
        };
    }
    if matches!(tag, "input" | "textarea" | "select") {
        if let Some(label) = blueice_layout::input_button_label(doc, node) {
            return (
                Some(label),
                Some(NameFrom::Attribute(
                    if attr(attributes, "value").is_some() {
                        "value"
                    } else {
                        "type"
                    }
                    .into(),
                )),
            );
        }
        if let Some(id_attr) = attr(attributes, "id") {
            if let Some(label_text) = find_label_text_for(doc, id_attr, originals, native) {
                return (Some(label_text), Some(NameFrom::Contents));
            }
        }
        return match attr(attributes, "placeholder") {
            Some(ph) => (Some(ph.to_string()), Some(NameFrom::Placeholder)),
            None => (None, None),
        };
    }
    if let Some(title) = attr(attributes, "title") {
        return (Some(title.to_string()), Some(NameFrom::Title));
    }
    let text = text_content(doc, node, originals, native);
    if text.is_empty() {
        (None, None)
    } else {
        (Some(text), Some(NameFrom::Contents))
    }
}

/// Scans the whole document for a `<label for="id_attr">` -- one input
/// at a time is fine at MVP page sizes; a document-wide index would
/// only pay for itself on pages with many labeled inputs.
fn find_label_text_for(
    doc: &Document,
    id_attr: &str,
    originals: Option<&Page>,
    native: Option<&Page>,
) -> Option<String> {
    fn walk(
        doc: &Document,
        node: NodeId,
        id_attr: &str,
        originals: Option<&Page>,
        native: Option<&Page>,
    ) -> Option<String> {
        if native.is_some_and(|page| !page.accessibility_exposed(node)) {
            return None;
        }
        if let NodeData::Element {
            tag_name,
            attributes,
        } = doc.data(node)
        {
            if tag_name == "label" && attributes.iter().any(|(k, v)| k == "for" && v == id_attr) {
                let text = text_content(doc, node, originals, native);
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
        doc.children(node)
            .find_map(|child| walk(doc, child, id_attr, originals, native))
    }
    walk(doc, doc.root(), id_attr, originals, native)
}

/// `node`'s own text, for computing its name "from contents" -- stops
/// descending at any *descendant* that's independently represented
/// (has its own inferred role), rather than absorbing that
/// descendant's text too. Without this, `<li><div><p>text</p></div></li>`
/// would give both the `<li>` and the `<p>` the same name "text" (the
/// `<li>`'s naive full-subtree text), an ambiguous duplicate neither a
/// real accessibility tree nor an agent reading this one wants --
/// `<li>` correctly gets no name of its own here, since its entire
/// content is delegated to the separately-represented `<p>`.
fn text_content(
    doc: &Document,
    node: NodeId,
    originals: Option<&Page>,
    native: Option<&Page>,
) -> String {
    let mut raw = String::new();
    collect_text(doc, node, &mut raw, true, originals, native);
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_text(
    doc: &Document,
    node: NodeId,
    out: &mut String,
    is_root: bool,
    originals: Option<&Page>,
    native: Option<&Page>,
) {
    if native.is_some_and(|page| !page.accessibility_safe_content(node)) {
        return;
    }
    match doc.data(node) {
        NodeData::Text { data } => {
            out.push_str(
                originals
                    .and_then(|page| page.original_text(node))
                    .unwrap_or(data),
            );
            out.push(' ');
            return;
        }
        NodeData::Element {
            tag_name,
            attributes,
        } if !is_root && infer_role(tag_name, attributes).is_some() => return,
        _ => {}
    }
    for child in doc.children(node) {
        collect_text(doc, child, out, false, originals, native);
    }
}

fn compute_state(
    page: &Page,
    node: NodeId,
    tag: &str,
    attributes: &[(String, String)],
) -> NodeState {
    let checked = (tag == "input"
        && matches!(attr(attributes, "type"), Some("checkbox") | Some("radio")))
    .then(|| has_attr(attributes, "checked"));
    NodeState {
        value: page.native_control_public_value(node),
        native_text_input: page.supports_native_text_input(node),
        native_focusable: page.native_focusable(node),
        native_drag_source: page.native_drag_static_source(node),
        file_input: tag == "input"
            && attr(attributes, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("file")),
        select_list: tag == "select"
            && (blueice_layout::select_display_size(page.doc(), node) > 1
                || has_attr(attributes, "multiple")),
        multiple: tag == "select" && has_attr(attributes, "multiple"),
        radio: tag == "input"
            && attr(attributes, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("radio")),
        protected: tag == "input"
            && attr(attributes, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("password")),
        checked,
        disabled: has_attr(attributes, "disabled") || page.native_control_disabled(node),
        required: has_attr(attributes, "required"),
        selected: tag == "option" && page.native_option_selected(node),
        hovered: page.hovered() == Some(node),
        focused: page.focused() == Some(node),
    }
}

fn rect_of(node: &AiNode) -> (f64, f64, f64, f64) {
    (
        node.bounds.x,
        node.bounds.y,
        node.bounds.width,
        node.bounds.height,
    )
}

/// The fraction of `a`'s own area that `b` overlaps -- `0.0` if they
/// don't overlap at all or `a` has zero area.
fn overlap_fraction(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> f64 {
    let (ax, ay, aw, ah) = a;
    let (bx, by, bw, bh) = b;
    let ix0 = ax.max(bx);
    let iy0 = ay.max(by);
    let ix1 = (ax + aw).min(bx + bw);
    let iy1 = (ay + ah).min(by + bh);
    let iw = (ix1 - ix0).max(0.0);
    let ih = (iy1 - iy0).max(0.0);
    let area = aw * ah;
    if area <= 0.0 {
        0.0
    } else {
        ((iw * ih) / area).clamp(0.0, 1.0)
    }
}

/// For each node, checks every node that comes *after* it in the list
/// (later in DOM/paint order, per the module docs) for geometric
/// overlap, keeping the strongest occluder found.
fn compute_occlusion(nodes: &mut [AiNode]) {
    let rects: Vec<(u64, (f64, f64, f64, f64))> =
        nodes.iter().map(|n| (n.id, rect_of(n))).collect();
    for i in 0..nodes.len() {
        let mut best: Option<(u64, f64)> = None;
        for (later_id, later_rect) in &rects[i + 1..] {
            let fraction = overlap_fraction(rects[i].1, *later_rect);
            if fraction > 0.0 && best.is_none_or(|(_, best_fraction)| fraction > best_fraction) {
                best = Some((*later_id, fraction));
            }
        }
        if let Some((occluder, fraction)) = best {
            nodes[i].occluded = true;
            nodes[i].occluded_by = Some(occluder);
            nodes[i].occluded_fraction = fraction as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Page;
    use blueice_ipc::NodeAction;

    fn page_with(html: &str) -> Page {
        let mut page = Page::new(320.0, 400.0);
        page.load_html_str(html, Some("https://example.com".to_string()));
        page
    }

    fn find<'a>(nodes: &'a [AiNode], name: &str) -> &'a AiNode {
        nodes
            .iter()
            .find(|n| n.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("no node named {name:?} in {nodes:#?}"))
    }

    #[test]
    fn native_input_capabilities_and_protected_values_come_from_core() {
        let page = page_with(
            r#"<input aria-label="Editable" value="hello">
            <input aria-label="Disabled" disabled value="locked">
            <input aria-label="Secret" type="PASSWORD" value="do not disclose">
            <textarea aria-label="Multiline">readable</textarea>"#,
        );
        let snap = build(&page, 1, 1);
        assert!(find(&snap.nodes, "Editable").state.native_text_input);
        assert!(!find(&snap.nodes, "Disabled").state.native_text_input);
        assert!(find(&snap.nodes, "Multiline").state.native_text_input);
        let secret = find(&snap.nodes, "Secret");
        assert!(secret.state.protected);
        assert!(secret.state.native_text_input);
        assert_eq!(secret.state.value, None);
    }

    #[test]
    fn snapshot_carries_the_generation_url_and_scroll_offset() {
        let page = page_with("<p>hi</p>");
        let snap = build(&page, 7, 1);
        assert_eq!(snap.generation, 7);
        assert_eq!(snap.url.as_deref(), Some("https://example.com"));
        assert_eq!(snap.scroll_y, 0.0);
    }

    #[test]
    fn a_bare_div_with_no_role_is_excluded() {
        let page = page_with(r#"<div style="background-color: red;">x</div>"#);
        let snap = build(&page, 0, 1);
        assert!(
            snap.nodes.is_empty(),
            "a decorative div must not appear: {:#?}",
            snap.nodes
        );
    }

    #[test]
    fn a_display_none_subtree_is_excluded_even_with_a_semantic_role() {
        let page = page_with(r#"<h1 style="display: none;">Hidden</h1>"#);
        let snap = build(&page, 0, 1);
        assert!(
            snap.nodes.is_empty(),
            "display:none content must not appear: {:#?}",
            snap.nodes
        );
    }

    #[test]
    fn headings_get_their_level_and_subtree_text_as_name() {
        let page = page_with("<h2>Section</h2>");
        let snap = build(&page, 0, 1);
        let node = find(&snap.nodes, "Section");
        assert_eq!(node.role, Role::Heading { level: 2 });
        assert_eq!(node.name_from, Some(NameFrom::Contents));
    }

    #[test]
    fn a_link_is_named_from_its_text_and_carries_the_link_role() {
        let page = page_with(r#"<a href="/x">Go</a>"#);
        let snap = build(&page, 0, 1);
        let node = find(&snap.nodes, "Go");
        assert_eq!(node.role, Role::Link);
    }

    #[test]
    fn an_image_is_named_from_alt_not_from_any_subtree_text() {
        // a bare `<img>` (default `display: inline`, no intrinsic size)
        // gets no box at all from MVP layout today -- `research/
        // layout.md`'s replaced-element sizing is future work, tracked
        // as a real limitation in this module's own docs, not
        // something to paper over here. Explicit sizing is what makes
        // this test exercise the real pipeline rather than only the
        // naming logic in isolation.
        let page = page_with(
            r#"<img src="a.png" alt="A cat" style="display: inline-block; width: 16px; height: 16px;">"#,
        );
        let snap = build(&page, 0, 1);
        let node = find(&snap.nodes, "A cat");
        assert_eq!(node.role, Role::Image);
        assert_eq!(node.name_from, Some(NameFrom::Attribute("alt".to_string())));
    }

    #[test]
    fn an_input_is_named_from_its_associated_label() {
        let page = page_with(r#"<label for="name">Name</label><input id="name" type="text">"#);
        let snap = build(&page, 0, 1);
        let node = find(&snap.nodes, "Name");
        assert_eq!(node.role, Role::TextBox);
    }

    #[test]
    fn an_input_without_a_label_falls_back_to_its_placeholder() {
        let page = page_with(r#"<input type="text" placeholder="Search">"#);
        let snap = build(&page, 0, 1);
        let node = find(&snap.nodes, "Search");
        assert_eq!(node.name_from, Some(NameFrom::Placeholder));
    }

    #[test]
    fn a_text_input_reports_the_value_that_the_shared_frame_would_render() {
        let mut page = page_with(r#"<input type="text" value="initial">"#);
        let before = build(&page, 0, 1);
        let input = before
            .nodes
            .iter()
            .find(|node| node.role == Role::TextBox)
            .unwrap();
        assert_eq!(input.state.value.as_deref(), Some("initial"));
        assert!(input.bounds.width > 0.0 && input.bounds.height > 0.0);

        page.act(
            NodeId::from_u64(input.id),
            NodeAction::SetValue("changed".to_string()),
        );
        let after = build(&page, 1, 1);
        assert_eq!(after.nodes[0].state.value.as_deref(), Some("changed"));
    }

    #[test]
    fn a_checkbox_reports_its_checked_state() {
        let page =
            page_with(r#"<label for="c">Agree</label><input id="c" type="checkbox" checked>"#);
        let snap = build(&page, 0, 1);
        let node = find(&snap.nodes, "Agree");
        assert_eq!(node.role, Role::CheckBox);
        assert_eq!(node.state.checked, Some(true));
    }

    #[test]
    fn a_native_range_is_a_slider_with_its_core_owned_value() {
        let page = page_with(
            r#"<label for="volume">Volume</label><input id="volume" type="range" min="0" max="10" value="4">"#,
        );
        let snap = build(&page, 0, 1);
        let node = find(&snap.nodes, "Volume");
        assert_eq!(node.role, Role::Slider);
        assert_eq!(node.state.value.as_deref(), Some("4"));
    }

    #[test]
    fn a_native_select_and_its_options_are_addressable_with_selected_state() {
        let page = page_with(
            r#"<label for="priority">Priority</label><select id="priority"><option selected>First</option><option>Second</option></select>"#,
        );
        let snap = build(&page, 0, 1);
        let select = find(&snap.nodes, "Priority");
        let first = find(&snap.nodes, "First");
        let second = find(&snap.nodes, "Second");
        assert_eq!(select.role, Role::ComboBox);
        assert_eq!(first.role, Role::Option);
        assert_eq!(second.role, Role::Option);
        assert_eq!(first.parent, Some(select.id));
        assert_eq!(second.parent, Some(select.id));
        assert!(first.state.selected);
        assert!(!second.state.selected);
    }

    #[test]
    fn aria_label_takes_priority_over_every_other_naming_source() {
        let page = page_with(r#"<button aria-label="Close dialog">X</button>"#);
        let snap = build(&page, 0, 1);
        let node = find(&snap.nodes, "Close dialog");
        assert_eq!(node.role, Role::Button);
        assert_eq!(
            node.name_from,
            Some(NameFrom::Attribute("aria-label".to_string()))
        );
    }

    #[test]
    fn an_explicit_role_attribute_on_an_otherwise_generic_element_is_represented() {
        let page = page_with(r#"<div role="note">Heads up</div>"#);
        let snap = build(&page, 0, 1);
        let node = find(&snap.nodes, "Heads up");
        assert_eq!(node.role, Role::Generic);
    }

    #[test]
    fn list_and_list_items_get_their_own_roles_and_a_parent_child_link() {
        let page = page_with("<ul><li>one</li><li>two</li></ul>");
        let snap = build(&page, 0, 1);
        let list = snap.nodes.iter().find(|n| n.role == Role::List).unwrap();
        let one = find(&snap.nodes, "one");
        let two = find(&snap.nodes, "two");
        assert_eq!(one.parent, Some(list.id));
        assert_eq!(two.parent, Some(list.id));
        assert_eq!(list.children, vec![one.id, two.id]);
    }

    #[test]
    fn non_represented_ancestors_are_skipped_when_linking_parent_child() {
        // the outer <div> has no role of its own and must not appear,
        // but the <p> inside it should still find the <ul> two levels
        // up as its nearest *represented* ancestor once the div is
        // skipped, not end up parentless.
        let page = page_with("<ul><li><div><p>nested</p></div></li></ul>");
        let snap = build(&page, 0, 1);
        let li = snap
            .nodes
            .iter()
            .find(|n| n.role == Role::ListItem)
            .unwrap();
        let p = find(&snap.nodes, "nested");
        assert_eq!(p.parent, Some(li.id));
    }

    #[test]
    fn every_node_carries_its_stable_dom_node_id_not_a_recomputed_index() {
        let page = page_with("<p>hi</p>");
        let snap = build(&page, 0, 1);
        let node = find(&snap.nodes, "hi");
        fn find_tag(doc: &Document, node: NodeId, tag: &str) -> Option<NodeId> {
            if matches!(doc.data(node), NodeData::Element { tag_name, .. } if tag_name == tag) {
                return Some(node);
            }
            doc.children(node)
                .find_map(|child| find_tag(doc, child, tag))
        }
        let paragraph = find_tag(page.doc(), page.doc().root(), "p").unwrap();
        assert_eq!(node.id, paragraph.as_u64());
    }

    #[test]
    fn hovered_and_focused_state_reflect_the_pages_own_interaction_state() {
        let mut page = page_with(r#"<style>body{margin:0}</style><a href="/x">Go</a>"#);
        let before = build(&page, 0, 1);
        assert!(!find(&before.nodes, "Go").state.hovered);

        page.hover_at(2.0, 2.0);
        let after = build(&page, 0, 1);
        assert!(find(&after.nodes, "Go").state.hovered);
    }

    #[test]
    fn opacity_is_read_from_the_elements_own_computed_style() {
        let page = page_with(r#"<p style="opacity: 0.4;">faded</p>"#);
        let snap = build(&page, 0, 1);
        assert_eq!(find(&snap.nodes, "faded").opacity, 0.4);
    }

    #[test]
    fn a_later_opaque_box_occludes_an_earlier_overlapping_one() {
        // both paragraphs land at the same top-left corner (no layout
        // flow between them would normally overlap block boxes, so
        // this uses two headings absolutely stacked via zero-size
        // trick: same fixed geometry is easier to reason about
        // directly against find_fragment_bounds than to depend on a
        // specific CSS positioning outcome MVP layout may not support
        // yet) -- what matters here is compute_occlusion's own
        // overlap math, not how a real page would produce it.
        let page = page_with("<h1>Front</h1>");
        let mut snap = build(&page, 0, 1);
        // synthesize a second, later, fully-overlapping node the way a
        // real absolutely-positioned overlay would end up geometrically,
        // to isolate compute_occlusion's own logic from layout's.
        let mut overlay = snap.nodes[0].clone();
        overlay.id = 9999;
        overlay.name = Some("Overlay".to_string());
        snap.nodes.push(overlay);
        compute_occlusion(&mut snap.nodes);
        assert!(snap.nodes[0].occluded);
        assert_eq!(snap.nodes[0].occluded_by, Some(9999));
        assert_eq!(snap.nodes[0].occluded_fraction, 1.0);
        assert!(
            !snap.nodes[1].occluded,
            "the later node is the occluder, not the occluded"
        );
    }

    #[test]
    fn non_overlapping_nodes_are_never_marked_occluded() {
        let page = page_with("<h1>One</h1><p>Two</p>");
        let snap = build(&page, 0, 1);
        assert!(snap.nodes.iter().all(|n| !n.occluded));
    }

    #[test]
    fn a_translated_node_reports_the_shown_name_and_the_original() {
        let mut page = Page::new(320.0, 400.0);
        page.load_html_translated(
            "<h1>Welcome</h1><p>Hello <a href=\"/x\">there</a></p>",
            Some("https://example.com".to_string()),
            &["歡迎".into(), "哈囉".into(), "這裡".into()],
        );
        let snap = build(&page, 1, 1);
        let heading = find(&snap.nodes, "歡迎");
        assert_eq!(heading.original_name.as_deref(), Some("Welcome"));
        // The paragraph's own text excludes the separately represented link.
        let paragraph = find(&snap.nodes, "哈囉");
        assert_eq!(paragraph.original_name.as_deref(), Some("Hello"));
        let link = find(&snap.nodes, "這裡");
        assert_eq!(link.original_name.as_deref(), Some("there"));
    }

    #[test]
    fn the_original_is_absent_when_the_original_is_showing_or_nothing_was_translated() {
        let mut page = Page::new(320.0, 400.0);
        page.load_html_translated("<p>Hello</p>", None, &["你好".into()]);
        page.set_translation_shown(false);
        let snap = build(&page, 1, 1);
        let node = find(&snap.nodes, "Hello");
        assert_eq!(node.original_name, None);

        let plain = page_with("<p>Hello</p>");
        let snap = build(&plain, 1, 1);
        assert_eq!(find(&snap.nodes, "Hello").original_name, None);
    }

    #[test]
    fn attribute_names_are_never_reported_as_translated_originals() {
        let mut page = Page::new(320.0, 400.0);
        page.load_html_translated(
            "<p aria-label=\"Greeting\">Hello</p><p>Bye</p>",
            None,
            &["你好".into(), "再見".into()],
        );
        let snap = build(&page, 1, 1);
        // An explicit attribute name is not page text and is never translated.
        assert_eq!(find(&snap.nodes, "Greeting").original_name, None);
        assert_eq!(
            find(&snap.nodes, "再見").original_name.as_deref(),
            Some("Bye")
        );
    }

    #[test]
    fn a_label_translated_for_a_field_keeps_its_original_on_the_field() {
        let mut page = Page::new(320.0, 400.0);
        page.load_html_translated(
            "<label for=\"n\">Name</label><input id=\"n\" type=\"text\">",
            None,
            &["姓名".into()],
        );
        let snap = build(&page, 1, 1);
        let input = snap
            .nodes
            .iter()
            .find(|n| matches!(n.role, Role::TextBox))
            .unwrap();
        assert_eq!(input.name.as_deref(), Some("姓名"));
        assert_eq!(input.original_name.as_deref(), Some("Name"));
    }

    #[test]
    fn a_translated_snapshot_serializes_the_original_and_an_untranslated_one_omits_it() {
        let mut page = Page::new(320.0, 400.0);
        page.load_html_translated("<p>Hello</p>", None, &["你好".into()]);
        let json = serde_json::to_string(&build(&page, 1, 1)).unwrap();
        assert!(json.contains("\"original_name\":\"Hello\""));
        let plain = serde_json::to_string(&build(&page_with("<p>x</p>"), 1, 1)).unwrap();
        assert!(!plain.contains("original_name"));
    }
}
