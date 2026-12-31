// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Core DOM tree: node identity and tree structure.
//!
//! Every node gets a [`NodeId`] assigned eagerly at construction from a
//! monotonic counter, never reused. See
//! `development/browser_core/research/dom.md`: Blink's `DOMNodeId` is the
//! closest prior art, but assigns lazily on first request; BlueIce
//! assigns eagerly since every node needs a stable ID from creation
//! (plan §1), not just the ones that happen to need one later.

use std::collections::HashMap;

mod snapshot;

/// Stable identity for a DOM node, assigned once at construction and
/// never reused -- a monotonic counter, not a slab/array index, so a
/// freed node's ID can never be handed to an unrelated later node (the
/// ABA hazard a reused index would create).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(u64);

impl NodeId {
    /// The raw counter value -- needed wherever a `NodeId` has to
    /// cross a boundary that can't carry the type itself, e.g.
    /// `phase-5-ai-representation-output/PLAN.md`'s `AiNode::id`,
    /// serialized over `blueice-ipc`'s wire protocol as a plain `u64`.
    pub fn as_u64(&self) -> u64 {
        self.0
    }

    /// Reconstructs a `NodeId` from a raw value previously obtained
    /// from [`NodeId::as_u64`] -- for turning a client-supplied
    /// integer (e.g. `phase-5-ai-representation-output/PLAN.md`'s
    /// `ClientMessage::ActOn`) back into something [`Document`]'s
    /// lookups accept. Round-tripping a value this crate itself
    /// allocated is always well-formed; a value that was never
    /// allocated (or belongs to a different `Document`) simply won't
    /// match anything -- callers should check [`Document::contains`]
    /// rather than assume every `NodeId` resolves to a live node.
    pub fn from_u64(id: u64) -> NodeId {
        NodeId(id)
    }
}

#[derive(Debug, Clone, Default)]
struct NodeIdAllocator {
    next: u64,
}

impl NodeIdAllocator {
    fn allocate(&mut self) -> NodeId {
        let id = NodeId(self.next);
        self.next += 1;
        id
    }
}

/// A node's own content, independent of its position in the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeData {
    Document,
    Element {
        tag_name: String,
        attributes: Vec<(String, String)>,
    },
    Text {
        data: String,
    },
}

#[derive(Debug, Clone)]
struct NodeRecord {
    data: NodeData,
    parent: Option<NodeId>,
    first_child: Option<NodeId>,
    last_child: Option<NodeId>,
    next_sibling: Option<NodeId>,
    prev_sibling: Option<NodeId>,
}

/// A single document's DOM tree: owns every node and is the sole place
/// [`NodeId`]s are resolved to node data. Kept as a plain node table
/// (not `Rc<RefCell<..>>` cycles) so removed subtrees actually free
/// their memory rather than leaking on a reference cycle -- load-bearing
/// for `core`'s low-memory requirement (plan §1).
#[derive(Debug, Clone, Default)]
pub struct Document {
    allocator: NodeIdAllocator,
    nodes: HashMap<NodeId, NodeRecord>,
    root: Option<NodeId>,
    // Browser-owned display names are separate from author attributes. This
    // carries no path or bytes and survives frozen print-document cloning.
    file_names: HashMap<NodeId, Vec<String>>,
    // What changed since a consumer last took it; see [`Document::take_changes`].
    journal: Changes,
    // Counts every change made to this copy of the document, so a holder of another
    // copy can tell whether this one has moved on since it was copied.
    revision: u64,
    // Parsed without a doctype (or with a legacy one): CSS and layout keep their historical quirks.
    quirks: bool,
    // Shadow hosts and their shadow roots (`host -> root`). A root is a node of its own with no
    // parent; what is drawn is the *composed* tree, see [`Document::composed_children`].
    shadow_roots: HashMap<NodeId, NodeId>,
}

/// A node's data as it was before it was first touched in a journal period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Before {
    Element {
        tag_name: String,
        attributes: Vec<(String, String)>,
    },
    Text {
        data: String,
    },
}

/// Most entries a journal keeps before it gives up and reports `overflow`.
const JOURNAL_LIMIT: usize = 100_000;

/// One detachment recorded in [`Changes::detached`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Detached {
    pub parent: NodeId,
    pub child: NodeId,
    pub prev: Option<NodeId>,
    pub next: Option<NodeId>,
}

/// What happened to a document since [`Document::take_changes`] was last called,
/// for a consumer (the style system) that wants to redo only what changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Nodes whose data was handed out for mutation, with the data as it was before
    /// the first time. A node whose data ends up equal to this changed in no way.
    pub touched: HashMap<NodeId, Before>,
    /// `(parent, child)`: `child` was attached under `parent`.
    pub attached: Vec<(NodeId, NodeId)>,
    /// `child` was detached from `parent`, between `prev` and `next` (the siblings it
    /// had then, which may since have moved or gone).
    pub detached: Vec<Detached>,
    /// More happened than is worth tracking: treat everything as changed.
    pub overflow: bool,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        !self.overflow
            && self.touched.is_empty()
            && self.attached.is_empty()
            && self.detached.is_empty()
    }

    fn len(&self) -> usize {
        self.touched.len() + self.attached.len() + self.detached.len()
    }

    /// Appends a later change period, retaining the earliest contents of each node.
    pub fn absorb(&mut self, changes: Self) {
        if self.overflow {
            return;
        }
        if changes.overflow {
            *self = Self {
                overflow: true,
                ..Self::default()
            };
            return;
        }
        for (id, before) in changes.touched {
            self.touched.entry(id).or_insert(before);
        }
        self.attached.extend(changes.attached);
        self.detached.extend(changes.detached);
        self.check_limit();
    }

    fn check_limit(&mut self) {
        if self.len() > JOURNAL_LIMIT {
            *self = Self {
                overflow: true,
                ..Self::default()
            };
        }
    }
}

impl Document {
    /// The record of what changed since the last [`take_changes`](Self::take_changes), left in
    /// place.
    pub fn pending_changes(&self) -> &Changes {
        &self.journal
    }

    /// Takes (and clears) the record of what changed since the last call.
    pub fn take_changes(&mut self) -> Changes {
        std::mem::take(&mut self.journal)
    }

    fn note_attached(&mut self, parent: NodeId, child: NodeId) {
        if self.journal.overflow {
            return;
        }
        self.journal.attached.push((parent, child));
        self.journal.check_limit();
    }

    fn note_detached(&mut self, detached: Detached) {
        if self.journal.overflow {
            return;
        }
        self.journal.detached.push(detached);
        self.journal.check_limit();
    }
}

impl Document {
    pub fn file_control_names(&self, id: NodeId) -> &[String] {
        self.file_names.get(&id).map_or(&[], Vec::as_slice)
    }

    pub fn set_file_control_names(&mut self, id: NodeId, names: Vec<String>) {
        self.revision += 1;
        if self.contains(id) {
            if names.is_empty() {
                self.file_names.remove(&id);
                self.shadow_roots.remove(&id);
            } else {
                self.file_names.insert(id, names);
            }
        }
    }
    pub fn new() -> Self {
        Self::new_continuing_from(0)
    }

    /// Like [`Document::new`], but starts node-ID allocation at `next_id`
    /// instead of restarting at 0 -- for constructing a *replacement*
    /// document (e.g. after a navigation) whose `NodeId`s must never
    /// collide with, or be numerically confused with, IDs from the
    /// document it's replacing. Plan §1 requires stable `NodeId`s across
    /// mutations specifically so the AI-facing representation can
    /// reference elements reliably; a document that always restarted
    /// its own counter at 0 would let a client-cached ID from *before*
    /// a navigation silently resolve to an unrelated node afterward,
    /// rather than safely failing to resolve at all. Callers replacing
    /// a document should pass the old document's [`Document::next_node_id`].
    pub fn new_continuing_from(next_id: u64) -> Self {
        let mut doc = Document {
            allocator: NodeIdAllocator { next: next_id },
            ..Document::default()
        };
        let root = doc.create_node(NodeData::Document);
        doc.root = Some(root);
        doc
    }

    /// Makes `root` (a node with no parent) the shadow root of `host`. What `host` draws is then
    /// the root's tree, with the host's own children shown where its `<slot>`s are.
    pub fn attach_shadow(&mut self, host: NodeId, root: NodeId) {
        self.revision += 1;
        self.shadow_roots.insert(host, root);
        self.journal.overflow = true;
    }

    /// The shadow root `host` carries, if any.
    pub fn shadow_root(&self, host: NodeId) -> Option<NodeId> {
        self.shadow_roots.get(&host).copied()
    }

    /// The host of the shadow root `root`.
    pub fn shadow_host(&self, root: NodeId) -> Option<NodeId> {
        self.shadow_roots
            .iter()
            .find(|(_, r)| **r == root)
            .map(|(h, _)| *h)
    }

    /// Every shadow root, for tests that style a shadow tree by hand.
    pub fn shadow_roots_for_test(&self) -> Vec<NodeId> {
        self.shadow_roots.values().copied().collect()
    }

    /// Every element that carries a shadow root.
    pub fn shadow_hosts(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.shadow_roots.keys().copied()
    }

    /// Whether any element carries a shadow root.
    pub fn has_shadow_roots(&self) -> bool {
        !self.shadow_roots.is_empty()
    }

    /// The `slot` name of `node` (`""` for the default slot), for an element.
    fn slot_name(&self, node: NodeId) -> String {
        match self.data(node) {
            NodeData::Element { attributes, .. } => attributes
                .iter()
                .find(|(k, _)| k == "slot")
                .map_or_else(String::new, |(_, v)| v.clone()),
            _ => String::new(),
        }
    }

    fn is_slot(&self, node: NodeId) -> bool {
        matches!(self.data(node), NodeData::Element { tag_name, .. } if tag_name == "slot")
    }

    /// The root of the tree `node` is in (a shadow root, or the document).
    pub fn tree_root(&self, node: NodeId) -> NodeId {
        let mut at = node;
        while let Some(parent) = self.parent(at) {
            at = parent;
        }
        at
    }

    /// The first `<slot>` in a shadow tree with this name: the one that takes the host's children
    /// of that slot name.
    fn slot_for(&self, root: NodeId, name: &str) -> Option<NodeId> {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if node != root && self.is_slot(node) {
                let own = match self.data(node) {
                    NodeData::Element { attributes, .. } => attributes
                        .iter()
                        .find(|(k, _)| k == "name")
                        .map_or("", |(_, v)| v.as_str()),
                    _ => "",
                };
                if own == name {
                    return Some(node);
                }
            }
            let kids: Vec<NodeId> = self.children(node).collect();
            stack.extend(kids.into_iter().rev());
        }
        None
    }

    /// The nodes the `<slot>` `slot` shows: the children of its shadow host that name it (or, for
    /// the default slot, name none). Empty when the slot is not in a shadow tree.
    pub fn assigned_nodes(&self, slot: NodeId) -> Vec<NodeId> {
        let root = self.tree_root(slot);
        let Some(host) = self.shadow_host(root) else {
            return Vec::new();
        };
        let name = match self.data(slot) {
            NodeData::Element { attributes, .. } => attributes
                .iter()
                .find(|(k, _)| k == "name")
                .map_or("", |(_, v)| v.as_str())
                .to_string(),
            _ => return Vec::new(),
        };
        if self.slot_for(root, &name) != Some(slot) {
            return Vec::new();
        }
        self.children(host)
            .filter(|&c| match self.data(c) {
                NodeData::Element { .. } => self.slot_name(c) == name,
                NodeData::Text { data } => name.is_empty() && !data.trim().is_empty(),
                NodeData::Document => false,
            })
            .collect()
    }

    /// The children of `node` as they are drawn: a shadow host shows its shadow root's children,
    /// a `<slot>` the nodes assigned to it (or its own children when none are), anything else its
    /// own children.
    pub fn composed_children(&self, node: NodeId) -> Vec<NodeId> {
        if let Some(root) = self.shadow_root(node) {
            return self.children(root).collect();
        }
        if self.is_slot(node) && self.shadow_host(self.tree_root(node)).is_some() {
            let assigned = self.assigned_nodes(node);
            if !assigned.is_empty() {
                return assigned;
            }
        }
        self.children(node).collect()
    }

    /// The parent of `node` in the composed tree: a shadow root's child has the host, a node
    /// assigned to a slot has that slot.
    pub fn composed_parent(&self, node: NodeId) -> Option<NodeId> {
        let parent = self.parent(node)?;
        if let Some(host) = self.shadow_host(parent) {
            return Some(host);
        }
        if self.shadow_root(parent).is_some() {
            let name = self.slot_name(node);
            let root = self.shadow_root(parent)?;
            return self
                .slot_for(root, &name)
                .filter(|slot| self.assigned_nodes(*slot).contains(&node));
        }
        Some(parent)
    }

    /// Whether the document is in quirks mode.
    pub fn quirks_mode(&self) -> bool {
        self.quirks
    }

    pub fn set_quirks_mode(&mut self, quirks: bool) {
        self.quirks = quirks;
    }

    /// How many changes this copy of the document has had. Two copies of one
    /// document that report the same revision since they were last made equal
    /// have had no change in between.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The `NodeId` value this document would allocate next -- for a
    /// caller (e.g. `Page::load_html`) about to replace this document
    /// with a new one via [`Document::new_continuing_from`], so the
    /// replacement's IDs never overlap with this document's.
    pub fn next_node_id(&self) -> u64 {
        self.allocator.next
    }

    pub fn root(&self) -> NodeId {
        self.root.expect("Document::new always creates a root")
    }

    /// Allocates a new node with a fresh, never-reused [`NodeId`]. The
    /// node starts detached; use [`Document::append_child`] to place it
    /// in the tree.
    pub fn create_node(&mut self, data: NodeData) -> NodeId {
        self.revision += 1;
        let id = self.allocator.allocate();
        self.nodes.insert(
            id,
            NodeRecord {
                data,
                parent: None,
                first_child: None,
                last_child: None,
                next_sibling: None,
                prev_sibling: None,
            },
        );
        id
    }

    pub fn data(&self, id: NodeId) -> &NodeData {
        &self.nodes[&id].data
    }

    /// Whether `id` resolves to a live node in this `Document` -- for
    /// callers that receive a `NodeId` from outside the type system's
    /// own guarantees (e.g. reconstructed via [`NodeId::from_u64`] from
    /// a client-supplied integer) and need to check before calling a
    /// panicking accessor like [`Document::data`].
    pub fn contains(&self, id: NodeId) -> bool {
        self.nodes.contains_key(&id)
    }

    /// Mutable access to `id`'s own data -- e.g. for
    /// `phase-5-ai-representation-output/PLAN.md`'s `NodeAction::SetValue`,
    /// which needs to update an `<input>`'s `value` attribute in place
    /// without detaching and recreating the node (that would mint a new
    /// `NodeId`, breaking plan §1's "stable ID across mutations"
    /// guarantee for the very node being mutated).
    pub fn data_mut(&mut self, id: NodeId) -> &mut NodeData {
        self.revision += 1;
        if !self.journal.overflow && !self.journal.touched.contains_key(&id) {
            let before = match &self.nodes[&id].data {
                NodeData::Element {
                    tag_name,
                    attributes,
                } => Some(Before::Element {
                    tag_name: tag_name.clone(),
                    attributes: attributes.clone(),
                }),
                NodeData::Text { data } => Some(Before::Text { data: data.clone() }),
                NodeData::Document => None,
            };
            if let Some(before) = before {
                self.journal.touched.insert(id, before);
                self.journal.check_limit();
            }
        }
        &mut self
            .nodes
            .get_mut(&id)
            .expect("NodeId must belong to this Document")
            .data
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[&id].parent
    }

    pub fn first_child(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[&id].first_child
    }

    /// The natural counterpart to [`Document::first_child`] -- added
    /// alongside [`Document::prev_sibling`] specifically so
    /// `blueice-html`'s tree builder can check "is the node I'm about
    /// to insert text next to already a Text node" in O(1) without
    /// walking the whole sibling list, per HTML5's "insert a
    /// character" algorithm (an adjacent Text node must be appended
    /// to, not duplicated as a new sibling).
    pub fn last_child(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[&id].last_child
    }

    pub fn next_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[&id].next_sibling
    }

    /// The natural counterpart to [`Document::next_sibling`] -- see
    /// [`Document::last_child`]'s docs for why this pair exists.
    pub fn prev_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[&id].prev_sibling
    }

    pub fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.first_child(id), move |&n| self.next_sibling(n))
    }

    /// The first direct summary is the disclosure control for a details element.
    pub fn details_summary(&self, details: NodeId) -> Option<NodeId> {
        if !matches!(self.data(details), NodeData::Element { tag_name, .. } if tag_name == "details")
        {
            return None;
        }
        self.children(details)
            .find(|&id| matches!(self.data(id), NodeData::Element { tag_name, .. } if tag_name == "summary"))
    }

    /// The details element this summary controls, if it is the first summary.
    pub fn details_for_summary(&self, summary: NodeId) -> Option<NodeId> {
        let parent = self.parent(summary)?;
        (self.details_summary(parent) == Some(summary)).then_some(parent)
    }

    /// Appends `child` as the last child of `parent`.
    ///
    /// # Panics
    /// Panics if `child` is already attached somewhere in the tree --
    /// call [`Document::detach`] first.
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        self.revision += 1;
        assert!(
            self.nodes[&child].parent.is_none(),
            "child is already attached; detach it first"
        );

        let prev_last = self.nodes[&parent].last_child;
        if let Some(prev_last) = prev_last {
            self.nodes.get_mut(&prev_last).unwrap().next_sibling = Some(child);
        } else {
            self.nodes.get_mut(&parent).unwrap().first_child = Some(child);
        }

        let child_rec = self.nodes.get_mut(&child).unwrap();
        child_rec.parent = Some(parent);
        child_rec.prev_sibling = prev_last;

        self.nodes.get_mut(&parent).unwrap().last_child = Some(child);
        self.note_attached(parent, child);
    }

    /// Inserts `child` into `parent`'s children, immediately before
    /// `reference` -- or as the last child if `reference` is `None`.
    /// Needed by the HTML parser's foster-parenting error recovery
    /// (`../html/src/tree_builder.rs`), which must place misplaced
    /// table content as a sibling *before* an already-inserted `<table>`
    /// rather than appending it.
    ///
    /// # Panics
    /// Panics if `child` is already attached, or if `reference` is not
    /// currently a child of `parent`.
    pub fn insert_before(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) {
        self.revision += 1;
        let Some(reference) = reference else {
            return self.append_child(parent, child);
        };
        assert!(
            self.nodes[&child].parent.is_none(),
            "child is already attached; detach it first"
        );
        assert_eq!(
            self.nodes[&reference].parent,
            Some(parent),
            "reference must be a child of parent"
        );

        let prev = self.nodes[&reference].prev_sibling;
        if let Some(prev) = prev {
            self.nodes.get_mut(&prev).unwrap().next_sibling = Some(child);
        } else {
            self.nodes.get_mut(&parent).unwrap().first_child = Some(child);
        }
        self.nodes.get_mut(&reference).unwrap().prev_sibling = Some(child);

        let child_rec = self.nodes.get_mut(&child).unwrap();
        child_rec.parent = Some(parent);
        child_rec.prev_sibling = prev;
        child_rec.next_sibling = Some(reference);
        self.note_attached(parent, child);
    }

    /// Detaches `id` from its parent/siblings, but keeps it (and its
    /// subtree) resolvable in the node table. Use
    /// [`Document::remove_subtree`] to actually reclaim memory.
    pub fn detach(&mut self, id: NodeId) {
        self.revision += 1;
        let (parent, prev, next) = {
            let rec = &self.nodes[&id];
            (rec.parent, rec.prev_sibling, rec.next_sibling)
        };

        if let Some(prev) = prev {
            self.nodes.get_mut(&prev).unwrap().next_sibling = next;
        } else if let Some(parent) = parent {
            self.nodes.get_mut(&parent).unwrap().first_child = next;
        }

        if let Some(next) = next {
            self.nodes.get_mut(&next).unwrap().prev_sibling = prev;
        } else if let Some(parent) = parent {
            self.nodes.get_mut(&parent).unwrap().last_child = prev;
        }

        let rec = self.nodes.get_mut(&id).unwrap();
        rec.parent = None;
        rec.prev_sibling = None;
        rec.next_sibling = None;
        if let Some(parent) = parent {
            self.note_detached(Detached {
                parent,
                child: id,
                prev,
                next,
            });
        }
    }

    /// Detaches `id` (if attached) and frees it and its entire subtree
    /// from the node table, reclaiming their memory. `id` and every
    /// descendant [`NodeId`] are invalid to use after this call.
    pub fn remove_subtree(&mut self, id: NodeId) {
        self.revision += 1;
        self.detach(id);
        self.free_subtree(id);
    }

    fn free_subtree(&mut self, id: NodeId) {
        let mut child = self.nodes.get(&id).and_then(|r| r.first_child);
        while let Some(current) = child {
            child = self.nodes[&current].next_sibling;
            self.free_subtree(current);
        }
        self.nodes.remove(&id);
        self.file_names.remove(&id);
    }
}

/// Renders `doc` as a canonical, whitespace-exact tree dump -- a
/// `| `-prefixed, 2-space-per-depth indented listing, elements as
/// `<tag>`, attributes as their own sorted, one-level-deeper lines,
/// text as `"content"`. Adapted from the html5lib-tests tree-
/// construction format rather than invented, because it's already the
/// de facto standard this exact kind of dump takes in every browser
/// engine this project reads as reference, and it's trivially
/// diffable by a human. Two documents with the same effective shape
/// always produce byte-identical dumps (attributes are sorted, so
/// insertion order never leaks into the comparison) -- what makes this
/// usable both as `blueice-testing`'s fixture format (`#document`
/// sections; re-exported from there as `dump_dom` for that corpus's
/// existing call sites) and, per
/// `development/browser_core/testing/TEST_PLAN.md`'s Chromium
/// differential-testing plan, as a `blueice_ipc::ClientMessage::GetDom`
/// reply a comparison harness can diff against a serialized Chromium
/// DOM. Comments/doctypes never appear, matching `blueice_html`'s tree
/// builder not materializing them as nodes.
pub fn dump(doc: &Document) -> String {
    let mut out = String::new();
    for child in doc.children(doc.root()) {
        dump_node(doc, child, 0, &mut out);
    }
    out
}

fn dump_node(doc: &Document, id: NodeId, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    match doc.data(id) {
        NodeData::Document => unreachable!("the Document node is never its own child"),
        NodeData::Element {
            tag_name,
            attributes,
        } => {
            out.push_str(&format!("| {indent}<{tag_name}>\n"));
            let mut attrs: Vec<_> = attributes.iter().collect();
            attrs.sort_by(|a, b| a.0.cmp(&b.0));
            let attr_indent = "  ".repeat(depth + 1);
            for (name, value) in attrs {
                out.push_str(&format!("| {attr_indent}{name}=\"{value}\"\n"));
            }
            for child in doc.children(id) {
                dump_node(doc, child, depth + 1, out);
            }
        }
        NodeData::Text { data } => {
            out.push_str(&format!("| {indent}\"{data}\"\n"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(doc: &mut Document, tag: &str, attrs: &[(&str, &str)]) -> NodeId {
        doc.create_node(NodeData::Element {
            tag_name: tag.to_string(),
            attributes: attrs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        })
    }

    #[test]
    fn attaching_and_detaching_are_journaled_with_their_parent() {
        let mut doc = Document::new();
        let root = doc.root();
        let (a, b, c) = (
            element(&mut doc, "a", &[]),
            element(&mut doc, "b", &[]),
            element(&mut doc, "c", &[]),
        );
        doc.take_changes();
        doc.append_child(root, a);
        doc.insert_before(root, b, Some(a));
        doc.append_child(a, c);
        doc.detach(c);
        doc.remove_subtree(b);
        let changes = doc.take_changes();
        assert_eq!(changes.attached, vec![(root, a), (root, b), (a, c)]);
        assert_eq!(
            changes.detached,
            vec![
                Detached {
                    parent: a,
                    child: c,
                    prev: None,
                    next: None
                },
                Detached {
                    parent: root,
                    child: b,
                    prev: None,
                    next: Some(a)
                }
            ],
            "with the siblings each had at the time"
        );
        assert!(changes.touched.is_empty());
        assert!(!changes.overflow);
    }

    #[test]
    fn a_touched_node_keeps_its_data_from_before_the_first_touch() {
        let mut doc = Document::new();
        let node = element(&mut doc, "p", &[("class", "one")]);
        let text = doc.create_node(NodeData::Text {
            data: "hello".to_string(),
        });
        doc.take_changes();
        for value in ["two", "three"] {
            if let NodeData::Element { attributes, .. } = doc.data_mut(node) {
                attributes[0].1 = value.to_string();
            }
        }
        if let NodeData::Text { data } = doc.data_mut(text) {
            data.push('!');
        }
        let changes = doc.take_changes();
        assert_eq!(
            changes.touched[&node],
            Before::Element {
                tag_name: "p".to_string(),
                attributes: vec![("class".to_string(), "one".to_string())]
            },
            "the first value, not the intermediate one"
        );
        assert_eq!(
            changes.touched[&text],
            Before::Text {
                data: "hello".to_string()
            }
        );
        assert_eq!(changes.touched.len(), 2);
    }

    #[test]
    fn taking_changes_starts_a_new_period() {
        let mut doc = Document::new();
        let node = element(&mut doc, "p", &[]);
        let root = doc.root();
        doc.append_child(root, node);
        assert!(!doc.take_changes().is_empty());
        assert!(doc.take_changes().is_empty());
        // The first touch of the new period is recorded afresh.
        doc.data_mut(node);
        assert_eq!(doc.take_changes().touched.len(), 1);
    }

    #[test]
    fn a_journal_that_grows_too_large_reports_overflow_and_stops_growing() {
        let mut doc = Document::new();
        let root = doc.root();
        doc.take_changes();
        for _ in 0..(JOURNAL_LIMIT / 2 + 10) {
            let n = element(&mut doc, "i", &[]);
            doc.append_child(root, n);
            doc.detach(n);
        }
        let changes = doc.take_changes();
        assert!(changes.overflow);
        assert!(
            changes.attached.is_empty()
                && changes.detached.is_empty()
                && changes.touched.is_empty()
        );
        assert!(!changes.is_empty(), "an overflow is a change");
    }

    #[test]
    fn dump_renders_nested_elements_and_text() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = doc.create_node(NodeData::Element {
            tag_name: "p".to_string(),
            attributes: vec![],
        });
        doc.append_child(root, p);
        let text = doc.create_node(NodeData::Text {
            data: "hi".to_string(),
        });
        doc.append_child(p, text);

        assert_eq!(dump(&doc), "| <p>\n|   \"hi\"\n");
    }

    #[test]
    fn dump_sorts_attributes_regardless_of_insertion_order() {
        let mut doc = Document::new();
        let root = doc.root();
        let div = doc.create_node(NodeData::Element {
            tag_name: "div".to_string(),
            attributes: vec![
                ("class".to_string(), "b".to_string()),
                ("id".to_string(), "a".to_string()),
            ],
        });
        doc.append_child(root, div);

        assert_eq!(dump(&doc), "| <div>\n|   class=\"b\"\n|   id=\"a\"\n");
    }

    #[test]
    fn dump_of_empty_document_is_empty_string() {
        let doc = Document::new();
        assert_eq!(dump(&doc), "");
    }

    fn elem(tag: &str) -> NodeData {
        NodeData::Element {
            tag_name: tag.to_string(),
            attributes: vec![],
        }
    }

    fn text(data: &str) -> NodeData {
        NodeData::Text {
            data: data.to_string(),
        }
    }

    #[test]
    fn data_mut_allows_updating_an_elements_attributes_in_place() {
        let mut doc = Document::new();
        let input = doc.create_node(NodeData::Element {
            tag_name: "input".to_string(),
            attributes: vec![("type".to_string(), "text".to_string())],
        });
        doc.append_child(doc.root(), input);

        if let NodeData::Element { attributes, .. } = doc.data_mut(input) {
            attributes.push(("value".to_string(), "hello".to_string()));
        }

        assert_eq!(
            doc.data(input),
            &NodeData::Element {
                tag_name: "input".to_string(),
                attributes: vec![
                    ("type".to_string(), "text".to_string()),
                    ("value".to_string(), "hello".to_string())
                ]
            }
        );
    }

    #[test]
    fn data_mut_does_not_change_the_nodes_id_or_tree_position() {
        let mut doc = Document::new();
        let root = doc.root();
        let node = doc.create_node(elem("div"));
        doc.append_child(root, node);

        if let NodeData::Element { tag_name, .. } = doc.data_mut(node) {
            *tag_name = "span".to_string();
        }

        assert_eq!(
            doc.parent(node),
            Some(root),
            "mutating data must not detach the node"
        );
        assert_eq!(doc.data(node), &elem("span"));
    }

    #[test]
    fn node_id_round_trips_through_as_u64_and_from_u64() {
        let mut doc = Document::new();
        let node = doc.create_node(elem("div"));
        let raw = node.as_u64();
        assert_eq!(NodeId::from_u64(raw), node);
    }

    #[test]
    fn contains_is_true_for_a_real_node_and_false_for_an_unallocated_id() {
        let mut doc = Document::new();
        let node = doc.create_node(elem("div"));
        assert!(doc.contains(node));
        assert!(!doc.contains(NodeId::from_u64(999_999)));
    }

    #[test]
    fn node_ids_are_never_reused() {
        let mut doc = Document::new();
        let a = doc.create_node(elem("div"));
        doc.append_child(doc.root(), a);
        doc.remove_subtree(a);
        let b = doc.create_node(elem("div"));
        assert_ne!(a, b, "NodeId must not be reused after removal (ABA hazard)");
    }

    #[test]
    fn append_and_iterate_children() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = doc.create_node(text("a"));
        let b = doc.create_node(text("b"));
        doc.append_child(root, a);
        doc.append_child(root, b);
        let kids: Vec<_> = doc.children(root).collect();
        assert_eq!(kids, vec![a, b]);
    }

    #[test]
    fn last_child_and_prev_sibling_are_the_natural_counterparts_of_first_child_and_next_sibling() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = doc.create_node(text("a"));
        let b = doc.create_node(text("b"));
        doc.append_child(root, a);
        doc.append_child(root, b);

        assert_eq!(doc.last_child(root), Some(b));
        assert_eq!(doc.prev_sibling(b), Some(a));
        assert_eq!(doc.prev_sibling(a), None);
    }

    #[test]
    fn last_child_is_none_for_a_childless_node() {
        let doc = Document::new();
        assert_eq!(doc.last_child(doc.root()), None);
    }

    #[test]
    fn detach_removes_from_tree_but_keeps_node_resolvable() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = doc.create_node(text("a"));
        doc.append_child(root, a);
        doc.detach(a);
        assert_eq!(doc.children(root).count(), 0);
        assert_eq!(doc.data(a), &text("a"));
        assert_eq!(doc.parent(a), None);
    }

    #[test]
    fn remove_subtree_removes_descendants_too() {
        let mut doc = Document::new();
        let root = doc.root();
        let parent = doc.create_node(elem("div"));
        let child = doc.create_node(text("x"));
        doc.append_child(root, parent);
        doc.append_child(parent, child);
        doc.remove_subtree(parent);
        assert_eq!(doc.children(root).count(), 0);
    }

    #[test]
    #[should_panic(expected = "already attached")]
    fn append_child_twice_panics() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = doc.create_node(text("a"));
        doc.append_child(root, a);
        doc.append_child(root, a);
    }

    #[test]
    fn insert_before_places_child_ahead_of_reference() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = doc.create_node(text("a"));
        let b = doc.create_node(text("b"));
        doc.append_child(root, a);
        let c = doc.create_node(text("c"));
        doc.insert_before(root, b, Some(a));
        doc.insert_before(root, c, Some(a));
        let kids: Vec<_> = doc.children(root).collect();
        assert_eq!(kids, vec![b, c, a]);
    }

    #[test]
    fn insert_before_none_reference_appends() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = doc.create_node(text("a"));
        let b = doc.create_node(text("b"));
        doc.append_child(root, a);
        doc.insert_before(root, b, None);
        let kids: Vec<_> = doc.children(root).collect();
        assert_eq!(kids, vec![a, b]);
    }

    #[test]
    fn insert_before_updates_prev_and_next_sibling_links() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = doc.create_node(text("a"));
        let c = doc.create_node(text("c"));
        doc.append_child(root, a);
        doc.append_child(root, c);
        let b = doc.create_node(text("b"));
        doc.insert_before(root, b, Some(c));
        assert_eq!(doc.next_sibling(a), Some(b));
        assert_eq!(doc.next_sibling(b), Some(c));
        let kids: Vec<_> = doc.children(root).collect();
        assert_eq!(kids, vec![a, b, c]);
    }

    #[test]
    #[should_panic(expected = "already attached")]
    fn insert_before_already_attached_child_panics() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = doc.create_node(text("a"));
        doc.append_child(root, a);
        doc.insert_before(root, a, None);
    }

    #[test]
    #[should_panic(expected = "reference must be a child of parent")]
    fn insert_before_reference_not_a_child_panics() {
        let mut doc = Document::new();
        let root = doc.root();
        let other_parent = doc.create_node(elem("div"));
        doc.append_child(root, other_parent);
        let reference = doc.create_node(text("r"));
        doc.append_child(other_parent, reference);
        let child = doc.create_node(text("x"));
        doc.insert_before(root, child, Some(reference));
    }
}

#[cfg(test)]
mod shadow_tests {
    use super::*;

    fn el(doc: &mut Document, parent: NodeId, tag: &str, attrs: &[(&str, &str)]) -> NodeId {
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

    /// `<my-card><a slot=x/><b/><i slot=gone/></my-card>` with the shadow tree
    /// `<div><slot name=x/><slot><u/></slot></div>`.
    struct Fixture {
        doc: Document,
        host: NodeId,
        shadow: NodeId,
        div: NodeId,
        named: NodeId,
        default: NodeId,
        a: NodeId,
        b: NodeId,
        gone: NodeId,
    }

    fn fixture() -> Fixture {
        let mut doc = Document::new();
        let root = doc.root();
        let host = el(&mut doc, root, "my-card", &[]);
        let a = el(&mut doc, host, "a", &[("slot", "x")]);
        let b = el(&mut doc, host, "b", &[]);
        let gone = el(&mut doc, host, "i", &[("slot", "gone")]);
        let shadow = doc.create_node(NodeData::Element {
            tag_name: "#fragment".into(),
            attributes: vec![],
        });
        let div = el(&mut doc, shadow, "div", &[]);
        let named = el(&mut doc, div, "slot", &[("name", "x")]);
        let default = el(&mut doc, div, "slot", &[]);
        doc.attach_shadow(host, shadow);
        Fixture {
            doc,
            host,
            shadow,
            div,
            named,
            default,
            a,
            b,
            gone,
        }
    }

    #[test]
    fn a_host_draws_its_shadow_tree_with_its_children_where_the_slots_are() {
        let f = fixture();
        assert_eq!(f.doc.composed_children(f.host), vec![f.div]);
        assert_eq!(f.doc.composed_children(f.div), vec![f.named, f.default]);
        assert_eq!(
            f.doc.composed_children(f.named),
            vec![f.a],
            "the named slot takes slot=x"
        );
        assert_eq!(
            f.doc.composed_children(f.default),
            vec![f.b],
            "the default slot takes the rest that names none"
        );
        // A child that names no slot of the shadow tree is drawn nowhere.
        let drawn: Vec<NodeId> = f
            .doc
            .composed_children(f.named)
            .into_iter()
            .chain(f.doc.composed_children(f.default))
            .collect();
        assert!(!drawn.contains(&f.gone));
    }

    #[test]
    fn a_slot_without_assigned_nodes_shows_its_fallback() {
        let mut f = fixture();
        f.doc.detach(f.b);
        let fallback = el(&mut f.doc, f.default, "u", &[]);
        assert_eq!(f.doc.composed_children(f.default), vec![fallback]);
    }

    #[test]
    fn composed_parents_follow_the_composed_tree() {
        let f = fixture();
        assert_eq!(
            f.doc.composed_parent(f.div),
            Some(f.host),
            "a shadow root's child belongs to the host"
        );
        assert_eq!(f.doc.composed_parent(f.a), Some(f.named));
        assert_eq!(f.doc.composed_parent(f.b), Some(f.default));
        assert_eq!(
            f.doc.composed_parent(f.gone),
            None,
            "unassigned: drawn nowhere"
        );
        assert_eq!(f.doc.shadow_host(f.shadow), Some(f.host));
    }

    #[test]
    fn shadow_roots_survive_encode_and_decode() {
        let f = fixture();
        let copy = Document::decode(&f.doc.encode()).expect("decodes");
        assert_eq!(copy.shadow_root(f.host), Some(f.shadow));
        assert_eq!(copy.composed_children(f.named), vec![f.a]);
    }
}
