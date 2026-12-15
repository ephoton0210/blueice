// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! [`Page`]: the stateful session `blueice-core`'s process loop drives
//! from incoming `blueice_ipc::ClientMessage`s -- navigation, resize,
//! scroll, and click/hit-testing, per
//! `phase-4-human-rendering-path/PLAN.md`'s checklist. Unlike
//! [`crate::render`] (which redoes every pipeline stage from scratch
//! for one fixture assertion), a `Page` keeps its DOM/styles/fragment
//! tree around across calls so resize/scroll/click don't have to
//! re-fetch or re-parse anything that didn't change.
//!
//! Scrolling is deliberately not real viewport-clipped layout --
//! `research/layout.md`'s MVP cut means layout always computes a box's
//! full intrinsic height regardless of viewport size, so "scrolling"
//! here is "rasterize the whole page, then show a vertical slice of
//! it" ([`Page::render_visible`]), not overflow/clipping during layout
//! itself.

use crate::downloads_page::{downloads_html, is_downloads_url, DownloadsSource, DownloadsView};
use blueice_css::{cascade, ua_stylesheet, ComputedStyle, Origin, Rule};
use blueice_dom::{Document, NodeData, NodeId};
use blueice_ipc::{AiSnapshot, NodeAction};
use blueice_layout::{layout, Constraints, Fragment};
use blueice_paint::{paint, Color, Frame, PaintCommand, Rect};
use blueice_raster::{rasterize, Pixmap};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use url::Url;

// A child-visible handle must never numerically alias a node in another
// document, even when both DOM allocators assign the same internal NodeId.
static NEXT_SCRIPT_NODE_HANDLE: AtomicU64 = AtomicU64::new(1);

pub struct Page {
    doc: Document,
    styles: HashMap<NodeId, ComputedStyle>,
    fragment: Fragment,
    ua: Vec<Rule>,
    viewport_width: f64,
    viewport_height: f64,
    scroll_y: f64,
    url: Option<String>,
    /// Monotonically changes whenever this navigable context receives a
    /// replacement document. Page-script realms use it to distinguish a
    /// same-origin navigation from the document that preceded it.
    document_generation: u64,
    /// Only handles minted for this exact document can resolve to its nodes.
    script_nodes: HashMap<u64, NodeId>,
    script_node_handles: HashMap<NodeId, u64>,
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
    highlighted: Option<NodeId>,
    /// The most recent raster frame for this one tab. Another tab rendering
    /// must not invalidate this tab's frame/representation pairing.
    frame_generation: u64,
    /// Where `about:downloads` reads its list from; `None` (the default)
    /// renders the "service is not running" page.
    downloads: Option<Arc<DownloadsSource>>,
}

impl Page {
    pub fn new(viewport_width: f64, viewport_height: f64) -> Self {
        Self::new_continuing_from(viewport_width, viewport_height, 0)
    }

    /// Creates a page whose first DOM node starts at `next_node_id`. This is
    /// crate-visible because [`crate::TabManager`] can retain complete pages
    /// when its optional history-snapshot policy is enabled: a replacement
    /// page in one tab must continue after the highest ID in every retained
    /// snapshot, just as [`Self::load_html`] already continues after the page
    /// it replaces. Otherwise a stale node ID from a snapshot in that tab's
    /// Back/Forward cache could be misdirected at an unrelated document.
    pub(crate) fn new_continuing_from(
        viewport_width: f64,
        viewport_height: f64,
        next_node_id: u64,
    ) -> Self {
        Page {
            doc: Document::new_continuing_from(next_node_id),
            styles: HashMap::new(),
            fragment: Fragment::empty_block(),
            ua: ua_stylesheet(),
            viewport_width,
            viewport_height,
            scroll_y: 0.0,
            url: None,
            document_generation: 0,
            script_nodes: HashMap::new(),
            script_node_handles: HashMap::new(),
            hovered: None,
            focused: None,
            highlighted: None,
            frame_generation: 0,
            downloads: None,
        }
    }

    fn load_html(&mut self, html: &str) {
        // `parse_continuing_from` (not `parse`) so this replacement
        // document's NodeIds never collide with -- or get numerically
        // confused with -- the document it's replacing. A client that
        // caches a NodeId from before this navigation and acts on it
        // afterward must get a safe "doesn't exist" (`Page::act` already
        // checks `doc.contains`), never a silently-misdirected action on
        // an unrelated node that happens to have been assigned the same
        // recycled ID (plan §1's stable-ID-across-mutations requirement).
        self.doc = blueice_html::parse_continuing_from(html, self.doc.next_node_id());
        self.document_generation = self.document_generation.wrapping_add(1);
        self.script_nodes.clear();
        self.script_node_handles.clear();
        self.recascade();
        self.scroll_y = 0.0;
        // A fresh document invalidates every NodeId a prior interaction
        // might have recorded -- holding onto a stale ID here would let
        // a late-arriving ActOn/Highlight silently act on a node from
        // the *previous* page.
        self.hovered = None;
        self.focused = None;
        self.highlighted = None;
        self.restyle_and_relayout();
    }

    /// Re-cascades the current DOM then reflows it. Script mutation must use
    /// this rather than [`Self::relayout`] alone because a node created after
    /// navigation has no entry in the prior `styles` map; layout would leave
    /// script DOM state and the rendered frame out of sync.
    fn restyle_and_relayout(&mut self) {
        let author = crate::stylesheet::extract_inline_stylesheets(&self.doc);
        self.styles = cascade(
            &self.doc,
            &[(Origin::Ua, &self.ua), (Origin::Author, &author)],
        );
        self.relayout();
    }

    fn relayout(&mut self) {
        self.fragment = layout(
            &self.doc,
            self.doc.root(),
            &self.styles,
            Constraints {
                available_width: self.viewport_width,
            },
        );
        let max_scroll = (self.fragment.height - self.viewport_height).max(0.0);
        self.scroll_y = self.scroll_y.min(max_scroll);
    }

    fn recascade(&mut self) {
        let author = crate::stylesheet::extract_inline_stylesheets(&self.doc);
        self.styles = cascade(
            &self.doc,
            &[(Origin::Ua, &self.ua), (Origin::Author, &author)],
        );
    }

    /// Test-only direct navigation for exercising the fetch-to-document path.
    ///
    /// Production navigation goes through `session`, which obtains
    /// gatekeeper clearance before fetching a non-built-in URL. Keeping this
    /// helper out of non-test builds means external `Page` users cannot bypass
    /// that boundary by calling a convenient network method directly.
    #[cfg(test)]
    fn navigate(&mut self, url: &str) -> Result<(), blueice_net::FetchError> {
        if let Some(html) = built_in_page(url) {
            self.load_html(&html);
            self.url = Some(url.to_string());
            return Ok(());
        }
        let fetched = blueice_net::fetch(url)?;
        self.load_html(&fetched.body);
        self.url = Some(fetched.final_url);
        Ok(())
    }

    /// Where `about:downloads` gets its list (see
    /// [`DownloadsSource`]); every tab of one `core` shares one source.
    pub fn set_downloads_source(&mut self, source: Option<Arc<DownloadsSource>>) {
        self.downloads = source;
    }

    pub fn downloads_source(&self) -> Option<&Arc<DownloadsSource>> {
        self.downloads.as_ref()
    }

    /// Loads the built-in page for `url` if it is one (`about:blank`,
    /// `about:credits`, `about:downloads`), returning whether it was --
    /// never touching the network. The downloads page reads the downloads
    /// process over its socket, quickly and with a hard time bound (a
    /// hung process must not stall the session), and falls back to the
    /// "service is not running" page rather than failing the navigation.
    pub(crate) fn load_built_in(&mut self, url: &str) -> bool {
        let html = if let Some(html) = built_in_page(url) {
            html
        } else if is_downloads_url(url) {
            let locale = crate::credits::locale_from_url(url);
            match self.downloads.as_ref().map(|source| source.fetch_quick()) {
                Some(Ok(transfers)) => {
                    downloads_html(&DownloadsView::Transfers(&transfers), locale)
                }
                _ => downloads_html(&DownloadsView::Unavailable, locale),
            }
        } else {
            return false;
        };
        self.load_html(&html);
        self.url = Some(url.to_string());
        true
    }

    /// Replaces the current document with `html` *keeping the scroll
    /// position* (clamped to what still exists) -- for a live-updating
    /// built-in page such as `about:downloads`, where a reader halfway down
    /// a long list must not be thrown back to the top every half second.
    /// The URL is left as it is.
    pub(crate) fn refresh_html(&mut self, html: &str) {
        let scroll = self.scroll_y;
        self.load_html(html);
        let max_scroll = (self.fragment.height - self.viewport_height).max(0.0);
        self.scroll_y = scroll.min(max_scroll);
    }

    /// Loads `html` directly, with no network fetch -- used by tests,
    /// and by `blueice-core` for its initial blank/about page.
    pub fn load_html_str(&mut self, html: &str, url: Option<String>) {
        self.load_html(html);
        self.url = url;
    }

    /// The gated navigation completion path, per `phase-7-local-ai/PLAN.md`'s
    /// "Wiring design": `session.
    /// rs`'s background thread does the actual gatekeeper round trips
    /// and the fetch itself (never touching `Page` state, since it
    /// doesn't run on the main thread); once that's all cleared, this
    /// applies the already-fetched `html` -- parse/cascade/layout only,
    /// no network -- exactly like [`Page::load_html_str`] does, plus
    /// recording `url`. Takes `_clearance` purely for its compile-time
    /// effect (see [`crate::gatekeeper_client::GatekeeperClearance`]'s
    /// own docs): there is no public, non-gated way to reach this
    /// method from outside the crate, so skipping the gate for a real
    /// (non-built-in, non-test) navigation is a compile error, not a
    /// runtime convention a differently-written caller could omit.
    pub(crate) fn apply_fetched(
        &mut self,
        _clearance: crate::gatekeeper_client::GatekeeperClearance,
        url: &str,
        html: &str,
    ) {
        self.load_html(html);
        self.url = Some(url.to_string());
    }

    pub fn resize(&mut self, width: f64, height: f64) {
        self.viewport_width = width;
        self.viewport_height = height;
        self.restyle_and_relayout();
    }

    pub fn scroll_by(&mut self, delta_y: f64) {
        let max_scroll = (self.fragment.height - self.viewport_height).max(0.0);
        self.scroll_y = (self.scroll_y + delta_y).clamp(0.0, max_scroll);
    }

    /// Hit-tests a click at viewport coordinates (already relative to
    /// what's currently visible; the current scroll offset is applied
    /// here to reach content coordinates) against the layout tree,
    /// returning the URL to follow if the click landed on an `<a
    /// href>` (the clicked node itself or any ancestor up to the
    /// nearest one). Relative links are resolved against the current
    /// page URL when it is an absolute, hierarchical URL.
    pub fn click(&self, x: f64, y: f64) -> Option<String> {
        let node = self.click_target(x, y)?;
        nearest_link_href(&self.doc, node).map(|href| self.resolve_link_href(href))
    }

    /// Returns the current DOM target for a pointer click. Core obtains this
    /// before it invokes BlueJS listeners, so a listener may mutate/remove the
    /// target while the browser still retains the pre-dispatch default action
    /// (for example, a link navigation) to apply unless it is prevented.
    pub fn click_target(&self, x: f64, y: f64) -> Option<NodeId> {
        let content_y = y + self.scroll_y;
        hit_test(&self.fragment, x, content_y)
    }

    /// The live element receiving an owner-originated click. Text fragments
    /// hit-test to text nodes, but the first event profile exposes element
    /// listeners, so route to their nearest element ancestor.
    pub(crate) fn click_event_target(&self, x: f64, y: f64) -> Option<NodeId> {
        let node = hit_test(&self.fragment, x, y + self.scroll_y)?;
        self.event_element_target(node)
    }

    pub(crate) fn event_element_target(&self, mut node: NodeId) -> Option<NodeId> {
        if !self.doc.contains(node) {
            return None;
        }
        loop {
            if matches!(self.doc.data(node), NodeData::Element { .. }) {
                return Some(node);
            }
            node = self.doc.parent(node)?;
        }
    }

    /// Hit-tests a pointer move the same way [`Page::click`] hit-tests
    /// a click, becoming the single source of truth for "what's
    /// hovered" -- see `phase-1-ai-representation-layer/PLAN.md` §4.
    /// Moving off all content clears the hover state, same as a real
    /// pointer leaving the window's content area.
    pub fn hover_at(&mut self, x: f64, y: f64) {
        let content_y = y + self.scroll_y;
        self.hovered = hit_test(&self.fragment, x, content_y);
    }

    /// Sets or clears (`None`) the highlighted node -- rendered as an
    /// outline derived fresh from that node's current bounds on every
    /// [`Page::render`] call, per the AI-to-human sync direction
    /// `phase-1-ai-representation-layer/PLAN.md` §4 describes.
    pub fn set_highlight(&mut self, id: Option<NodeId>) {
        self.highlighted = id;
    }

    /// Applies `action` to the element addressed by `id` -- see
    /// [`NodeAction`]'s own docs for what each variant does. Returns
    /// the URL to navigate to when `action` is [`NodeAction::Click`]
    /// on a link, same shape as [`Page::click`]'s return value (and the
    /// same relative-link resolution), so a caller drives both the same
    /// way. A stale or unknown `id` (e.g. from before the last
    /// navigation) is silently a no-op, not an error -- the same
    /// tolerance [`Page::click`] already has for a point that hits
    /// nothing.
    pub fn act(&mut self, id: NodeId, action: NodeAction) -> Option<String> {
        if !self.doc.contains(id) {
            return None;
        }
        match action {
            NodeAction::Click => {
                nearest_link_href(&self.doc, id).map(|href| self.resolve_link_href(href))
            }
            NodeAction::Focus => {
                self.focused = Some(id);
                None
            }
            NodeAction::SetValue(value) => {
                if let NodeData::Element { attributes, .. } = self.doc.data_mut(id) {
                    match attributes.iter_mut().find(|(k, _)| k == "value") {
                        Some((_, existing)) => *existing = value,
                        None => attributes.push(("value".to_string(), value)),
                    }
                }
                // `load_html` (the only other path that mutates `doc`)
                // always relayouts afterward; this in-place mutation was
                // missed. Inert today since nothing in blueice-layout/
                // blueice-paint reads an element's `value` attribute
                // yet, but the render pass and AI snapshot would
                // otherwise silently go stale relative to `dom_dump()`
                // (which reads `doc` live) the moment layout starts
                // rendering input values.
                self.relayout();
                None
            }
            NodeAction::ScrollIntoView => {
                if let Some(bounds) = find_fragment_bounds(&self.fragment, id, 0.0, 0.0) {
                    let max_scroll = (self.fragment.height - self.viewport_height).max(0.0);
                    self.scroll_y = bounds.y.clamp(0.0, max_scroll);
                }
                None
            }
        }
    }

    /// Resolves an anchor's raw `href` using the current document URL.
    /// Test-only pages and built-in pages may have no usable hierarchical
    /// base; in that case preserve the raw target, so the session's normal
    /// scheme validation reports an invalid target rather than silently
    /// inventing a destination.
    fn resolve_link_href(&self, href: String) -> String {
        self.url
            .as_deref()
            .and_then(|base| Url::parse(base).ok())
            .and_then(|base| base.join(&href).ok())
            .map(|url| url.to_string())
            .unwrap_or(href)
    }

    /// A snapshot of the AI-facing representation
    /// (`phase-1-ai-representation-layer/PLAN.md`'s schema,
    /// implemented per `phase-5-ai-representation-output/PLAN.md`),
    /// extracted from this exact `Page` state -- `generation` is
    /// supplied by the caller (`session.rs`'s own frame-generation
    /// counter) so a snapshot and the `FrameReady` sent alongside it
    /// can share the same number, which is what makes "same render
    /// pass" a checkable property rather than an assertion.
    pub fn snapshot(&self, generation: u64, tab_id: u64) -> AiSnapshot {
        crate::ai_snapshot::build(self, generation, tab_id)
    }

    /// The full DOM tree, in `blueice_dom::dump`'s canonical text
    /// format -- unlike [`Page::snapshot`], nothing is filtered out
    /// (no semantic-role requirement, no `display:none` exclusion),
    /// since a structural comparison against a real browser's DOM
    /// (the Chromium differential-testing harness, `TEST_PLAN.md`)
    /// needs the whole tree, not the AI-facing subset of it.
    pub fn dom_dump(&self) -> String {
        blueice_dom::dump(&self.doc)
    }

    /// Read-only access to this page's DOM tree -- for a caller (e.g.
    /// `crate::automation_service`'s locator resolution) that needs to
    /// walk/match against real document structure rather than the
    /// already-serialized [`Page::dom_dump`] text or the semantic-role
    /// AI snapshot. Never `&mut`: mutating a page's DOM must go through
    /// one of `Page`'s own narrow, invariant-preserving methods, not an
    /// arbitrary external borrow.
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// Resolves the first element whose literal `id` attribute matches the
    /// page-script request. This is crate-visible only: script authority must
    /// enter through the core-owned IPC dispatcher rather than letting an
    /// arbitrary caller mutate a page's DOM directly.
    pub(crate) fn script_get_element_by_id(&self, id: &str) -> Option<NodeId> {
        find_element_by_id(&self.doc, self.doc.root(), id)
    }

    /// Mints one stable child-private handle for a node in this document.
    /// Handles are process-unique, but resolve only in the page that minted
    /// them; they are not DOM `NodeId`s or page JavaScript values.
    pub(crate) fn script_handle_for_node(&mut self, node: NodeId) -> u64 {
        assert!(
            self.doc.contains(node),
            "cannot mint a handle for a foreign DOM node"
        );
        if let Some(handle) = self.script_node_handles.get(&node) {
            return *handle;
        }
        let handle = NEXT_SCRIPT_NODE_HANDLE
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
                next.checked_add(1)
            })
            .expect("script node handle space exhausted");
        self.script_nodes.insert(handle, node);
        self.script_node_handles.insert(node, handle);
        handle
    }

    /// Converts a core hit-test NodeId into the same child-private handle
    /// used by script IPC, if the hit still belongs to this live document.
    #[cfg(unix)]
    pub(crate) fn script_handle_for_raw_node(&mut self, raw: u64) -> Option<u64> {
        let node = NodeId::from_u64(raw);
        self.doc
            .contains(node)
            .then(|| self.script_handle_for_node(node))
    }

    /// Checks whether a child-private node handle still belongs to this
    /// document. Detached nodes remain valid until their subtree is removed.
    pub(crate) fn script_validate_node(&self, node: u64) -> Result<(), String> {
        self.script_node(node).map(|_| ())
    }

    /// Creates a detached element for the page-script IPC surface.
    pub(crate) fn script_create_element(&mut self, tag_name: String) -> Result<NodeId, String> {
        if tag_name.is_empty() {
            return Err("element tag name must not be empty".to_string());
        }
        Ok(self.doc.create_node(NodeData::Element {
            tag_name,
            attributes: Vec::new(),
        }))
    }

    /// Creates a detached text node for the page-script IPC surface.
    pub(crate) fn script_create_text_node(&mut self, data: String) -> NodeId {
        self.doc.create_node(NodeData::Text { data })
    }

    /// Appends a detached child after validating that both raw IPC handles
    /// belong to this document and cannot produce a malformed DOM tree.
    pub(crate) fn script_append_child(&mut self, parent: u64, child: u64) -> Result<(), String> {
        let parent = self.script_node(parent)?;
        let child = self.script_node(child)?;
        if parent == child {
            return Err("a node cannot be appended to itself".to_string());
        }
        if child == self.doc.root() {
            return Err("the document root cannot be appended".to_string());
        }
        if matches!(self.doc.data(parent), NodeData::Text { .. }) {
            return Err("a text node cannot have children".to_string());
        }
        if self.doc.parent(child).is_some() {
            return Err("the child node is already attached".to_string());
        }
        self.doc.append_child(parent, child);
        // Newly created elements have no computed style until they join this
        // document. Recompute author/UA styles before layout and paint.
        self.recascade();
        self.relayout();
        Ok(())
    }

    /// Returns the recursive text content for one live page-script node.
    pub(crate) fn script_text_content(&self, node: u64) -> Result<String, String> {
        Ok(node_text_content(&self.doc, self.script_node(node)?))
    }

    /// Returns a snapshot of the current document's recursive text content for
    /// the first read-only BlueJS page binding. The value is copied into the
    /// realm callback at binding installation, so it grants neither a DOM
    /// reference nor a cross-document handle to the VM.
    pub(crate) fn script_document_text_content(&self) -> String {
        node_text_content(&self.doc, self.doc.root())
    }

    /// Implements the narrow page-script `textContent` setter. Existing child
    /// subtrees are removed before a non-empty replacement text node is
    /// attached, matching the DOM operation's observable tree replacement.
    pub(crate) fn script_set_text_content(
        &mut self,
        node: u64,
        value: String,
    ) -> Result<(), String> {
        let node = self.script_node(node)?;
        if let NodeData::Text { data } = self.doc.data_mut(node) {
            *data = value;
        } else {
            let children = self.doc.children(node).collect::<Vec<_>>();
            for child in children {
                self.doc.remove_subtree(child);
            }
            if !value.is_empty() {
                let text = self.doc.create_node(NodeData::Text { data: value });
                self.doc.append_child(node, text);
            }
        }
        self.relayout();
        Ok(())
    }

    fn script_node(&self, raw: u64) -> Result<NodeId, String> {
        self.script_nodes
            .get(&raw)
            .copied()
            .filter(|node| self.doc.contains(*node))
            .ok_or_else(|| "unknown script node handle".to_string())
    }

    pub(crate) fn doc(&self) -> &Document {
        &self.doc
    }

    /// The first node ID a subsequent replacement document would have to use
    /// to avoid reusing any ID currently present in this page.
    pub(crate) fn next_node_id(&self) -> u64 {
        self.doc.next_node_id()
    }

    pub(crate) fn fragment(&self) -> &Fragment {
        &self.fragment
    }

    pub(crate) fn styles(&self) -> &HashMap<NodeId, ComputedStyle> {
        &self.styles
    }

    pub(crate) fn hovered(&self) -> Option<NodeId> {
        self.hovered
    }

    pub(crate) fn focused(&self) -> Option<NodeId> {
        self.focused
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// Returns this document's explicitly opted-in BlueTS script declarations
    /// in source order. The result has no loader, origin, capability, or
    /// execution authority; an external `src` remains only a declaration for
    /// a future authorized page-script loader.
    pub fn blue_ts_script_declarations(&self) -> Vec<crate::script::BlueTsPageScriptDeclaration> {
        crate::script::discover_blue_ts_page_scripts(&self.doc)
    }

    /// Returns supported standard JavaScript declarations in source order.
    /// Like the BlueTS accessor, this is observation only: an external `src`
    /// remains inert until a core-owned host authorizes a closed source graph.
    pub fn blue_js_script_declarations(&self) -> Vec<crate::script::BlueJsPageScriptDeclaration> {
        crate::script::discover_blue_js_page_scripts(&self.doc)
    }

    /// Returns every supported page-script declaration under one document-order
    /// sequence. Only the launcher-supervised shared BlueTS/JavaScript host
    /// consumes this inventory; it remains an observation API with no source
    /// loader, compiler-profile, DOM, or execution authority.
    pub fn combined_page_script_declarations(
        &self,
    ) -> Vec<crate::script::CombinedPageScriptDeclaration> {
        crate::script::discover_combined_page_scripts(&self.doc)
    }

    /// The identity of the currently loaded document within this page.
    ///
    /// This is intentionally crate-visible: it is a core lifecycle token, not
    /// web-observable state. It lets the script host invalidate a realm even
    /// when a navigation keeps the same origin.
    pub(crate) fn document_generation(&self) -> u64 {
        self.document_generation
    }

    pub(crate) fn frame_generation(&self) -> u64 {
        self.frame_generation
    }

    pub(crate) fn advance_frame_generation(&mut self) -> u64 {
        self.frame_generation += 1;
        self.frame_generation
    }

    /// A replacement or restored document must invalidate the previous realm.
    pub(crate) fn continue_tab_generations_from(&mut self, previous: &Self) {
        self.document_generation = previous.document_generation.wrapping_add(1);
        self.frame_generation = previous.frame_generation;
        self.script_nodes.clear();
        self.script_node_handles.clear();
    }

    pub fn viewport_size(&self) -> (f64, f64) {
        (self.viewport_width, self.viewport_height)
    }

    pub fn scroll_y(&self) -> f64 {
        self.scroll_y
    }

    pub fn render(&self) -> Frame {
        let mut frame = paint(&self.fragment, &self.styles);
        if let Some(id) = self.highlighted {
            if let Some(bounds) = find_fragment_bounds(&self.fragment, id, 0.0, 0.0) {
                frame.commands.extend(highlight_border_commands(bounds));
            }
        }
        frame
    }

    /// Rasterizes the full page, then crops to the current viewport at
    /// the current scroll offset -- see module docs for why this is
    /// how "scrolling" works without real overflow-clipped layout.
    pub fn render_visible(&self) -> Pixmap {
        let full = rasterize(&self.render());
        crop(
            &full,
            self.scroll_y,
            self.viewport_width,
            self.viewport_height,
        )
    }
}

fn find_element_by_id(document: &Document, node: NodeId, id: &str) -> Option<NodeId> {
    if matches!(
        document.data(node),
        NodeData::Element { attributes, .. }
            if attributes.iter().any(|(name, value)| name == "id" && value == id)
    ) {
        return Some(node);
    }
    document
        .children(node)
        .find_map(|child| find_element_by_id(document, child, id))
}

fn node_text_content(document: &Document, node: NodeId) -> String {
    match document.data(node) {
        NodeData::Text { data } => data.clone(),
        NodeData::Document | NodeData::Element { .. } => document
            .children(node)
            .map(|child| node_text_content(document, child))
            .collect(),
    }
}

fn crop(pixmap: &Pixmap, top: f64, width: f64, height: f64) -> Pixmap {
    let top = top.round().max(0.0) as u32;
    let w = (width.round().max(0.0) as u32).min(pixmap.width.max(1));
    let h = height.round().max(0.0) as u32;
    let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
    for row in 0..h {
        let src_row = top + row;
        if src_row < pixmap.height {
            let start = ((src_row * pixmap.width) * 4) as usize;
            let end = start + (w as usize * 4);
            pixels.extend_from_slice(&pixmap.pixels[start..end.min(pixmap.pixels.len())]);
            pixels.resize((row as usize + 1) * w as usize * 4, 255);
        } else {
            pixels.extend(std::iter::repeat_n(255u8, w as usize * 4));
        }
    }
    Pixmap {
        width: w,
        height: h,
        pixels,
    }
}

/// Finds `id`'s own fragment and resolves its bounds to document-
/// content coordinates (accumulating each ancestor's offset the same
/// way `blueice-paint`'s own tree walk does -- a `Fragment`'s `x`/`y`
/// are relative to its parent, not absolute) -- `None` if `id` has no
/// fragment at all, which is exactly right for a `display:none`
/// subtree (dropped entirely by layout, per `research/layout.md`) or a
/// stale ID from before the last navigation. Shared by
/// [`Page::render`]'s highlight overlay, [`Page::act`]'s
/// `ScrollIntoView`, and `ai_snapshot`'s bounds extraction, so the
/// three never disagree about where a node actually is.
pub(crate) fn find_fragment_bounds(
    fragment: &Fragment,
    id: NodeId,
    offset_x: f64,
    offset_y: f64,
) -> Option<blueice_ipc::Bounds> {
    let x = offset_x + fragment.x;
    let y = offset_y + fragment.y;
    if fragment.node == Some(id) {
        return Some(blueice_ipc::Bounds {
            x,
            y,
            width: fragment.width,
            height: fragment.height,
        });
    }
    fragment
        .children
        .iter()
        .find_map(|child| find_fragment_bounds(child, id, x, y))
}

const HIGHLIGHT_COLOR: Color = Color::Rgba(255, 149, 0, 255);
const HIGHLIGHT_THICKNESS: f64 = 2.0;

/// A four-edge outline around `bounds`, built from ordinary
/// `PaintCommand::BorderEdge`s rather than a new paint-command variant
/// -- an AI-requested highlight is an interaction-layer concept
/// `Page` owns, not a CSS box-model feature `blueice-paint` needs to
/// know about.
fn highlight_border_commands(bounds: blueice_ipc::Bounds) -> Vec<PaintCommand> {
    let blueice_ipc::Bounds {
        x,
        y,
        width,
        height,
    } = bounds;
    let t = HIGHLIGHT_THICKNESS;
    vec![
        PaintCommand::BorderEdge {
            rect: Rect {
                x,
                y,
                width,
                height: t,
            },
            color: HIGHLIGHT_COLOR,
        },
        PaintCommand::BorderEdge {
            rect: Rect {
                x: x + width - t,
                y,
                width: t,
                height,
            },
            color: HIGHLIGHT_COLOR,
        },
        PaintCommand::BorderEdge {
            rect: Rect {
                x,
                y: y + height - t,
                width,
                height: t,
            },
            color: HIGHLIGHT_COLOR,
        },
        PaintCommand::BorderEdge {
            rect: Rect {
                x,
                y,
                width: t,
                height,
            },
            color: HIGHLIGHT_COLOR,
        },
    ]
}

fn hit_test(fragment: &Fragment, x: f64, y: f64) -> Option<NodeId> {
    hit_test_rec(fragment, x, y, 0.0, 0.0)
}

fn hit_test_rec(
    fragment: &Fragment,
    x: f64,
    y: f64,
    offset_x: f64,
    offset_y: f64,
) -> Option<NodeId> {
    let fx = offset_x + fragment.x;
    let fy = offset_y + fragment.y;
    if x < fx || y < fy || x > fx + fragment.width || y > fy + fragment.height {
        return None;
    }
    for child in &fragment.children {
        if let Some(hit) = hit_test_rec(child, x, y, fx, fy) {
            return Some(hit);
        }
    }
    fragment.node
}

fn nearest_link_href(doc: &Document, mut node: NodeId) -> Option<String> {
    loop {
        if let NodeData::Element {
            tag_name,
            attributes,
        } = doc.data(node)
        {
            if tag_name == "a" {
                if let Some((_, href)) = attributes.iter().find(|(k, _)| k == "href") {
                    return Some(href.clone());
                }
            }
        }
        node = doc.parent(node)?;
    }
}

/// The HTML for `url`, for the small set of `about:` URLs `navigate`
/// serves locally instead of fetching over the network -- `None` for
/// any other URL (including unrecognized `about:` ones, which aren't
/// treated as built-in pages here). Owned `String`, not `&'static
/// str`: the credits page is generated per request from `blueice-i18n`
/// at whatever locale the URL's `?lang=` parameter asks for
/// (`credits::locale_from_url`), not a single fixed literal.
pub(crate) fn built_in_page(url: &str) -> Option<String> {
    if url == "about:blank" {
        return Some(String::new());
    }
    if url == crate::credits::CREDITS_URL
        || url.starts_with(&format!("{}?", crate::credits::CREDITS_URL))
    {
        return Some(crate::credits::credits_html(
            crate::credits::locale_from_url(url),
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use blueice_paint::PaintCommand;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn new_page_is_blank_with_no_url() {
        let page = Page::new(320.0, 200.0);
        assert_eq!(page.url(), None);
        assert!(page.render().commands.is_empty());
    }

    #[test]
    fn load_html_str_sets_url_and_renders_content() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str("<p>hi</p>", Some("about:blank".to_string()));
        assert_eq!(page.url(), Some("about:blank"));
        assert!(page
            .render()
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::Text { text, .. } if text == "hi")));
    }

    #[test]
    fn page_exposes_only_explicit_blue_ts_script_declarations() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(
            r#"
                <script>const javascript = true;</script>
                <script type="application/x-blueice-typescript">const typed: number = 42;</script>
                <script type="application/x-blueice-typescript-module" src="/module.ts"></script>
            "#,
            Some("https://example.test/".to_string()),
        );

        assert_eq!(
            page.blue_ts_script_declarations(),
            vec![
                crate::script::BlueTsPageScriptDeclaration::Inline {
                    ordinal: 0,
                    kind: crate::script::direct_page::DirectPageScriptKind::Classic,
                    source: "const typed: number = 42;".to_string(),
                },
                crate::script::BlueTsPageScriptDeclaration::External {
                    ordinal: 1,
                    kind: crate::script::direct_page::DirectPageScriptKind::Module,
                    src: "/module.ts".to_string(),
                },
            ]
        );
    }

    #[test]
    fn page_exposes_standard_javascript_declarations_separately_from_bluets() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(
            r#"
                <script>const javascript = true;</script>
                <script type="module">export const module = true;</script>
                <script type="application/x-blueice-typescript">const typed: number = 42;</script>
            "#,
            Some("https://example.test/".to_string()),
        );

        assert_eq!(
            page.blue_js_script_declarations(),
            vec![
                crate::script::BlueJsPageScriptDeclaration::Inline {
                    ordinal: 0,
                    kind: crate::script::BlueJsPageScriptKind::Classic,
                    source: "const javascript = true;".to_string(),
                },
                crate::script::BlueJsPageScriptDeclaration::Inline {
                    ordinal: 1,
                    kind: crate::script::BlueJsPageScriptKind::Module,
                    source: "export const module = true;".to_string(),
                },
            ]
        );
    }

    #[test]
    fn navigate_to_about_credits_loads_the_built_in_credits_page_without_network() {
        let mut page = Page::new(320.0, 200.0);
        page.navigate("about:credits").unwrap();
        assert_eq!(page.url(), Some("about:credits"));
        let text = all_text(&page.render());
        assert!(
            text.contains("Chromium"),
            "must reproduce the Chromium BSD-3-Clause notice: {text}"
        );
        assert!(text.contains("Gecko"), "must credit Gecko: {text}");
        assert!(
            text.contains("DejaVu"),
            "must credit the bundled DejaVu font: {text}"
        );
    }

    #[test]
    fn navigate_to_about_credits_with_a_lang_parameter_loads_the_localized_credits_page() {
        let mut page = Page::new(320.0, 200.0);
        page.navigate("about:credits?lang=zh-TW").unwrap();
        assert_eq!(page.url(), Some("about:credits?lang=zh-TW"));
        let text = all_text(&page.render());
        assert!(
            text.contains("關於"),
            "must render the localized page: {text}"
        );
    }

    #[test]
    fn navigating_never_reuses_a_nodeid_from_the_previous_document() {
        // Regression: `NodeIdAllocator` used to live on `Document`
        // itself, restarting at 0 every time `load_html` built a fresh
        // `Document` -- so a client that cached a NodeId before this
        // navigation and acted on it afterward could get silently
        // redirected to whatever unrelated node the recycled ID now
        // happened to belong to, instead of a safe "doesn't exist"
        // (plan §1's stable-ID-across-mutations requirement).
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str("<p>first</p>", None);
        let stale_id = page.doc().root();
        let first_next_id = page.doc().next_node_id();

        page.load_html_str("<p>second</p>", None);

        assert!(
            !page.doc().contains(stale_id),
            "a NodeId real in the previous document must not resolve to anything in the new one"
        );
        assert!(page.doc().next_node_id() >= first_next_id, "the new document's allocator must continue from where the old one left off, not restart at 0");
    }

    fn find_by_tag(doc: &Document, root: NodeId, tag: &str) -> Option<NodeId> {
        if let NodeData::Element { tag_name, .. } = doc.data(root) {
            if tag_name == tag {
                return Some(root);
            }
        }
        doc.children(root).find_map(|c| find_by_tag(doc, c, tag))
    }

    #[test]
    fn act_set_value_updates_the_value_attribute() {
        // No existing test exercised `NodeAction::SetValue` at all. Its
        // handler was also found to skip the `relayout()` call every
        // other `doc`-mutating path makes (harmless today since nothing
        // in blueice-layout/blueice-paint reads an input's value yet, so
        // there's no *observable* effect to assert on here beyond "it
        // doesn't panic" -- but the call is now in place for whenever
        // layout does start reading it).
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(r#"<input type="text">"#, None);
        let input_id = find_by_tag(page.doc(), page.doc().root(), "input").unwrap();

        page.act(input_id, NodeAction::SetValue("hello".to_string()));

        let NodeData::Element { attributes, .. } = page.doc().data(input_id) else {
            panic!("expected an element")
        };
        assert!(attributes.contains(&("value".to_string(), "hello".to_string())));
    }

    #[test]
    fn navigate_to_about_blank_loads_an_empty_page_without_network() {
        let mut page = Page::new(320.0, 200.0);
        page.navigate("about:blank").unwrap();
        assert_eq!(page.url(), Some("about:blank"));
        assert!(page.render().commands.is_empty());
    }

    #[test]
    fn dom_dump_matches_blueice_doms_own_dump_of_the_same_document() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(r#"<div class="x"><p>hi</p></div>"#, None);
        assert_eq!(page.dom_dump(), blueice_dom::dump(page.doc()));
        assert!(page.dom_dump().contains("<div>"));
    }

    #[test]
    fn dom_dump_includes_nodes_the_ai_snapshot_would_exclude() {
        // a bare <div> has no semantic role, so Page::snapshot excludes
        // it entirely -- dom_dump must not apply that filter.
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(r#"<div style="background-color: red;">x</div>"#, None);
        assert!(page.dom_dump().contains("<div>"));
        assert!(page.snapshot(0, 1).nodes.is_empty());
    }

    #[test]
    fn script_appended_element_receives_author_style_before_rasterization() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(
            "<style>span { display: block; width: 100px; height: 30px; background-color: red; }</style><div id='target'></div>",
            None,
        );
        let mut static_page = Page::new(320.0, 200.0);
        static_page.load_html_str(
            "<style>span { display: block; width: 100px; height: 30px; background-color: red; }</style><div id='target'><span></span></div>",
            None,
        );
        assert_eq!(
            static_page.render_visible().get_pixel(0, 0),
            [255, 0, 0, 255]
        );
        let baseline = page.render_visible();
        let parent = page.script_get_element_by_id("target").unwrap();
        let child = page.script_create_element("span".to_string()).unwrap();
        let parent = page.script_handle_for_node(parent);
        let child = page.script_handle_for_node(child);
        page.script_append_child(parent, child).unwrap();
        let appended = page.render_visible();
        assert_ne!(baseline.get_pixel(0, 0), appended.get_pixel(0, 0));
        assert_eq!(appended.get_pixel(0, 0), [255, 0, 0, 255]);
    }

    fn all_text(frame: &Frame) -> String {
        frame
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn navigate_fetches_over_the_network_and_loads_the_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = "<p>fetched</p>";
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .unwrap();
        });
        let mut page = Page::new(320.0, 200.0);
        page.navigate(&format!("http://{addr}")).unwrap();
        assert!(page
            .render()
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::Text { text, .. } if text == "fetched")));
    }

    fn distinct_line_count(frame: &Frame) -> usize {
        let mut ys: Vec<i64> = frame
            .commands
            .iter()
            .filter_map(|c| match c {
                PaintCommand::Text { y, .. } => Some(y.round() as i64),
                _ => None,
            })
            .collect();
        ys.sort_unstable();
        ys.dedup();
        ys.len()
    }

    #[test]
    fn resize_relayouts_at_the_new_width() {
        let mut page = Page::new(1000.0, 200.0);
        page.load_html_str("<p>aaaa bbbb cccc dddd eeee</p>", None);
        let wide_lines = distinct_line_count(&page.render());
        page.resize(50.0, 200.0);
        let narrow_lines = distinct_line_count(&page.render());
        assert!(
            narrow_lines > wide_lines,
            "a much narrower viewport must wrap onto more lines"
        );
    }

    #[test]
    fn scroll_clamps_to_the_content_range() {
        let mut page = Page::new(100.0, 20.0);
        page.load_html_str("<div style=\"height: 500px;\"></div>", None);
        page.scroll_by(-100.0);
        assert_eq!(page.scroll_y(), 0.0, "cannot scroll above the top");
        page.scroll_by(10_000.0);
        assert!(
            page.scroll_y() > 0.0 && page.scroll_y() <= 500.0,
            "cannot scroll past the bottom of the content"
        );
    }

    #[test]
    fn click_on_a_link_returns_its_href() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(r#"<a href="https://example.com/next">click me</a>"#, None);
        // the link is the only content, at the top-left of the page
        assert_eq!(
            page.click(2.0, 2.0),
            Some("https://example.com/next".to_string())
        );
    }

    #[test]
    fn click_on_nested_content_inside_a_link_still_finds_the_href() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(r#"<a href="/x"><b>bold link text</b></a>"#, None);
        assert_eq!(page.click(2.0, 2.0), Some("/x".to_string()));
    }

    #[test]
    fn clicking_a_relative_link_resolves_it_against_the_current_page_url() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(
            r#"<a href="../next?q=blue#section">next</a>"#,
            Some("https://example.com/guide/start/index.html?old=query".to_string()),
        );

        assert_eq!(
            page.click(2.0, 2.0),
            Some("https://example.com/guide/next?q=blue#section".to_string())
        );
    }

    #[test]
    fn acting_on_a_relative_link_uses_the_same_resolution_as_a_pointer_click() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(
            r#"<a href="/downloads/file.zip">file</a>"#,
            Some("https://example.com/guide/start".to_string()),
        );
        let link_id = page.snapshot(0, 1).nodes[0].id;

        assert_eq!(
            page.act(NodeId::from_u64(link_id), NodeAction::Click),
            Some("https://example.com/downloads/file.zip".to_string())
        );
    }

    #[test]
    fn click_outside_any_link_returns_none() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str("<p>no links here</p>", None);
        assert_eq!(page.click(2.0, 2.0), None);
    }

    #[test]
    fn click_past_the_end_of_the_content_returns_none() {
        let mut page = Page::new(320.0, 200.0);
        page.load_html_str(r#"<a href="/x">hi</a>"#, None);
        assert_eq!(page.click(300.0, 190.0), None);
    }

    #[test]
    fn render_visible_crops_to_the_viewport_size() {
        let mut page = Page::new(50.0, 30.0);
        page.load_html_str(
            "<div style=\"height: 500px; background-color: red;\"></div>",
            None,
        );
        let visible = page.render_visible();
        assert_eq!(visible.width, 50);
        assert_eq!(visible.height, 30);
    }

    #[test]
    fn render_visible_shows_content_at_the_current_scroll_offset() {
        let mut page = Page::new(20.0, 10.0);
        page.load_html_str(
            "<div style=\"height: 10px; background-color: red;\"></div><div style=\"height: 10px; background-color: blue;\"></div>",
            None,
        );
        let top = page.render_visible();
        assert_eq!(
            top.get_pixel(0, 0),
            [255, 0, 0, 255],
            "scrolled to top, red div is visible"
        );

        page.scroll_by(10.0);
        let scrolled = page.render_visible();
        assert_eq!(
            scrolled.get_pixel(0, 0),
            [0, 0, 255, 255],
            "scrolled down 10px, blue div is now visible"
        );
    }
}
