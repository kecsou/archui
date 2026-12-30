//! UI-independent architecture model for archui.
//!
//! The model follows the navigation rules agreed for the project:
//! 1. Components form a strict containment tree (one parent each).
//! 2. Each component gets one default view, created the first time it is entered.
//! 3. Visual nodes can be plain shapes that are not components.
//! 4. An edge between two component nodes is a logical relationship;
//!    an edge touching a plain shape is visual only.
//! 5. Removing a node from a view is different from deleting the component.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub mod sample;
pub mod workspace;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub u64);
    };
}

id_type!(ComponentId);
id_type!(RelationshipId);
id_type!(ViewId);
id_type!(NodeId);

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let r = (self.x + self.w).max(other.x + other.w);
        let b = (self.y + self.h).max(other.y + other.h);
        Rect::new(x, y, r - x, b - y)
    }
    pub fn inflate(&self, d: f32) -> Rect {
        Rect::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }

    /// Point where the segment from this rect's centre towards `(tx, ty)` leaves the rect.
    pub fn border_point_towards(&self, tx: f32, ty: f32) -> (f32, f32) {
        let (cx, cy) = self.center();
        let (dx, dy) = (tx - cx, ty - cy);
        if dx == 0.0 && dy == 0.0 {
            return (cx, cy);
        }
        let sx = if dx != 0.0 {
            (self.w / 2.0) / dx.abs()
        } else {
            f32::INFINITY
        };
        let sy = if dy != 0.0 {
            (self.h / 2.0) / dy.abs()
        } else {
            f32::INFINITY
        };
        let s = sx.min(sy);
        (cx + dx * s, cy + dy * s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RelKind {
    Sync,
    Async,
    DataFlow,
}

impl RelKind {
    pub fn label(&self) -> &'static str {
        match self {
            RelKind::Sync => "sync",
            RelKind::Async => "async",
            RelKind::DataFlow => "data",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub id: ComponentId,
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub description: String,
    /// `None` means the component sits directly in the root overview.
    pub parent: Option<ComponentId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Relationship {
    pub id: RelationshipId,
    pub from: ComponentId,
    pub to: ComponentId,
    pub kind: Option<RelKind>,
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum NodeKind {
    /// An occurrence of a logical component.
    Component(ComponentId),
    /// A plain drawing shape with no architecture meaning.
    Shape { text: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualNode {
    pub id: NodeId,
    pub kind: NodeKind,
    pub rect: Rect,
}

/// An edge that touches at least one plain shape: purely visual.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualEdge {
    pub from: NodeId,
    pub to: NodeId,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub id: ViewId,
    /// The component whose inside this view shows; `None` for the root overview.
    pub owner: Option<ComponentId>,
    pub nodes: Vec<VisualNode>,
    #[serde(default)]
    pub visual_edges: Vec<VisualEdge>,
    /// Where the user placed the dashed stubs for outside components.
    #[serde(default)]
    pub stub_rects: BTreeMap<ComponentId, Rect>,
    /// Arrows the user hid in this view, keyed by (from, to) endpoint.
    #[serde(default)]
    pub hidden_edges: BTreeSet<(Endpoint, Endpoint)>,
    #[serde(default)]
    pub camera: Camera,
}

impl View {
    pub fn node(&self, id: NodeId) -> Option<&VisualNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut VisualNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
    pub fn node_for_component(&self, c: ComponentId) -> Option<&VisualNode> {
        self.nodes.iter().find(|n| n.kind == NodeKind::Component(c))
    }
    pub fn shown_components(&self) -> impl Iterator<Item = ComponentId> + '_ {
        self.nodes.iter().filter_map(|n| match n.kind {
            NodeKind::Component(c) => Some(c),
            NodeKind::Shape { .. } => None,
        })
    }
}

/// One end of an arrow as drawn in a particular view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Endpoint {
    /// A component shown as a node in the view (possibly standing in for a descendant).
    Node(ComponentId),
    /// A component outside the view's owner, drawn as a dashed stub.
    External(ComponentId),
}

impl Endpoint {
    pub fn component(&self) -> ComponentId {
        match *self {
            Endpoint::Node(c) | Endpoint::External(c) => c,
        }
    }
}

/// An arrow computed for a view, merging every relationship that lifts to the same pair.
#[derive(Debug, Clone, PartialEq)]
pub struct DerivedEdge {
    pub from: Endpoint,
    pub to: Endpoint,
    pub relationships: Vec<RelationshipId>,
    /// `Some` when every merged relationship shares this kind, `None` when mixed or untyped.
    pub kind: Option<RelKind>,
}

impl DerivedEdge {
    pub fn count(&self) -> usize {
        self.relationships.len()
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub components: BTreeMap<ComponentId, Component>,
    pub relationships: BTreeMap<RelationshipId, Relationship>,
    pub views: BTreeMap<ViewId, View>,
    next_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    UnknownComponent(ComponentId),
    UnknownView(ViewId),
    UnknownNode(NodeId),
    WouldCreateCycle,
    NotAShape,
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ModelError {}

pub const DEFAULT_NODE_W: f32 = 220.0;
pub const DEFAULT_NODE_H: f32 = 100.0;
pub const STUB_W: f32 = 180.0;
pub const STUB_H: f32 = 64.0;

impl Project {
    pub fn new(name: impl Into<String>) -> Self {
        let mut p = Project {
            name: name.into(),
            next_id: 1,
            ..Default::default()
        };
        p.view_for(None);
        p
    }

    fn fresh(&mut self) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }

    // ---- Queries -------------------------------------------------------

    pub fn component(&self, id: ComponentId) -> Option<&Component> {
        self.components.get(&id)
    }

    pub fn name(&self, id: ComponentId) -> &str {
        self.components
            .get(&id)
            .map(|c| c.name.as_str())
            .unwrap_or("?")
    }

    pub fn children(&self, parent: Option<ComponentId>) -> Vec<ComponentId> {
        self.components
            .values()
            .filter(|c| c.parent == parent)
            .map(|c| c.id)
            .collect()
    }

    /// Whether entering `c` would show anything: child components, or shapes drawn in its view.
    pub fn has_inside(&self, c: ComponentId) -> bool {
        self.components.values().any(|x| x.parent == Some(c))
            || self
                .views
                .values()
                .any(|v| v.owner == Some(c) && !v.nodes.is_empty())
    }

    /// `c` itself followed by its ancestors up to the top level.
    pub fn ancestors_inclusive(&self, c: ComponentId) -> Vec<ComponentId> {
        let mut out = vec![];
        let mut cur = Some(c);
        while let Some(id) = cur {
            if out.contains(&id) {
                break; // defensive: never loop on corrupted data
            }
            out.push(id);
            cur = self.components.get(&id).and_then(|c| c.parent);
        }
        out
    }

    /// Breadcrumb path from the top level down to `c`.
    pub fn path(&self, c: ComponentId) -> Vec<ComponentId> {
        let mut p = self.ancestors_inclusive(c);
        p.reverse();
        p
    }

    /// True when `c` is `ancestor` or sits somewhere inside it. `None` is the root, which contains everything.
    pub fn is_within(&self, c: ComponentId, ancestor: Option<ComponentId>) -> bool {
        match ancestor {
            None => true,
            Some(a) => self.ancestors_inclusive(c).contains(&a),
        }
    }

    pub fn existing_view_for(&self, owner: Option<ComponentId>) -> Option<ViewId> {
        self.views.values().find(|v| v.owner == owner).map(|v| v.id)
    }

    pub fn view(&self, id: ViewId) -> Option<&View> {
        self.views.get(&id)
    }

    pub fn view_mut(&mut self, id: ViewId) -> Option<&mut View> {
        self.views.get_mut(&id)
    }

    pub fn root_view(&self) -> ViewId {
        self.existing_view_for(None)
            .expect("project always has a root view")
    }

    pub fn relationships_touching(
        &self,
        c: ComponentId,
    ) -> (Vec<RelationshipId>, Vec<RelationshipId>) {
        let mut incoming = vec![];
        let mut outgoing = vec![];
        for r in self.relationships.values() {
            if self.is_within(r.to, Some(c)) && !self.is_within(r.from, Some(c)) {
                incoming.push(r.id);
            }
            if self.is_within(r.from, Some(c)) && !self.is_within(r.to, Some(c)) {
                outgoing.push(r.id);
            }
        }
        (incoming, outgoing)
    }

    /// Nearest ancestor-or-self of `c` that has a node in `view`.
    pub fn lift(&self, view: &View, c: ComponentId) -> Option<ComponentId> {
        let shown: BTreeSet<ComponentId> = view.shown_components().collect();
        self.ancestors_inclusive(c)
            .into_iter()
            .find(|a| shown.contains(a))
    }

    /// Every arrow to draw in `view`: relationships lifted to visible nodes and merged by pair.
    pub fn derived_edges(&self, view_id: ViewId) -> Vec<DerivedEdge> {
        let Some(view) = self.views.get(&view_id) else {
            return vec![];
        };
        let mut grouped: BTreeMap<(Endpoint, Endpoint), Vec<&Relationship>> = BTreeMap::new();
        for r in self.relationships.values() {
            let (Some(a), Some(b)) = (self.endpoint_in(view, r.from), self.endpoint_in(view, r.to))
            else {
                continue;
            };
            if matches!((a, b), (Endpoint::External(_), Endpoint::External(_))) {
                continue;
            }
            if a == b {
                continue; // internal to one visible node: hidden at this level
            }
            grouped.entry((a, b)).or_default().push(r);
        }
        grouped
            .into_iter()
            .map(|((from, to), rels)| {
                let first = rels[0].kind;
                let kind = if rels.iter().all(|r| r.kind == first) {
                    first
                } else {
                    None
                };
                DerivedEdge {
                    from,
                    to,
                    relationships: rels.iter().map(|r| r.id).collect(),
                    kind,
                }
            })
            .collect()
    }

    fn endpoint_in(&self, view: &View, c: ComponentId) -> Option<Endpoint> {
        if self.is_within(c, view.owner) {
            if Some(c) == view.owner {
                return None; // relationship to the owner as a whole: nothing inside to attach to
            }
            self.lift(view, c).map(Endpoint::Node)
        } else {
            Some(Endpoint::External(c))
        }
    }

    /// Outside components that need a dashed stub in this view.
    pub fn external_stubs(&self, view_id: ViewId) -> Vec<ComponentId> {
        let mut set = BTreeSet::new();
        for e in self.derived_edges(view_id) {
            for ep in [e.from, e.to] {
                if let Endpoint::External(c) = ep {
                    set.insert(c);
                }
            }
        }
        set.into_iter().collect()
    }

    // ---- Edits ---------------------------------------------------------

    /// Returns the default view for `owner`, creating and auto-laying it out on first use (rule 2).
    pub fn view_for(&mut self, owner: Option<ComponentId>) -> ViewId {
        if let Some(v) = self.existing_view_for(owner) {
            return v;
        }
        let id = ViewId(self.fresh());
        let children = self.children(owner);
        let mut nodes = vec![];
        for (i, c) in children.into_iter().enumerate() {
            let col = (i % 3) as f32;
            let row = (i / 3) as f32;
            let nid = NodeId(self.fresh());
            nodes.push(VisualNode {
                id: nid,
                kind: NodeKind::Component(c),
                rect: Rect::new(
                    80.0 + col * (DEFAULT_NODE_W + 96.0),
                    120.0 + row * (DEFAULT_NODE_H + 96.0),
                    DEFAULT_NODE_W,
                    DEFAULT_NODE_H,
                ),
            });
        }
        self.views.insert(
            id,
            View {
                id,
                owner,
                nodes,
                visual_edges: vec![],
                stub_rects: BTreeMap::new(),
                hidden_edges: BTreeSet::new(),
                camera: Camera::default(),
            },
        );
        id
    }

    /// Creates a component inside `parent` and places it in the parent's view.
    pub fn add_component(
        &mut self,
        parent: Option<ComponentId>,
        name: impl Into<String>,
        rect: Rect,
    ) -> Result<(ComponentId, NodeId), ModelError> {
        if let Some(p) = parent {
            if !self.components.contains_key(&p) {
                return Err(ModelError::UnknownComponent(p));
            }
        }
        let view = self.view_for(parent);
        let id = ComponentId(self.fresh());
        self.components.insert(
            id,
            Component {
                id,
                name: name.into(),
                kind: String::new(),
                description: String::new(),
                parent,
            },
        );
        let nid = NodeId(self.fresh());
        self.views.get_mut(&view).unwrap().nodes.push(VisualNode {
            id: nid,
            kind: NodeKind::Component(id),
            rect,
        });
        Ok((id, nid))
    }

    /// Adds a plain shape (rule 3).
    pub fn add_shape(
        &mut self,
        view: ViewId,
        text: impl Into<String>,
        rect: Rect,
    ) -> Result<NodeId, ModelError> {
        let nid = NodeId(self.fresh());
        let v = self
            .views
            .get_mut(&view)
            .ok_or(ModelError::UnknownView(view))?;
        v.nodes.push(VisualNode {
            id: nid,
            kind: NodeKind::Shape { text: text.into() },
            rect,
        });
        Ok(nid)
    }

    /// Turns a plain shape into a component inside the view's owner (rule 3).
    pub fn promote_shape(&mut self, view: ViewId, node: NodeId) -> Result<ComponentId, ModelError> {
        let v = self.views.get(&view).ok_or(ModelError::UnknownView(view))?;
        let owner = v.owner;
        let n = v.node(node).ok_or(ModelError::UnknownNode(node))?;
        let NodeKind::Shape { text } = &n.kind else {
            return Err(ModelError::NotAShape);
        };
        let name = if text.trim().is_empty() {
            "New component".to_string()
        } else {
            text.clone()
        };
        let id = ComponentId(self.fresh());
        self.components.insert(
            id,
            Component {
                id,
                name,
                kind: String::new(),
                description: String::new(),
                parent: owner,
            },
        );
        let v = self.views.get_mut(&view).unwrap();
        v.node_mut(node).unwrap().kind = NodeKind::Component(id);
        v.visual_edges.retain(|e| e.from != node && e.to != node);
        Ok(id)
    }

    pub fn add_relationship(
        &mut self,
        from: ComponentId,
        to: ComponentId,
        kind: Option<RelKind>,
        label: impl Into<String>,
    ) -> Result<RelationshipId, ModelError> {
        for c in [from, to] {
            if !self.components.contains_key(&c) {
                return Err(ModelError::UnknownComponent(c));
            }
        }
        let id = RelationshipId(self.fresh());
        self.relationships.insert(
            id,
            Relationship {
                id,
                from,
                to,
                kind,
                label: label.into(),
            },
        );
        Ok(id)
    }

    /// Connects two nodes of a view (rule 4): two components make a relationship, anything else a visual edge.
    pub fn connect_nodes(&mut self, view: ViewId, a: NodeId, b: NodeId) -> Result<(), ModelError> {
        let v = self.views.get(&view).ok_or(ModelError::UnknownView(view))?;
        let ka = v.node(a).ok_or(ModelError::UnknownNode(a))?.kind.clone();
        let kb = v.node(b).ok_or(ModelError::UnknownNode(b))?.kind.clone();
        match (ka, kb) {
            (NodeKind::Component(x), NodeKind::Component(y)) => {
                self.add_relationship(x, y, Some(RelKind::Sync), "")?;
            }
            _ => {
                self.views
                    .get_mut(&view)
                    .unwrap()
                    .visual_edges
                    .push(VisualEdge { from: a, to: b });
            }
        }
        Ok(())
    }

    pub fn rename(&mut self, c: ComponentId, name: impl Into<String>) -> Result<(), ModelError> {
        self.components
            .get_mut(&c)
            .ok_or(ModelError::UnknownComponent(c))?
            .name = name.into();
        Ok(())
    }

    /// Moves a component under a new parent, keeping the tree strict (rule 1).
    pub fn reparent(
        &mut self,
        c: ComponentId,
        new_parent: Option<ComponentId>,
    ) -> Result<(), ModelError> {
        if !self.components.contains_key(&c) {
            return Err(ModelError::UnknownComponent(c));
        }
        if let Some(p) = new_parent {
            if self.ancestors_inclusive(p).contains(&c) {
                return Err(ModelError::WouldCreateCycle);
            }
        }
        self.components.get_mut(&c).unwrap().parent = new_parent;
        Ok(())
    }

    /// Removes a node from one view only (rule 5, the default delete).
    pub fn remove_from_view(&mut self, view: ViewId, node: NodeId) -> Result<(), ModelError> {
        let v = self
            .views
            .get_mut(&view)
            .ok_or(ModelError::UnknownView(view))?;
        let before = v.nodes.len();
        v.nodes.retain(|n| n.id != node);
        if v.nodes.len() == before {
            return Err(ModelError::UnknownNode(node));
        }
        v.visual_edges.retain(|e| e.from != node && e.to != node);
        Ok(())
    }

    /// Deletes a component, everything inside it, its relationships and its views (rule 5, explicit).
    pub fn delete_component(&mut self, c: ComponentId) -> Result<(), ModelError> {
        if !self.components.contains_key(&c) {
            return Err(ModelError::UnknownComponent(c));
        }
        let doomed: BTreeSet<ComponentId> = self
            .components
            .keys()
            .copied()
            .filter(|&x| self.is_within(x, Some(c)))
            .collect();
        self.components.retain(|id, _| !doomed.contains(id));
        self.relationships
            .retain(|_, r| !doomed.contains(&r.from) && !doomed.contains(&r.to));
        self.views
            .retain(|_, v| v.owner.is_none_or(|o| !doomed.contains(&o)));
        for v in self.views.values_mut() {
            let gone: BTreeSet<NodeId> = v
                .nodes
                .iter()
                .filter(|n| matches!(n.kind, NodeKind::Component(x) if doomed.contains(&x)))
                .map(|n| n.id)
                .collect();
            v.nodes.retain(|n| !gone.contains(&n.id));
            v.visual_edges
                .retain(|e| !gone.contains(&e.from) && !gone.contains(&e.to));
            v.stub_rects.retain(|k, _| !doomed.contains(k));
        }
        Ok(())
    }

    /// Gives every stub in the view a position, keeping the ones the user placed (stored per view).
    pub fn ensure_stub_layout(&mut self, view_id: ViewId) {
        let stubs = self.external_stubs(view_id);
        let edges = self.derived_edges(view_id);
        let Some(view) = self.views.get(&view_id) else {
            return;
        };
        let bounds = view
            .nodes
            .iter()
            .map(|n| n.rect)
            .reduce(|a, b| a.union(&b))
            .unwrap_or(Rect::new(80.0, 120.0, DEFAULT_NODE_W, DEFAULT_NODE_H));
        let missing: Vec<ComponentId> = stubs
            .into_iter()
            .filter(|c| !view.stub_rects.contains_key(c))
            .collect();
        if missing.is_empty() {
            return;
        }
        // Incoming-only stubs go on the left, the rest on the right, next to the node they touch.
        let mut todo: Vec<(ComponentId, bool, f32)> = missing
            .into_iter()
            .map(|c| {
                let incoming_only = edges
                    .iter()
                    .filter(|e| e.from == Endpoint::External(c) || e.to == Endpoint::External(c))
                    .all(|e| e.from == Endpoint::External(c));
                let partner_y = edges
                    .iter()
                    .find_map(|e| match (e.from, e.to) {
                        (Endpoint::External(x), Endpoint::Node(n))
                        | (Endpoint::Node(n), Endpoint::External(x))
                            if x == c =>
                        {
                            view.node_for_component(n).map(|nd| nd.rect.center().1)
                        }
                        _ => None,
                    })
                    .unwrap_or(bounds.y + STUB_H / 2.0);
                (c, incoming_only, partner_y)
            })
            .collect();
        // Top to bottom by partner, so the cursor only pushes stubs down past ones that belong
        // higher up and their arrows do not cross under each other.
        todo.sort_by(|a, b| a.2.total_cmp(&b.2));
        let mut placed: Vec<(ComponentId, Rect)> = vec![];
        let mut left_y = bounds.y;
        let mut right_y = bounds.y;
        for (c, incoming_only, partner_y) in todo {
            let (x, cursor) = if incoming_only {
                (bounds.x - 120.0 - STUB_W, &mut left_y)
            } else {
                (bounds.x + bounds.w + 120.0, &mut right_y)
            };
            let y = (partner_y - STUB_H / 2.0).max(*cursor);
            *cursor = y + STUB_H + 24.0;
            placed.push((c, Rect::new(x, y, STUB_W, STUB_H)));
        }
        let view = self.views.get_mut(&view_id).unwrap();
        for (c, r) in placed {
            view.stub_rects.insert(c, r);
        }
    }

    // ---- Persistence ---------------------------------------------------

    /// Whether this differs from `saved` in more than where each view is scrolled and zoomed.
    pub fn edited_since(&self, saved: &Project) -> bool {
        let mut now = self.clone();
        for (id, view) in now.views.iter_mut() {
            if let Some(old) = saved.view(*id) {
                view.camera = old.camera;
            }
        }
        now != *saved
    }

    /// Pretty JSON with stable key order, so diffs stay readable in git.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("project serializes")
    }

    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        let mut p: Project = serde_json::from_str(s)?;
        let max = p
            .components
            .keys()
            .map(|c| c.0)
            .chain(p.relationships.keys().map(|r| r.0))
            .chain(p.views.keys().map(|v| v.0))
            .chain(
                p.views
                    .values()
                    .flat_map(|v| v.nodes.iter().map(|n| n.id.0)),
            )
            .max()
            .unwrap_or(0);
        p.next_id = p.next_id.max(max + 1);
        if p.existing_view_for(None).is_none() {
            p.view_for(None);
        }
        Ok(p)
    }
}

#[cfg(test)]
mod tests;
