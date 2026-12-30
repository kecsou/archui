//! archui GPUI prototype.
//!
//! Validates the canvas approach before committing to an architecture: custom-painted nodes and
//! arrows, hit testing, pan/zoom transforms, text, and the drill-down transition, all driven by the
//! UI-independent `archui-model` crate.

mod paint;
mod panels;
mod search;
mod session;
mod workspace;

use archui_model::workspace::Workspace;
use archui_model::{
    sample, Camera, ComponentId, DerivedEdge, Endpoint, NodeId, NodeKind, Project, Rect, View,
    ViewId, DEFAULT_NODE_H, DEFAULT_NODE_W,
};
use gpui::{
    actions, div, img, prelude::*, px, rgb, size, App, Application, AssetSource, AsyncApp, Bounds,
    Context, CursorStyle, FocusHandle, Focusable, ImageSource, KeyBinding, Menu, MenuItem,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathPromptOptions, Pixels, Point,
    PromptLevel, Resource, ScrollWheelEvent, SharedString, Task, Window, WindowBounds,
    WindowHandle, WindowOptions,
};
use paint::{
    badge_rect, enter_button_rect, resize_handle_rect, EdgeDraw, NodeDraw, NodeStyle, Popover,
    Scene, INK, MUTED,
};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use workspace::{Doc, DocId, Overlay, Pane};

actions!(
    archui,
    [
        UpLevel,
        Back,
        Forward,
        ToggleMode,
        EnterSelected,
        RemoveFromView,
        DeleteComponent,
        NewComponent,
        NewShape,
        PromoteShape,
        HideArrow,
        ShowHiddenArrows,
        FitView,
        ToggleLeftPanel,
        ToggleRightPanel,
        Open,
        AddFolder,
        NewProject,
        NewWindow,
        OpenWorkspace,
        SaveWorkspaceAs,
        Save,
        SaveAll,
        NewTab,
        CloseTab,
        NextTab,
        PreviousTab,
        ToggleSplit,
        Search,
        Quit,
    ]
);

// `img(Image::from_bytes(Svg, ..))` swaps red and blue in GPUI 0.2.2; the asset loader does not.
struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok((path == "icon.svg").then_some(Cow::Borrowed(ICON)))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Edit,
    Explore,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    EnterButton(NodeId),
    ResizeHandle(NodeId),
    Node(NodeId),
    Stub(ComponentId),
    Badge(usize),
    Empty,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Selection {
    Node(NodeId),
    Stub(ComponentId),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug)]
struct Panel {
    width: f32,
    open: bool,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    Pan { start: Point<Pixels>, cam: Camera },
    MoveNode { node: NodeId, last: (f32, f32) },
    MoveStub { comp: ComponentId, last: (f32, f32) },
    Resize { node: NodeId },
    Connect { from: NodeId, to: (f32, f32) },
    Panel(Side),
}

struct Transition {
    started: Instant,
    from_cam: Camera,
    to_cam: Camera,
    target: ViewId,
    select_after: Option<Selection>,
    switched: bool,
}

const ZOOM_IN: Duration = Duration::from_millis(160);
const FADE_IN: Duration = Duration::from_millis(120);
const MIN_PANEL_W: f32 = 160.0;
const ICON: &[u8] = include_bytes!("../icon.svg");

/// One window: a workspace of open projects shown through tabs, in one or two panes.
///
/// There is always at least one project, one pane, and one tab in every pane.
struct ArchUi {
    docs: Vec<Doc>,
    next_doc: DocId,
    panes: Vec<Pane>,
    /// The pane that has the keyboard. `project()`, `tab()` and most methods refer to its active tab.
    pane: usize,
    /// Projects of this workspace whose file could not be read. Kept so they are not forgotten.
    missing: Vec<PathBuf>,
    /// Where the workspace was saved by name, if it was.
    workspace_file: Option<PathBuf>,
    remembered: Workspace,
    overlay: Option<Overlay>,
    overlay_focus: FocusHandle,
    /// A "save your changes?" question is on screen.
    asking: bool,
    mode: Mode,
    drag: Option<Drag>,
    focus: FocusHandle,
    status: String,
    left: Panel,
    right: Panel,
    /// Whether to bring the right panel back when the split view closes.
    reopen_right: bool,
}

impl ArchUi {
    fn owner(&self) -> Option<ComponentId> {
        self.project().view(self.tab().view).and_then(|v| v.owner)
    }

    fn view_now(&mut self) -> Option<&mut View> {
        let view = self.tab().view;
        self.project_mut().view_mut(view)
    }

    fn cam(&self) -> Camera {
        if let Some(cam) = self.tab().cams.get(&self.tab().view) {
            return *cam;
        }
        self.project()
            .view(self.tab().view)
            .map(|v| v.camera)
            .unwrap_or_default()
    }

    /// The camera belongs to the tab, so two tabs can look at one diagram differently. The project
    /// remembers the last one.
    fn set_cam(&mut self, cam: Camera) {
        let view = self.tab().view;
        self.tab_mut().cams.insert(view, cam);
        if let Some(v) = self.view_now() {
            v.camera = cam;
        }
    }

    fn canvas_size(&self) -> (f32, f32) {
        self.panes[self.pane]
            .bounds
            .get()
            .map(|b| (b.size.width.into(), b.size.height.into()))
            .unwrap_or((900.0, 700.0))
    }

    fn to_world(&self, pos: Point<Pixels>) -> Option<(f32, f32)> {
        let b = self.panes[self.pane].bounds.get()?;
        let cam = self.cam();
        let x: f32 = (pos.x - b.origin.x).into();
        let y: f32 = (pos.y - b.origin.y).into();
        Some(((x - cam.pan_x) / cam.zoom, (y - cam.pan_y) / cam.zoom))
    }

    fn in_canvas(&self, pos: Point<Pixels>) -> bool {
        self.panes[self.pane]
            .bounds
            .get()
            .is_some_and(|b| b.contains(&pos))
    }

    fn rect_for_endpoint(&self, ep: Endpoint) -> Option<Rect> {
        let v = self.project().view(self.tab().view)?;
        match ep {
            Endpoint::Node(c) => v.node_for_component(c).map(|n| n.rect),
            Endpoint::External(c) => v.stub_rects.get(&c).copied(),
        }
    }

    fn content_bounds(&self, view: ViewId) -> Option<Rect> {
        let v = self.project().view(view)?;
        v.nodes
            .iter()
            .map(|n| n.rect)
            .chain(v.stub_rects.values().copied())
            .reduce(|a, b| a.union(&b))
    }

    fn camera_fitting(&self, r: Rect, max_zoom: f32) -> Camera {
        let (w, h) = self.canvas_size();
        let zoom = ((w - 96.0) / r.w)
            .min((h - 96.0) / r.h)
            .clamp(0.2, max_zoom);
        Camera {
            zoom,
            pan_x: w / 2.0 - (r.x + r.w / 2.0) * zoom,
            pan_y: h / 2.0 - (r.y + r.h / 2.0) * zoom,
        }
    }

    // ---- Hit testing ---------------------------------------------------

    fn hit(&self, wx: f32, wy: f32) -> Hit {
        let Some(v) = self.project().view(self.tab().view) else {
            return Hit::Empty;
        };
        let edit = self.mode == Mode::Edit;
        for (i, e) in self.tab().edges_cache.iter().enumerate() {
            if e.count() > 1 {
                if let Some(d) = self.edge_draw(e) {
                    if badge_rect(&d).inflate(4.0).contains(wx, wy) {
                        return Hit::Badge(i);
                    }
                }
            }
        }
        for n in v.nodes.iter().rev() {
            if edit
                && self.tab().selection == Some(Selection::Node(n.id))
                && resize_handle_rect(&n.rect).contains(wx, wy)
            {
                return Hit::ResizeHandle(n.id);
            }
            if n.rect.contains(wx, wy) {
                if edit
                    && matches!(n.kind, NodeKind::Component(c) if self.project().has_inside(c))
                    && enter_button_rect(&n.rect).contains(wx, wy)
                {
                    return Hit::EnterButton(n.id);
                }
                return Hit::Node(n.id);
            }
        }
        for (c, r) in &v.stub_rects {
            if r.contains(wx, wy) && self.project().external_stubs(self.tab().view).contains(c) {
                return Hit::Stub(*c);
            }
        }
        Hit::Empty
    }

    // ---- Navigation ----------------------------------------------------

    fn node_component(&self, node: NodeId) -> Option<ComponentId> {
        match self.project().view(self.tab().view)?.node(node)?.kind {
            NodeKind::Component(c) => Some(c),
            NodeKind::Shape { .. } => None,
        }
    }

    /// Drill into a component with the zoom-in transition.
    fn enter(&mut self, c: ComponentId, cx: &mut Context<Self>) {
        let from_rect = self
            .project()
            .view(self.tab().view)
            .and_then(|v| v.node_for_component(c))
            .map(|n| n.rect);
        let target = self.automatic(|p| p.view_for(Some(c)));
        let from_cam = self.cam();
        let to_cam = match from_rect {
            Some(r) => self.camera_fitting(r, 8.0),
            None => from_cam,
        };
        self.go_to(target, true, None, Some((from_cam, to_cam)), cx);
        self.status = format!("Inside {}", self.project().name(c));
    }

    fn go_to(
        &mut self,
        target: ViewId,
        record: bool,
        select_after: Option<Selection>,
        zoom: Option<(Camera, Camera)>,
        cx: &mut Context<Self>,
    ) {
        if target == self.tab().view && select_after.is_none() {
            return;
        }
        if record && target != self.tab().view {
            let from = self.tab().view;
            self.tab_mut().back.push(from);
            self.tab_mut().forward.clear();
        }
        self.tab_mut().popover_edge = None;
        self.drag = None;
        match zoom {
            Some((from_cam, to_cam)) => {
                self.tab_mut().transition = Some(Transition {
                    started: Instant::now(),
                    from_cam,
                    to_cam,
                    target,
                    select_after,
                    switched: false,
                });
            }
            None => self.switch_now(target, select_after),
        }
        cx.notify();
    }

    fn switch_now(&mut self, target: ViewId, select_after: Option<Selection>) {
        let tab = self.tab_mut();
        tab.view = target;
        tab.selection = select_after;
        // The hovered thing belonged to the old view; the next mouse move recomputes it.
        tab.hover = Hit::Empty;
        self.refresh_view_data();
        // Show in the project list where we are.
        let path = self.owner().map(|o| self.project().path(o));
        let id = self.tab().doc;
        self.doc_mut(id).expanded.extend(path.unwrap_or_default());
        // First visit: fit the content. Later visits keep the remembered camera, except the one from
        // the file in a split view, where it was meant for a wider canvas.
        let new_here = !self.tab().cams.contains_key(&target);
        let cam = self.cam();
        self.set_cam(cam);
        if cam == Camera::default() || (new_here && self.panes.len() == 2) {
            self.tab_mut().fit = true;
            self.fit_when_sized();
        }
    }

    /// Fit the diagram if that was asked for. Returns whether it still waits for the pane's size.
    fn fit_when_sized(&mut self) -> bool {
        if !self.tab().fit || self.tab().transition.as_ref().is_some_and(|t| !t.switched) {
            return false;
        }
        if self.panes[self.pane].bounds.get().is_none() {
            return true;
        }
        self.tab_mut().fit = false;
        if let Some(r) = self.content_bounds(self.tab().view) {
            let cam = self.camera_fitting(r.inflate(40.0), 1.0);
            self.set_cam(cam);
        }
        false
    }

    fn up_level(&mut self, cx: &mut Context<Self>) {
        let Some(owner) = self.owner() else { return };
        let parent = self.project().component(owner).and_then(|c| c.parent);
        let target = self.automatic(|p| p.view_for(parent));
        let sel = self
            .project()
            .view(target)
            .and_then(|v| v.node_for_component(owner))
            .map(|n| Selection::Node(n.id));
        self.go_to(target, true, sel, None, cx);
        self.status = "Up one level".into();
    }

    /// Jump to where a component lives (its parent's view) and select it.
    fn reveal(&mut self, c: ComponentId, cx: &mut Context<Self>) {
        let parent = self.project().component(c).and_then(|x| x.parent);
        let target = self.automatic(|p| p.view_for(parent));
        let sel = self
            .project()
            .view(target)
            .and_then(|v| v.node_for_component(c))
            .map(|n| Selection::Node(n.id));
        self.go_to(target, true, sel, None, cx);
        self.status = format!("Showing {}", self.project().name(c));
    }

    fn tick_transition(&mut self) -> f32 {
        let Some(t) = &mut self.tab_mut().transition else {
            return 0.0;
        };
        let el = t.started.elapsed();
        if el < ZOOM_IN {
            let k = ease(el.as_secs_f32() / ZOOM_IN.as_secs_f32());
            let cam = lerp_cam(t.from_cam, t.to_cam, k);
            let veil = k * 0.9;
            self.set_cam(cam);
            return veil;
        }
        if !t.switched {
            t.switched = true;
            let (target, sel, from_cam) = (t.target, t.select_after, t.from_cam);
            // Restore the parent's camera so going back lands where the user was.
            self.set_cam(from_cam);
            self.switch_now(target, sel);
        }
        let t = self.tab().transition.as_ref().unwrap();
        let el = t.started.elapsed() - ZOOM_IN;
        if el < FADE_IN {
            return 0.9 * (1.0 - el.as_secs_f32() / FADE_IN.as_secs_f32());
        }
        self.tab_mut().transition = None;
        0.0
    }

    // ---- Scene ---------------------------------------------------------

    fn edge_draw(&self, e: &DerivedEdge) -> Option<EdgeDraw> {
        let from = self.rect_for_endpoint(e.from)?;
        let to = self.rect_for_endpoint(e.to)?;
        let label = if e.count() == 1 {
            let r = &self.project().relationships[&e.relationships[0]];
            if !r.label.is_empty() {
                r.label.clone()
            } else {
                r.kind.map(|k| k.label().to_string()).unwrap_or_default()
            }
        } else {
            String::new()
        };
        let sel_comp = match self.tab().selection {
            Some(Selection::Node(n)) => self.node_component(n),
            Some(Selection::Stub(c)) => Some(c),
            None => None,
        };
        let highlighted =
            sel_comp.is_some_and(|c| e.from.component() == c || e.to.component() == c);
        Some(EdgeDraw {
            from,
            to,
            kind: e.kind,
            count: e.count(),
            label,
            visual_only: false,
            highlighted,
        })
    }

    fn build_scene(&self, veil: f32) -> Scene {
        let v = self.project().view(self.tab().view).expect("current view");
        let edit = self.mode == Mode::Edit;
        let mut nodes = vec![];
        for n in &v.nodes {
            let selected = self.tab().selection == Some(Selection::Node(n.id));
            let hovered = self.tab().hover == Hit::Node(n.id) && !edit;
            match &n.kind {
                NodeKind::Component(c) => {
                    let inside = self.project().children(Some(*c)).len();
                    let subtitle = match inside {
                        0 => String::new(),
                        1 => "1 component inside".to_string(),
                        k => format!("{k} components inside"),
                    };
                    nodes.push(NodeDraw {
                        rect: n.rect,
                        title: self.project().name(*c).to_string(),
                        subtitle,
                        style: NodeStyle::Component,
                        selected,
                        hovered,
                        show_enter: edit && self.project().has_inside(*c),
                        show_handles: edit && selected,
                    });
                }
                NodeKind::Shape { text } => nodes.push(NodeDraw {
                    rect: n.rect,
                    title: text.clone(),
                    subtitle: String::new(),
                    style: NodeStyle::Shape,
                    selected,
                    hovered: false,
                    show_enter: false,
                    show_handles: edit && selected,
                }),
            }
        }
        let stubs = self.project().external_stubs(self.tab().view);
        for c in &stubs {
            let Some(r) = v.stub_rects.get(c) else {
                continue;
            };
            let where_ = self
                .project()
                .component(*c)
                .and_then(|x| x.parent)
                .map(|p| self.project().name(p).to_string())
                .unwrap_or_else(|| "Overview".into());
            nodes.push(NodeDraw {
                rect: *r,
                title: self.project().name(*c).to_string(),
                subtitle: format!("↗ {where_}"),
                style: NodeStyle::Stub,
                selected: self.tab().selection == Some(Selection::Stub(*c)),
                hovered: self.tab().hover == Hit::Stub(*c),
                show_enter: false,
                show_handles: false,
            });
        }

        let mut edges: Vec<EdgeDraw> = self
            .tab()
            .edges_cache
            .iter()
            .filter_map(|e| self.edge_draw(e))
            .collect();
        for ve in &v.visual_edges {
            if let (Some(a), Some(b)) = (v.node(ve.from), v.node(ve.to)) {
                edges.push(EdgeDraw {
                    from: a.rect,
                    to: b.rect,
                    kind: None,
                    count: 1,
                    label: String::new(),
                    visual_only: true,
                    highlighted: false,
                });
            }
        }

        let band = v.owner.and_then(|_| {
            let r = v.nodes.iter().map(|n| n.rect).reduce(|a, b| a.union(&b))?;
            Some((
                r.inflate(48.0),
                format!("INSIDE · {} COMPONENTS", v.nodes.len()),
            ))
        });

        let connect_preview = match self.drag {
            Some(Drag::Connect { from, to }) => v.node(from).map(|n| (n.rect, to)),
            _ => None,
        };

        let popover = self.tab().popover_edge.and_then(|i| {
            let e = self.tab().edges_cache.get(i)?;
            let d = self.edge_draw(e)?;
            let (mx, my) = paint::edge_midpoint(&d);
            let rows = e
                .relationships
                .iter()
                .map(|id| {
                    let r = &self.project().relationships[id];
                    (
                        format!(
                            "{} → {}",
                            self.project().name(r.from),
                            self.project().name(r.to)
                        ),
                        r.kind.map(|k| k.label().to_string()).unwrap_or_default(),
                    )
                })
                .collect();
            Some(Popover {
                anchor: (mx, my),
                title: format!(
                    "{} → {} · {} relationships",
                    self.project().name(e.from.component()),
                    self.project().name(e.to.component()),
                    e.count()
                ),
                rows,
                footer: if edit {
                    "H hides this arrow · Shift+H shows hidden".into()
                } else {
                    "Click elsewhere to close".into()
                },
            })
        });

        Scene {
            cam: v.camera,
            band,
            nodes,
            edges,
            connect_preview,
            popover,
            veil,
        }
    }

    // ---- Mouse ---------------------------------------------------------

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        if self.tab().transition.is_some() || !self.in_canvas(ev.position) {
            return;
        }
        let Some((wx, wy)) = self.to_world(ev.position) else {
            return;
        };
        let hit = self.hit(wx, wy);
        if !matches!(hit, Hit::Badge(_)) {
            self.tab_mut().popover_edge = None;
        }
        match (self.mode, hit) {
            (_, Hit::Badge(i)) => {
                self.tab_mut().popover_edge = if self.tab().popover_edge == Some(i) {
                    None
                } else {
                    Some(i)
                };
            }
            (Mode::Edit, Hit::EnterButton(n)) => {
                if let Some(c) = self.node_component(n) {
                    self.enter(c, cx);
                }
            }
            (Mode::Edit, Hit::ResizeHandle(n)) => self.drag = Some(Drag::Resize { node: n }),
            (Mode::Edit, Hit::Node(n)) => {
                self.tab_mut().selection = Some(Selection::Node(n));
                self.drag = Some(if ev.modifiers.alt {
                    Drag::Connect {
                        from: n,
                        to: (wx, wy),
                    }
                } else {
                    Drag::MoveNode {
                        node: n,
                        last: (wx, wy),
                    }
                });
            }
            (Mode::Edit, Hit::Stub(c)) => {
                self.tab_mut().selection = Some(Selection::Stub(c));
                self.drag = Some(Drag::MoveStub {
                    comp: c,
                    last: (wx, wy),
                });
            }
            (Mode::Explore, Hit::Node(n)) => match self.node_component(n) {
                Some(c) => self.enter(c, cx),
                None => self.tab_mut().selection = Some(Selection::Node(n)),
            },
            (Mode::Explore, Hit::Stub(c)) => self.reveal(c, cx),
            (_, Hit::Empty) | (Mode::Explore, _) => {
                self.tab_mut().selection = None;
                self.drag = Some(Drag::Pan {
                    start: ev.position,
                    cam: self.cam(),
                });
            }
        }
        cx.notify();
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some((wx, wy)) = self.to_world(ev.position) else {
            return;
        };
        match self.drag {
            Some(Drag::Pan { start, cam }) => {
                let dx: f32 = (ev.position.x - start.x).into();
                let dy: f32 = (ev.position.y - start.y).into();
                self.set_cam(Camera {
                    pan_x: cam.pan_x + dx,
                    pan_y: cam.pan_y + dy,
                    ..cam
                });
                cx.notify();
            }
            Some(Drag::MoveNode { node, last }) => {
                if let Some(n) = self.view_now().and_then(|v| v.node_mut(node)) {
                    n.rect.x += wx - last.0;
                    n.rect.y += wy - last.1;
                }
                self.drag = Some(Drag::MoveNode {
                    node,
                    last: (wx, wy),
                });
                cx.notify();
            }
            Some(Drag::MoveStub { comp, last }) => {
                if let Some(r) = self.view_now().and_then(|v| v.stub_rects.get_mut(&comp)) {
                    r.x += wx - last.0;
                    r.y += wy - last.1;
                }
                self.drag = Some(Drag::MoveStub {
                    comp,
                    last: (wx, wy),
                });
                cx.notify();
            }
            Some(Drag::Resize { node }) => {
                if let Some(n) = self.view_now().and_then(|v| v.node_mut(node)) {
                    n.rect.w = (wx - n.rect.x).max(80.0);
                    n.rect.h = (wy - n.rect.y).max(48.0);
                }
                cx.notify();
            }
            Some(Drag::Connect { from, .. }) => {
                self.drag = Some(Drag::Connect { from, to: (wx, wy) });
                cx.notify();
            }
            // Handled on the root element, since the pointer is usually over the panel.
            Some(Drag::Panel(_)) => {}
            None => {
                let h = if self.in_canvas(ev.position) {
                    self.hit(wx, wy)
                } else {
                    Hit::Empty
                };
                if h != self.tab().hover {
                    self.tab_mut().hover = h;
                    cx.notify();
                }
            }
        }
    }

    fn mouse_up(&mut self, ev: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Drag::Connect { from, .. }) = self.drag {
            // Diagrams go on under the panels and the other pane; only what is visible counts.
            let inside = self.in_canvas(ev.position);
            if let Some((wx, wy)) = self.to_world(ev.position).filter(|_| inside) {
                match self.hit(wx, wy) {
                    Hit::Node(to) | Hit::EnterButton(to) if to != from => {
                        let view = self.tab().view;
                        let _ = self.project_mut().connect_nodes(view, from, to);
                        self.status = "Connected".into();
                    }
                    Hit::Stub(c) => {
                        if let Some(a) = self.node_component(from) {
                            let _ = self.project_mut().add_relationship(
                                a,
                                c,
                                Some(archui_model::RelKind::Sync),
                                "",
                            );
                            self.status = format!("Relationship to {}", self.project().name(c));
                        }
                    }
                    _ => {}
                }
                self.refresh_view_data();
            }
        }
        self.drag = None;
        cx.notify();
    }

    fn scroll(&mut self, ev: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.in_canvas(ev.position) || self.tab().transition.is_some() {
            return;
        }
        let d = ev.delta.pixel_delta(window.line_height());
        let (dx, dy): (f32, f32) = (d.x.into(), d.y.into());
        if ev.modifiers.platform || ev.modifiers.control {
            self.zoom_at(ev.position, 1.0 + dy * 0.01, cx);
            return;
        }
        let mut cam = self.cam();
        cam.pan_x += dx;
        cam.pan_y += dy;
        self.set_cam(cam);
        cx.notify();
    }

    /// Zoom around the cursor. Plain zoom only changes scale: it never enters a component.
    fn zoom_at(&mut self, pos: Point<Pixels>, factor: f32, cx: &mut Context<Self>) {
        let Some(b) = self.panes[self.pane].bounds.get() else {
            return;
        };
        if !b.contains(&pos) || self.tab().transition.is_some() {
            return;
        }
        let (mx, my) = ((pos.x - b.origin.x).into(), (pos.y - b.origin.y).into());
        self.set_cam(zoom_cam(self.cam(), mx, my, factor));
        cx.notify();
    }

    /// A pinch zooms the pane under the pointer.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn pinch(&mut self, pos: Point<Pixels>, factor: f32, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            return;
        }
        for pane in 0..self.panes.len() {
            self.on_pane(pane, |this| this.zoom_at(pos, factor, cx));
        }
    }

    fn resize_panel(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Drag::Panel(side)) = self.drag else {
            return;
        };
        let total: f32 = window.viewport_size().width.into();
        let x: f32 = ev.position.x.into();
        // At most 40% each, so the canvas never disappears.
        let max = (total * 0.4).max(MIN_PANEL_W);
        match side {
            Side::Left => self.left.width = x.clamp(MIN_PANEL_W, max),
            Side::Right => self.right.width = (total - x).clamp(MIN_PANEL_W, max),
        }
        cx.notify();
    }

    // ---- Actions -------------------------------------------------------

    fn selected_node(&self) -> Option<NodeId> {
        match self.tab().selection {
            Some(Selection::Node(n)) => Some(n),
            _ => None,
        }
    }

    fn act_up(&mut self, _: &UpLevel, _: &mut Window, cx: &mut Context<Self>) {
        if self.tab_mut().popover_edge.take().is_some() {
            cx.notify();
            return;
        }
        self.up_level(cx);
    }

    fn act_back(&mut self, _: &Back, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = self.tab_mut().back.pop() {
            let from = self.tab().view;
            self.tab_mut().forward.push(from);
            self.go_to(v, false, None, None, cx);
        }
    }

    fn act_forward(&mut self, _: &Forward, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = self.tab_mut().forward.pop() {
            let from = self.tab().view;
            self.tab_mut().back.push(from);
            self.go_to(v, false, None, None, cx);
        }
    }

    fn act_toggle_mode(&mut self, _: &ToggleMode, _: &mut Window, cx: &mut Context<Self>) {
        self.set_mode(
            if self.mode == Mode::Edit {
                Mode::Explore
            } else {
                Mode::Edit
            },
            cx,
        );
    }

    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.drag = None;
        if mode == Mode::Explore {
            self.tab_mut().selection = None;
        }
        self.status = match mode {
            Mode::Edit => "Edit mode".into(),
            Mode::Explore => "Explore mode".into(),
        };
        cx.notify();
    }

    fn act_enter(&mut self, _: &EnterSelected, _: &mut Window, cx: &mut Context<Self>) {
        let c = match self.tab().selection {
            Some(Selection::Node(n)) => self.node_component(n),
            Some(Selection::Stub(c)) => {
                self.reveal(c, cx);
                return;
            }
            None => None,
        };
        if let Some(c) = c {
            self.enter(c, cx);
        }
    }

    fn act_remove(&mut self, _: &RemoveFromView, _: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Edit {
            return;
        }
        if let Some(n) = self.selected_node() {
            let view = self.tab().view;
            let _ = self.project_mut().remove_from_view(view, n);
            self.tab_mut().selection = None;
            self.status =
                "Removed from this view. The component still exists (Cmd+Backspace deletes it)"
                    .into();
            self.refresh_view_data();
            cx.notify();
        }
    }

    fn act_delete(&mut self, _: &DeleteComponent, _: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Edit {
            return;
        }
        if let Some(c) = self.selected_node().and_then(|n| self.node_component(n)) {
            let name = self.project().name(c).to_string();
            let _ = self.project_mut().delete_component(c);
            self.tab_mut().selection = None;
            self.status = format!("Deleted {name} and everything inside it");
            self.refresh_view_data();
            cx.notify();
        }
    }

    fn spawn_rect(&self) -> Rect {
        let (w, h) = self.canvas_size();
        let cam = self.cam();
        let cx = (w / 2.0 - cam.pan_x) / cam.zoom;
        let cy = (h / 2.0 - cam.pan_y) / cam.zoom;
        Rect::new(
            cx - DEFAULT_NODE_W / 2.0,
            cy - DEFAULT_NODE_H / 2.0,
            DEFAULT_NODE_W,
            DEFAULT_NODE_H,
        )
    }

    fn act_new_component(&mut self, _: &NewComponent, _: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Edit {
            return;
        }
        let n = self.project().children(self.owner()).len() + 1;
        let rect = self.spawn_rect();
        let owner = self.owner();
        if let Ok((_, node)) =
            self.project_mut()
                .add_component(owner, format!("Component {n}"), rect)
        {
            self.tab_mut().selection = Some(Selection::Node(node));
            self.refresh_view_data();
            cx.notify();
        }
    }

    fn act_new_shape(&mut self, _: &NewShape, _: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Edit {
            return;
        }
        let rect = self.spawn_rect();
        let view = self.tab().view;
        if let Ok(node) = self.project_mut().add_shape(view, "Note", rect) {
            self.tab_mut().selection = Some(Selection::Node(node));
            cx.notify();
        }
    }

    fn act_promote(&mut self, _: &PromoteShape, _: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Edit {
            return;
        }
        if let Some(n) = self.selected_node() {
            let view = self.tab().view;
            if let Ok(c) = self.project_mut().promote_shape(view, n) {
                self.status = format!("{} is now a component", self.project().name(c));
                self.refresh_view_data();
                cx.notify();
            }
        }
    }

    fn act_hide(&mut self, _: &HideArrow, _: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Edit {
            return;
        }
        if let Some(e) = self
            .tab()
            .popover_edge
            .and_then(|i| self.tab().edges_cache.get(i))
            .cloned()
        {
            if let Some(v) = self.view_now() {
                v.hidden_edges.insert((e.from, e.to));
            }
            self.tab_mut().popover_edge = None;
            self.status = "Arrow hidden in this view. Shift+H shows hidden arrows".into();
            self.refresh_view_data();
            cx.notify();
        }
    }

    fn act_show_hidden(&mut self, _: &ShowHiddenArrows, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = self.view_now() {
            v.hidden_edges.clear();
        }
        self.refresh_view_data();
        cx.notify();
    }

    fn act_fit(&mut self, _: &FitView, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(r) = self.content_bounds(self.tab().view) {
            let cam = self.camera_fitting(r.inflate(40.0), 1.5);
            self.set_cam(cam);
            cx.notify();
        }
    }

    fn act_toggle_left(&mut self, _: &ToggleLeftPanel, _: &mut Window, cx: &mut Context<Self>) {
        self.left.open = !self.left.open;
        cx.notify();
    }

    fn act_toggle_right(&mut self, _: &ToggleRightPanel, _: &mut Window, cx: &mut Context<Self>) {
        self.right.open = !self.right.open;
        cx.notify();
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Scale the camera while keeping the world point under canvas position (`mx`, `my`) still.
fn zoom_cam(cam: Camera, mx: f32, my: f32, factor: f32) -> Camera {
    let zoom = (cam.zoom * factor.clamp(0.5, 1.5)).clamp(0.15, 6.0);
    let k = zoom / cam.zoom;
    Camera {
        zoom,
        pan_x: mx - (mx - cam.pan_x) * k,
        pan_y: my - (my - cam.pan_y) * k,
    }
}

/// Call `handler` with the scale change of every trackpad pinch step.
// ponytail: macOS only, because GPUI 0.2.2 has no pinch event. Use its `.on_pinch` once released.
#[cfg(target_os = "macos")]
#[allow(unexpected_cfgs)] // from the objc 0.2 macros
fn on_pinch(handler: impl Fn(f32) + 'static) {
    use objc::{class, msg_send, runtime::Object, sel, sel_impl};
    const MASK_MAGNIFY: u64 = 1 << 30; // NSEventMaskMagnify
    let block = block::ConcreteBlock::new(move |event: *mut Object| -> *mut Object {
        let magnification: f64 = unsafe { msg_send![event, magnification] };
        handler(magnification as f32);
        event
    })
    .copy();
    // AppKit keeps the block and the monitor alive until the app quits.
    unsafe {
        let _: *mut Object = msg_send![class!(NSEvent),
            addLocalMonitorForEventsMatchingMask: MASK_MAGNIFY handler: &*block];
    }
}

/// Dock and app switcher icon: a bare binary has no app bundle to take one from.
#[cfg(target_os = "macos")]
#[allow(unexpected_cfgs)] // from the objc 0.2 macros
fn set_dock_icon() {
    use objc::{class, msg_send, runtime::Object, sel, sel_impl};
    unsafe {
        let data: *mut Object =
            msg_send![class!(NSData), dataWithBytes: ICON.as_ptr() length: ICON.len()];
        let image: *mut Object = msg_send![class!(NSImage), alloc];
        let image: *mut Object = msg_send![image, initWithData: data];
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, setApplicationIconImage: image];
    }
}

fn lerp_cam(a: Camera, b: Camera, t: f32) -> Camera {
    // Interpolate zoom geometrically so the motion feels uniform.
    let zoom = a.zoom * (b.zoom / a.zoom).powf(t);
    // Keep the point under the target centre moving smoothly by interpolating pan in world space.
    let k = |pa: f32, pb: f32, za: f32, zb: f32| {
        let wa = -pa / za;
        let wb = -pb / zb;
        -(wa + (wb - wa) * t) * zoom
    };
    Camera {
        zoom,
        pan_x: k(a.pan_x, b.pan_x, a.zoom, b.zoom),
        pan_y: k(a.pan_y, b.pan_y, a.zoom, b.zoom),
    }
}

impl Focusable for ArchUi {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn open_window(cx: &mut App) -> Option<WindowHandle<ArchUi>> {
    // Each new window a little lower and to the right, so none hides behind another.
    let step = px(28.0 * (cx.windows().len() % 6) as f32);
    let mut bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
    bounds.origin.x += step;
    bounds.origin.y += step;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("archui".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let handle = cx.open_window(options, |_, cx| cx.new(ArchUi::new)).ok()?;
    handle
        .update(cx, |view, window, cx| {
            window.focus(&view.focus);
            let this = cx.entity();
            window.on_window_should_close(cx, move |window, cx| {
                this.update(cx, |view, cx| view.close_window(window, cx));
                false
            });
        })
        .ok()?;
    Some(handle)
}

fn window_handles(cx: &App) -> Vec<WindowHandle<ArchUi>> {
    let windows = cx.windows();
    windows.iter().filter_map(|w| w.downcast()).collect()
}

/// The window in front, or any if none of ours is.
fn front_window(cx: &App) -> Option<WindowHandle<ArchUi>> {
    let active = cx.active_window().and_then(|w| w.downcast());
    active.or_else(|| window_handles(cx).pop())
}

/// Quit once every window agreed that nothing would be lost.
fn quit(cx: &mut App) {
    cx.spawn(async move |cx| {
        let windows = cx.update(|cx| window_handles(cx)).unwrap_or_default();
        for handle in windows {
            let ok = handle.update(cx, |view, window, cx| view.confirm_all(window, cx));
            if let Ok(ok) = ok {
                if !ok.await {
                    return;
                }
            }
        }
        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Bring back the windows of the last run, then add the files asked for on this one.
fn start(windows: Vec<session::StoredWindow>, mut files: Vec<PathBuf>, cx: &mut App) {
    for stored in windows {
        if let Some(handle) = open_window(cx) {
            // A workspace saved by name may have changed since, for example through git.
            let from_file = stored.file.as_ref().and_then(|f| {
                let text = std::fs::read_to_string(f).ok()?;
                Workspace::from_json(&text, f.parent()?).ok()
            });
            let state = from_file.unwrap_or(stored.workspace);
            let _ = handle.update(cx, |view, _, cx| view.restore(state, stored.file, cx));
        }
    }
    let restored = !window_handles(cx).is_empty();
    let default = PathBuf::from("archui-project.json");
    if !restored && files.is_empty() && default.exists() {
        files.push(default);
    }
    let handle = window_handles(cx).pop().or_else(|| open_window(cx));
    let Some(handle) = handle else { return };
    let _ = handle.update(cx, |view, window, cx| {
        let (there, new): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| f.exists());
        for path in new {
            let path = workspace::canonical(&path);
            view.create_project(path, window, cx);
        }
        if !there.is_empty() {
            view.open_paths(there, false, window, cx);
        } else if !restored && view.docs.iter().all(|d| d.sample) {
            view.act_open(&Open, window, cx);
        }
    });
}

/// Files opened from Finder. They can arrive before the app is ready.
#[derive(Default)]
struct FinderFiles {
    waiting: Vec<PathBuf>,
    app: Option<AsyncApp>,
}

fn key_bindings() -> Vec<KeyBinding> {
    const IN: Option<&str> = Some("ArchUi");
    let mut keys = vec![
        KeyBinding::new("escape", UpLevel, IN),
        KeyBinding::new("e", ToggleMode, IN),
        KeyBinding::new("enter", EnterSelected, IN),
        KeyBinding::new("backspace", RemoveFromView, IN),
        KeyBinding::new("delete", RemoveFromView, IN),
        KeyBinding::new("n", NewComponent, IN),
        KeyBinding::new("s", NewShape, IN),
        KeyBinding::new("p", PromoteShape, IN),
        KeyBinding::new("h", HideArrow, IN),
        KeyBinding::new("shift-h", ShowHiddenArrows, IN),
        KeyBinding::new("shift-1", FitView, IN),
        KeyBinding::new("ctrl-tab", NextTab, IN),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, IN),
        KeyBinding::new("cmd-q", Quit, None),
    ];
    for m in ["cmd", "ctrl"] {
        let key = |rest: &str| format!("{m}-{rest}");
        keys.extend([
            KeyBinding::new(&key("["), Back, IN),
            KeyBinding::new(&key("]"), Forward, IN),
            KeyBinding::new(&key("backspace"), DeleteComponent, IN),
            KeyBinding::new(&key("b"), ToggleLeftPanel, IN),
            KeyBinding::new(&key("alt-b"), ToggleRightPanel, IN),
            KeyBinding::new(&key("o"), Open, IN),
            KeyBinding::new(&key("shift-o"), AddFolder, IN),
            KeyBinding::new(&key("n"), NewProject, IN),
            KeyBinding::new(&key("shift-n"), NewWindow, IN),
            KeyBinding::new(&key("s"), Save, IN),
            KeyBinding::new(&key("alt-s"), SaveAll, IN),
            KeyBinding::new(&key("t"), NewTab, IN),
            KeyBinding::new(&key("w"), CloseTab, IN),
            KeyBinding::new(&key("d"), ToggleSplit, IN),
            KeyBinding::new(&key("\\"), ToggleSplit, IN),
            KeyBinding::new(&key("p"), Search, IN),
        ]);
    }
    keys
}

fn menus() -> Vec<Menu> {
    let menu = |name: &'static str, items| Menu {
        name: name.into(),
        items,
    };
    vec![
        menu("archui", vec![MenuItem::action("Quit archui", Quit)]),
        menu(
            "File",
            vec![
                MenuItem::action("New Project…", NewProject),
                MenuItem::action("New Window", NewWindow),
                MenuItem::separator(),
                MenuItem::action("Add Project…", Open),
                MenuItem::action("Add Folder…", AddFolder),
                MenuItem::separator(),
                MenuItem::action("Open Workspace…", OpenWorkspace),
                MenuItem::action("Save Workspace As…", SaveWorkspaceAs),
                MenuItem::separator(),
                MenuItem::action("Save", Save),
                MenuItem::action("Save All", SaveAll),
                MenuItem::separator(),
                MenuItem::action("New Tab", NewTab),
                MenuItem::action("Close Tab", CloseTab),
            ],
        ),
        menu(
            "View",
            vec![
                MenuItem::action("Search All Projects", Search),
                MenuItem::action("Split View", ToggleSplit),
                MenuItem::action("Next Tab", NextTab),
                MenuItem::action("Previous Tab", PreviousTab),
                MenuItem::separator(),
                MenuItem::action("Show or Hide Left Menu", ToggleLeftPanel),
                MenuItem::action("Show or Hide Right Menu", ToggleRightPanel),
                MenuItem::action("Fit Diagram", FitView),
            ],
        ),
    ]
}

fn main() {
    let app = Application::new().with_assets(Assets);
    let finder = Rc::new(RefCell::new(FinderFiles::default()));
    app.on_open_urls({
        let finder = finder.clone();
        move |urls| {
            let paths: Vec<PathBuf> = urls
                .iter()
                .filter_map(|u| url::Url::parse(u).ok()?.to_file_path().ok())
                .collect();
            let mut finder = finder.borrow_mut();
            let Some(cx) = &finder.app else {
                finder.waiting.extend(paths);
                return;
            };
            cx.spawn(async move |cx| {
                let front = cx.update(|cx| front_window(cx)).ok().flatten();
                if let Some(window) = front {
                    let _ = window.update(cx, |view, window, cx| {
                        view.open_paths(paths, false, window, cx)
                    });
                }
            })
            .detach();
        }
    });
    app.run(move |cx: &mut App| {
        cx.bind_keys(key_bindings());
        cx.set_menus(menus());
        cx.on_action(|_: &Quit, cx| quit(cx));
        cx.on_action(|_: &NewWindow, cx| {
            open_window(cx);
        });
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let (mut session, windows) = session::Session::load(session::default_file());
        // Written only once everything is back, so a crash on the way cannot lose it.
        let session_file = session.file.take();
        cx.set_global(session);
        let mut files: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
        {
            let mut finder = finder.borrow_mut();
            finder.app = Some(cx.to_async());
            files.append(&mut finder.waiting);
        }
        start(windows, files, cx);
        cx.global_mut::<session::Session>().file = session_file;

        #[cfg(target_os = "macos")]
        {
            set_dock_icon();
            let cx = cx.to_async();
            on_pinch(move |delta| {
                // Spawned so an event arriving while GPUI is borrowed cannot re-enter it.
                cx.spawn(async move |cx| {
                    let front = cx.update(|cx| front_window(cx)).ok().flatten();
                    if let Some(window) = front {
                        let _ = window.update(cx, |view, window, cx| {
                            view.pinch(window.mouse_position(), 1.0 + delta, cx)
                        });
                    }
                })
                .detach();
            });
        }
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests;
