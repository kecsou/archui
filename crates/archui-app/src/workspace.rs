//! Several projects in one window: opening, saving and closing them, tabs, and the split view.

use crate::{session::Session, *};
use archui_model::workspace::{self, PaneState, TabState};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub type DocId = u32;

/// An open project.
pub struct Doc {
    pub id: DocId,
    pub project: Project,
    /// The project as last opened or saved, to tell whether there are unsaved edits.
    pub saved: Project,
    pub file: Option<PathBuf>,
    /// Index into `panels::COLORS`.
    pub color: usize,
    /// The sample shown when nothing else is open. Opening a real project replaces it.
    pub sample: bool,
    pub tree_open: bool,
    pub expanded: HashSet<ComponentId>,
}

impl Doc {
    pub fn dirty(&self) -> bool {
        self.project.edited_since(&self.saved)
    }
}

/// A place in one project, with its own history, selection and zoom.
pub struct Tab {
    pub doc: DocId,
    pub view: ViewId,
    pub back: Vec<ViewId>,
    pub forward: Vec<ViewId>,
    pub selection: Option<Selection>,
    pub hover: Hit,
    pub popover_edge: Option<usize>,
    pub transition: Option<Transition>,
    pub edges_cache: Vec<DerivedEdge>,
    pub cams: HashMap<ViewId, Camera>,
    /// Fit the diagram as soon as the size of the pane is known.
    pub fit: bool,
}

#[derive(Default)]
pub struct Pane {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub scroll: gpui::ScrollHandle,
}

pub enum Overlay {
    AddMenu,
    WorkspaceMenu,
    Search(search::Search),
}

/// Absolute path without links, so one file is never opened twice under two names.
pub fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| {
        // Not there (yet): resolve the folder, which usually is.
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        match (abs.parent().map(std::fs::canonicalize), abs.file_name()) {
            (Some(Ok(dir)), Some(name)) => dir.join(name),
            _ => abs,
        }
    })
}

fn read_project(path: &Path) -> Result<Project, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    Project::from_json(&text).map_err(|e| e.to_string())
}

pub fn is_workspace(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == workspace::EXTENSION)
}

/// Every archui project under `dir`, skipping hidden and build folders.
pub fn find_projects(dir: &Path) -> Vec<PathBuf> {
    const DEPTH: usize = 5;
    const MAX_BYTES: u64 = 20_000_000;
    let mut found = vec![];
    let mut todo = vec![(dir.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            // Links are not followed, so a loop cannot trap the search.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if name.starts_with('.') || name == "node_modules" || name == "target" {
                continue;
            }
            if kind.is_dir() && depth < DEPTH {
                todo.push((entry.path(), depth + 1));
            } else if kind.is_file()
                && name.ends_with(".json")
                && entry.metadata().is_ok_and(|m| m.len() < MAX_BYTES)
                && read_project(&entry.path()).is_ok()
            {
                found.push(canonical(&entry.path()));
            }
        }
    }
    found.sort();
    found
}

impl ArchUi {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            docs: vec![],
            next_doc: 0,
            panes: vec![Pane::default()],
            pane: 0,
            missing: vec![],
            workspace_file: None,
            remembered: Workspace::default(),
            overlay: None,
            overlay_focus: cx.focus_handle(),
            asking: false,
            mode: Mode::Edit,
            drag: None,
            focus: cx.focus_handle(),
            status: "Sample project. Cmd+O opens a file, Cmd+S saves this one".into(),
            left: Panel {
                width: 260.0,
                open: true,
            },
            right: Panel {
                width: 300.0,
                open: true,
            },
            reopen_right: false,
        };
        let id = this.add_doc(sample::shop_platform().0, None);
        this.doc_mut(id).sample = true;
        this.show_doc(id);
        this
    }

    // ---- What is current -----------------------------------------------

    pub fn doc(&self, id: DocId) -> &Doc {
        self.docs.iter().find(|d| d.id == id).expect("open project")
    }

    pub fn doc_mut(&mut self, id: DocId) -> &mut Doc {
        self.docs
            .iter_mut()
            .find(|d| d.id == id)
            .expect("open project")
    }

    pub fn tab(&self) -> &Tab {
        let pane = &self.panes[self.pane];
        &pane.tabs[pane.active]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        let pane = &mut self.panes[self.pane];
        &mut pane.tabs[pane.active]
    }

    pub fn project(&self) -> &Project {
        &self.doc(self.tab().doc).project
    }

    pub fn project_mut(&mut self) -> &mut Project {
        let id = self.tab().doc;
        &mut self.doc_mut(id).project
    }

    /// Do something in another pane without moving the keyboard there.
    pub fn on_pane<R>(&mut self, pane: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let focused = std::mem::replace(&mut self.pane, pane);
        let result = f(self);
        self.pane = focused;
        result
    }

    pub fn focus_pane(&mut self, pane: usize) {
        self.pane = pane.min(self.panes.len() - 1);
    }

    /// Run a change the app makes by itself (first view of a component, stub layout) without
    /// counting it as an unsaved edit.
    pub fn automatic<R>(&mut self, change: impl FnOnce(&mut Project) -> R) -> R {
        let id = self.tab().doc;
        let doc = self.doc_mut(id);
        let clean = !doc.dirty();
        let result = change(&mut doc.project);
        if clean {
            doc.saved = doc.project.clone();
        }
        result
    }

    /// Bring every tab that shows the current project up to date after a change to it.
    pub fn refresh_view_data(&mut self) {
        let id = self.tab().doc;
        let root = self.project().root_view();
        let mut views = HashSet::new();
        let doc = self.docs.iter().find(|d| d.id == id).expect("open project");
        for tab in self.panes.iter_mut().flat_map(|p| &mut p.tabs) {
            if tab.doc != id {
                continue;
            }
            let exists = |v: &ViewId| doc.project.view(*v).is_some();
            tab.back.retain(exists);
            tab.forward.retain(exists);
            if !exists(&tab.view) {
                tab.view = root;
                tab.transition = None;
            }
            if tab.transition.as_ref().is_some_and(|t| !exists(&t.target)) {
                tab.transition = None;
            }
            let gone = match tab.selection {
                Some(Selection::Node(n)) => doc
                    .project
                    .view(tab.view)
                    .is_some_and(|v| v.node(n).is_none()),
                Some(Selection::Stub(c)) => doc.project.component(c).is_none(),
                None => false,
            };
            if gone {
                tab.selection = None;
            }
            views.insert(tab.view);
        }
        self.automatic(|p| {
            for view in views {
                p.ensure_stub_layout(view);
            }
        });
        let doc = self.docs.iter().find(|d| d.id == id).expect("open project");
        for tab in self.panes.iter_mut().flat_map(|p| &mut p.tabs) {
            let Some(view) = doc.project.view(tab.view).filter(|_| tab.doc == id) else {
                continue;
            };
            let mut edges = doc.project.derived_edges(tab.view);
            edges.retain(|e| !view.hidden_edges.contains(&(e.from, e.to)));
            if edges != tab.edges_cache {
                tab.popover_edge = None;
                tab.edges_cache = edges;
            }
        }
    }

    // ---- Tabs ----------------------------------------------------------

    /// Finish the drill-down animation at once, before its tab goes out of sight.
    fn settle(&mut self) {
        self.drag = None;
        if let Some(t) = self.tab_mut().transition.take() {
            if !t.switched {
                self.set_cam(t.from_cam);
                self.switch_now(t.target, t.select_after);
            }
        }
    }

    pub fn activate_tab(&mut self, pane: usize, index: usize) {
        self.settle();
        self.focus_pane(pane);
        self.settle();
        let pane = &mut self.panes[self.pane];
        pane.active = index.min(pane.tabs.len() - 1);
        pane.scroll.scroll_to_item(pane.active);
        let id = self.tab().doc;
        self.doc_mut(id).tree_open = true;
    }

    /// Open a tab in the current pane, next to the active one.
    pub fn new_tab(&mut self, doc: DocId, view: ViewId) {
        if !self.panes[self.pane].tabs.is_empty() {
            self.settle();
        }
        let pane = &mut self.panes[self.pane];
        let index = (pane.active + 1).min(pane.tabs.len());
        pane.tabs.insert(
            index,
            Tab {
                doc,
                view,
                back: vec![],
                forward: vec![],
                selection: None,
                hover: Hit::Empty,
                popover_edge: None,
                transition: None,
                edges_cache: vec![],
                cams: HashMap::new(),
                fit: false,
            },
        );
        pane.active = index;
        pane.scroll.scroll_to_item(index);
        self.doc_mut(doc).tree_open = true;
        self.switch_now(view, None);
    }

    /// Go to a project's tab in the current pane, opening one if there is none.
    pub fn show_doc(&mut self, id: DocId) {
        let pane = &self.panes[self.pane];
        let here = pane.tabs.get(pane.active).is_some_and(|t| t.doc == id);
        if here {
            self.doc_mut(id).tree_open = true;
        } else if let Some(i) = pane.tabs.iter().position(|t| t.doc == id) {
            self.activate_tab(self.pane, i);
        } else {
            let root = self.doc(id).project.root_view();
            self.new_tab(id, root);
        }
    }

    /// Close a tab. Its project stays open. Returns false for the window's last tab, which stays.
    pub fn close_tab(&mut self, pane: usize, index: usize) -> bool {
        if self.panes[pane].tabs.len() == 1 {
            if self.panes.len() == 1 {
                return false;
            }
            self.settle();
            self.panes.remove(pane);
            self.leave_split();
            return true;
        }
        if index == self.panes[pane].active {
            self.on_pane(pane, |this| this.settle());
        }
        let p = &mut self.panes[pane];
        p.tabs.remove(index);
        if index < p.active || p.active == p.tabs.len() {
            p.active -= 1;
        }
        true
    }

    pub fn toggle_split(&mut self) {
        self.settle();
        if self.panes.len() == 1 {
            let (doc, view) = (self.tab().doc, self.tab().view);
            self.panes.push(Pane::default());
            self.pane = 1;
            self.new_tab(doc, view);
            self.resized();
            // Two diagrams need the room; the panel comes back with the single view.
            self.reopen_right = std::mem::take(&mut self.right.open);
            self.status = "Click a project on the left to show it on this side".into();
        } else {
            self.status.clear();
            // Nothing is lost: tabs of the right side move to the left one, unless already there.
            let shown = (self.tab().doc, self.tab().view);
            let right = self.panes.pop().expect("second pane");
            let left = &mut self.panes[0];
            for tab in right.tabs {
                if !left
                    .tabs
                    .iter()
                    .any(|t| t.doc == tab.doc && t.view == tab.view)
                {
                    left.tabs.push(tab);
                }
            }
            if let Some(i) = left.tabs.iter().position(|t| (t.doc, t.view) == shown) {
                left.active = i;
            }
            self.leave_split();
        }
    }

    fn leave_split(&mut self) {
        self.pane = 0;
        self.right.open |= std::mem::take(&mut self.reopen_right);
        self.resized();
    }

    /// The panes changed size: forget the old one and fit what is on screen.
    fn resized(&mut self) {
        for pane in &mut self.panes {
            pane.bounds.set(None);
            let active = pane.active;
            pane.tabs[active].fit = true;
        }
    }

    // ---- Opening -------------------------------------------------------

    pub fn add_doc(&mut self, project: Project, file: Option<PathBuf>) -> DocId {
        let id = self.next_doc;
        self.next_doc += 1;
        // The first color no open project has; they repeat once all are taken.
        let color = (0..panels::COLORS.len())
            .find(|c| self.docs.iter().all(|d| d.sample || d.color != *c))
            .unwrap_or(self.docs.len() % panels::COLORS.len());
        self.docs.push(Doc {
            id,
            saved: project.clone(),
            project,
            file,
            color,
            sample: false,
            tree_open: false,
            expanded: HashSet::new(),
        });
        id
    }

    /// Add projects to this window and show the last one. A file that cannot be read changes
    /// nothing, so a later save can never overwrite it.
    pub fn open_projects(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let me = window.window_handle().window_id().as_u64();
        let (mut opened, mut failed) = (0, None);
        for path in paths {
            let path = canonical(&path);
            if let Some(id) = self.doc_at(&path) {
                self.show_doc(id);
                self.status = format!("{} is already open", self.doc(id).project.name);
                continue;
            }
            // Two windows editing one file would overwrite each other.
            if let Some(other) = cx.global::<Session>().window_with(&path, me) {
                self.status = format!("{} is open in another window", path.display());
                cx.defer(move |cx| {
                    let _ = other.update(cx, |this, window, cx| {
                        if let Some(id) = this.doc_at(&path) {
                            this.show_doc(id);
                        }
                        window.activate_window();
                        cx.notify();
                    });
                });
                continue;
            }
            match read_project(&path) {
                Ok(project) => {
                    self.missing.retain(|p| *p != path);
                    cx.global_mut::<Session>().add_recent(&path);
                    let id = self.add_doc(project, Some(path.clone()));
                    self.show_doc(id);
                    self.drop_untouched_sample();
                    self.status = format!("Opened {}", path.display());
                    opened += 1;
                }
                Err(e) => failed = Some(format!("Could not open {}: {e}", path.display())),
            }
        }
        if opened > 1 {
            self.status = format!("Opened {opened} projects");
        }
        if let Some(failed) = failed {
            self.status = failed;
        }
        cx.notify();
    }

    pub fn doc_at(&self, path: &Path) -> Option<DocId> {
        self.docs
            .iter()
            .find(|d| d.file.as_deref() == Some(path))
            .map(|d| d.id)
    }

    fn drop_untouched_sample(&mut self) {
        let sample = self
            .docs
            .iter()
            .find(|d| d.sample && d.file.is_none() && !d.dirty());
        if let Some(id) = sample.map(|d| d.id) {
            if self.docs.len() > 1 {
                self.remove_doc(id);
            }
        }
    }

    /// Open whatever was picked, dropped or sent by Finder: projects, folders or a workspace.
    pub fn open_paths(
        &mut self,
        paths: Vec<PathBuf>,
        new_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if new_window {
            cx.defer(move |cx| {
                if let Some(handle) = open_window(cx) {
                    let _ = handle.update(cx, |this, window, cx| {
                        this.open_paths(paths, false, window, cx)
                    });
                }
            });
            return;
        }
        if let Some(file) = paths.iter().find(|p| is_workspace(p)) {
            return self.open_workspace(canonical(file), window, cx);
        }
        if !paths.iter().any(|p| p.is_dir()) {
            return self.open_projects(paths, window, cx);
        }
        self.status = "Looking for archui projects…".into();
        cx.notify();
        let search = cx.background_spawn(async move {
            let mut found = vec![];
            for path in paths {
                if path.is_dir() {
                    found.extend(find_projects(&path));
                } else {
                    found.push(path);
                }
            }
            found
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = search.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if found.is_empty() {
                    this.status = "No archui project in that folder".into();
                    cx.notify();
                } else {
                    this.open_projects(found, window, cx);
                }
            });
        })
        .detach();
    }

    /// Ask for files or folders, then open them.
    pub fn pick(
        &mut self,
        folders: bool,
        new_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: !folders,
            directories: folders,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.open_paths(paths, new_window, window, cx)
                });
            }
        })
        .detach();
    }

    /// Ask where a file goes, starting beside the current project.
    fn ask_new_path(
        &self,
        name: &str,
        cx: &mut Context<Self>,
    ) -> impl std::future::Future<Output = Option<PathBuf>> + 'static {
        let beside = self.doc(self.tab().doc).file.as_ref();
        let dir = beside
            .and_then(|f| f.parent().map(Path::to_path_buf))
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_default();
        let answer = cx.prompt_for_new_path(&dir, Some(name));
        async move { answer.await.ok()?.ok()? }
    }

    /// An empty project gets its file first, which also names it.
    pub fn new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.ask_new_path("new-project.json", cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = path.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                this.create_project(canonical(&path), window, cx)
            });
        })
        .detach();
    }

    pub fn create_project(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let me = window.window_handle().window_id().as_u64();
        let taken =
            self.doc_at(&path).is_some() || cx.global::<Session>().window_with(&path, me).is_some();
        if taken {
            self.status = format!("{} is an open project. Pick another name", path.display());
            return cx.notify();
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        match std::fs::write(&path, Project::new(name).to_json()) {
            Ok(()) => self.open_projects(vec![path], window, cx),
            Err(e) => {
                self.status = format!("Could not create {}: {e}", path.display());
                cx.notify();
            }
        }
    }

    // ---- Saving and closing --------------------------------------------

    fn write_to(&mut self, id: DocId, path: PathBuf, cx: &mut Context<Self>) -> bool {
        cx.notify();
        if self.doc_at(&path).is_some_and(|other| other != id) {
            self.status = format!("{} is another open project", path.display());
            return false;
        }
        let doc = self.doc_mut(id);
        match std::fs::write(&path, doc.project.to_json()) {
            Ok(()) => {
                doc.saved = doc.project.clone();
                doc.file = Some(path.clone());
                doc.sample = false;
                self.status = format!("Saved {}", path.display());
                cx.global_mut::<Session>().add_recent(&path);
                true
            }
            Err(e) => {
                self.status = format!("Save failed: {e}");
                false
            }
        }
    }

    /// Save one project, asking where if it has no file yet. Resolves to whether it was saved.
    pub fn save(&mut self, id: DocId, cx: &mut Context<Self>) -> Task<bool> {
        if let Some(file) = self.doc(id).file.clone() {
            return Task::ready(self.write_to(id, file, cx));
        }
        let path = self.ask_new_path("archui-project.json", cx);
        cx.spawn(async move |this, cx| {
            let Some(path) = path.await else { return false };
            this.update(cx, |this, cx| {
                this.docs.iter().any(|d| d.id == id) && this.write_to(id, canonical(&path), cx)
            })
            .unwrap_or(false)
        })
    }

    pub fn save_all(&mut self, cx: &mut Context<Self>) {
        let dirty: Vec<DocId> = self
            .docs
            .iter()
            .filter(|d| d.dirty())
            .map(|d| d.id)
            .collect();
        cx.spawn(async move |this, cx| {
            let mut saved = 0;
            for id in dirty {
                let Ok(task) = this.update(cx, |this, cx| this.save(id, cx)) else {
                    return;
                };
                if !task.await {
                    return;
                }
                saved += 1;
            }
            let _ = this.update(cx, |this, cx| {
                this.status = format!("Saved {saved} project{}", if saved == 1 { "" } else { "s" });
                cx.notify();
            });
        })
        .detach();
    }

    /// Ask about every one of these projects that has unsaved edits. Resolves to whether nothing
    /// would be lost by going on.
    pub fn confirm_unsaved(
        &mut self,
        ids: Vec<DocId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if self.asking {
            return Task::ready(false);
        }
        let ids: Vec<DocId> = ids.into_iter().filter(|id| self.doc(*id).dirty()).collect();
        if ids.is_empty() {
            return Task::ready(true);
        }
        self.asking = true;
        cx.spawn_in(window, async move |this, cx| {
            let mut go = true;
            for id in ids {
                let answer = this.update_in(cx, |this, window, cx| {
                    this.show_doc(id);
                    cx.notify();
                    window.prompt(
                        PromptLevel::Warning,
                        &format!("Save your changes to {}?", this.doc(id).project.name),
                        Some("They will be lost if you don't."),
                        &["Save", "Don't Save", "Cancel"],
                        cx,
                    )
                });
                let Ok(answer) = answer else { return false };
                go = match answer.await {
                    Ok(0) => match this.update(cx, |this, cx| this.save(id, cx)) {
                        Ok(saved) => saved.await,
                        Err(_) => false,
                    },
                    Ok(1) => true,
                    _ => false,
                };
                if !go {
                    break;
                }
            }
            let _ = this.update(cx, |this, _| this.asking = false);
            go
        })
    }

    pub fn confirm_all(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let ids = self.docs.iter().map(|d| d.id).collect();
        self.confirm_unsaved(ids, window, cx)
    }

    /// Take a project out of the window, offering to save it first. Its file stays.
    pub fn close_doc(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        let ok = self.confirm_unsaved(vec![id], window, cx);
        cx.spawn(async move |this, cx| {
            if ok.await {
                let _ = this.update(cx, |this, cx| {
                    this.remove_doc(id);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn remove_doc(&mut self, id: DocId) {
        if !self.docs.iter().any(|d| d.id == id) {
            return;
        }
        self.settle();
        self.status = format!("Closed {}", self.doc(id).project.name);
        if self.docs.len() == 1 {
            self.add_doc(Project::new("Untitled"), None);
        }
        self.docs.retain(|d| d.id != id);
        for pane in &mut self.panes {
            let before = pane.tabs[..pane.active]
                .iter()
                .filter(|t| t.doc == id)
                .count();
            pane.tabs.retain(|t| t.doc != id);
            pane.active = (pane.active - before).min(pane.tabs.len().saturating_sub(1));
        }
        if self.panes.len() == 2 && self.panes.iter().any(|p| p.tabs.is_empty()) {
            self.panes.retain(|p| !p.tabs.is_empty());
            if self.panes.is_empty() {
                self.panes.push(Pane::default());
            } else {
                self.leave_split();
            }
        }
        if self.panes[0].tabs.is_empty() {
            self.pane = 0;
            self.right.open |= std::mem::take(&mut self.reopen_right);
            let next = self.docs[0].id;
            self.show_doc(next);
        }
        let current = self.tab().doc;
        self.doc_mut(current).tree_open = true;
    }

    // ---- Workspaces ----------------------------------------------------

    /// What to remember about this window. Projects without a file cannot be reopened, so they
    /// are left out.
    pub fn state(&self) -> Workspace {
        let files: Vec<&Doc> = self.docs.iter().filter(|d| d.file.is_some()).collect();
        let mut panes: Vec<PaneState> = vec![];
        let mut focused = 0;
        for (i, pane) in self.panes.iter().enumerate() {
            let mut out = PaneState::default();
            for (j, tab) in pane.tabs.iter().enumerate() {
                let Some(project) = files.iter().position(|d| d.id == tab.doc) else {
                    continue;
                };
                if j == pane.active {
                    out.active = out.tabs.len();
                }
                let view = tab.transition.as_ref().map_or(tab.view, |t| t.target);
                out.tabs.push(TabState {
                    project,
                    inside: files[project].project.view(view).and_then(|v| v.owner),
                });
            }
            if !out.tabs.is_empty() {
                if i == self.pane {
                    focused = panes.len();
                }
                panes.push(out);
            }
        }
        let missing = self.missing.iter().cloned();
        Workspace {
            projects: files
                .iter()
                .filter_map(|d| d.file.clone())
                .chain(missing)
                .collect(),
            panes,
            focused,
        }
    }

    /// Replace everything in this window. Callers ask about unsaved edits first.
    pub fn restore(&mut self, state: Workspace, file: Option<PathBuf>, cx: &mut Context<Self>) {
        self.docs.clear();
        self.missing.clear();
        self.panes = vec![Pane::default()];
        self.pane = 0;
        self.drag = None;
        self.right.open |= std::mem::take(&mut self.reopen_right);
        self.workspace_file = file;
        let mut ids: Vec<Option<DocId>> = vec![];
        for path in &state.projects {
            let path = canonical(path);
            ids.push(match read_project(&path) {
                Ok(_) if self.doc_at(&path).is_some() => self.doc_at(&path),
                Ok(project) => Some(self.add_doc(project, Some(path))),
                Err(_) => {
                    self.missing.push(path);
                    None
                }
            });
        }
        if self.docs.is_empty() {
            self.add_doc(Project::new("Untitled"), None);
        }
        let mut panes = 0;
        for saved in state.panes.iter().take(2) {
            let mut active = 0;
            let mut tabs = 0;
            for (i, tab) in saved.tabs.iter().enumerate() {
                let Some(id) = ids.get(tab.project).copied().flatten() else {
                    continue;
                };
                if tabs == 0 {
                    if panes == self.panes.len() {
                        self.panes.push(Pane::default());
                    }
                    self.pane = panes;
                }
                // The component may have been deleted since, in another program or by git.
                let project = &self.doc(id).project;
                let inside = tab.inside.filter(|c| project.component(*c).is_some());
                let root = project.root_view();
                self.new_tab(id, root);
                if inside.is_some() {
                    let view = self.automatic(|p| p.view_for(inside));
                    self.switch_now(view, None);
                }
                if i == saved.active {
                    active = tabs;
                }
                tabs += 1;
            }
            if tabs > 0 {
                self.panes[panes].active = active;
                self.panes[panes].scroll.scroll_to_item(active);
                panes += 1;
            }
        }
        if panes == 0 {
            let first = self.docs[0].id;
            self.show_doc(first);
        }
        self.focus_pane(state.focused);
        if self.panes.len() == 2 {
            self.reopen_right = std::mem::take(&mut self.right.open);
            self.resized();
        }
        for doc in &mut self.docs {
            doc.tree_open = false;
        }
        let current = self.tab().doc;
        self.doc_mut(current).tree_open = true;
        self.status = match (self.docs.len(), self.missing.len()) {
            (n, 0) => format!("{n} project{} open", if n == 1 { "" } else { "s" }),
            (_, 1) => "1 project file was not found. Click it to try again".into(),
            (_, n) => format!("{n} project files were not found. Click one to try again"),
        };
        cx.notify();
    }

    pub fn open_workspace(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let read = std::fs::read_to_string(&file)
            .map_err(|e| e.to_string())
            .and_then(|s| {
                let dir = file.parent().unwrap_or(Path::new("/"));
                Workspace::from_json(&s, dir).map_err(|e| e.to_string())
            });
        let state = match read {
            Ok(state) => state,
            Err(e) => {
                self.status = format!("Could not open {}: {e}", file.display());
                return cx.notify();
            }
        };
        let me = window.window_handle().window_id().as_u64();
        let session = cx.global::<Session>();
        let elsewhere = state
            .projects
            .iter()
            .any(|p| session.window_with(&canonical(p), me).is_some());
        if elsewhere {
            self.status =
                "A project of that workspace is open in another window. Close it there first"
                    .into();
            return cx.notify();
        }
        let ok = self.confirm_all(window, cx);
        cx.spawn(async move |this, cx| {
            if ok.await {
                let _ = this.update(cx, |this, cx| this.restore(state, Some(file), cx));
            }
        })
        .detach();
    }

    pub fn save_workspace_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = format!("{}.{}", self.workspace_name(), workspace::EXTENSION);
        let path = self.ask_new_path(&name, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(mut path) = path.await else { return };
            if !is_workspace(&path) {
                path.as_mut_os_string()
                    .push(format!(".{}", workspace::EXTENSION));
            }
            let _ = this.update(cx, |this, cx| {
                let path = canonical(&path);
                if this.write_workspace(&path) {
                    this.status = match this.docs.iter().find(|d| d.file.is_none()) {
                        Some(d) => format!(
                            "Workspace saved without {}, which has no file yet",
                            d.project.name
                        ),
                        None => format!("Workspace saved as {}", path.display()),
                    };
                    this.workspace_file = Some(path);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn write_workspace(&mut self, file: &Path) -> bool {
        let dir = file.parent().unwrap_or(Path::new("/"));
        let result = session::write_whole(file, &self.state().to_json(dir));
        if let Err(e) = &result {
            self.status = format!("Could not save the workspace: {e}");
        }
        result.is_ok()
    }

    pub fn workspace_name(&self) -> String {
        self.workspace_file
            .as_ref()
            .and_then(|f| f.file_stem())
            .map_or("Workspace".into(), |s| s.to_string_lossy().into_owned())
    }

    /// Keep the session, and the named workspace if there is one, in step with the window.
    pub fn remember(&mut self, window: &Window, cx: &mut Context<Self>) {
        let state = self.state();
        let id = window.window_handle().window_id().as_u64();
        let known = cx.global::<Session>().windows.get(&id);
        let same_file = known.is_some_and(|(_, _, f)| *f == self.workspace_file);
        if same_file && state == self.remembered {
            return;
        }
        if let Some(file) = self
            .workspace_file
            .clone()
            .filter(|_| state != self.remembered)
        {
            self.write_workspace(&file);
        }
        self.remembered = state.clone();
        if let Some(handle) = window.window_handle().downcast::<ArchUi>() {
            let session = cx.global_mut::<Session>();
            session
                .windows
                .insert(id, (handle, state, self.workspace_file.clone()));
            session.save();
        }
    }

    // ---- Actions -------------------------------------------------------

    pub fn act_open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(false, false, window, cx);
    }

    pub fn act_add_folder(&mut self, _: &AddFolder, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(true, false, window, cx);
    }

    pub fn act_new_project(&mut self, _: &NewProject, window: &mut Window, cx: &mut Context<Self>) {
        self.new_project(window, cx);
    }

    /// A workspace is a file like any other to the picker; `open_paths` tells them apart.
    pub fn act_open_workspace(
        &mut self,
        _: &OpenWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick(false, false, window, cx);
    }

    pub fn act_save_workspace(
        &mut self,
        _: &SaveWorkspaceAs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_workspace_as(window, cx);
    }

    pub fn act_save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        self.save(self.tab().doc, cx).detach();
    }

    pub fn act_save_all(&mut self, _: &SaveAll, _: &mut Window, cx: &mut Context<Self>) {
        self.save_all(cx);
    }

    pub fn act_new_tab(&mut self, _: &NewTab, _: &mut Window, cx: &mut Context<Self>) {
        let (doc, view) = (self.tab().doc, self.tab().view);
        self.new_tab(doc, view);
        cx.notify();
    }

    pub fn act_close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close_tab(self.pane, self.panes[self.pane].active) {
            self.close_window(window, cx);
        }
        cx.notify();
    }

    pub fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ok = self.confirm_all(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if ok.await {
                let _ = this.update_in(cx, |_, window, cx| {
                    // The last window is what the next start brings back.
                    if cx.windows().len() > 1 {
                        let id = window.window_handle().window_id().as_u64();
                        let session = cx.global_mut::<Session>();
                        session.windows.remove(&id);
                        session.save();
                    }
                    window.remove_window();
                });
            }
        })
        .detach();
    }

    fn step_tab(&mut self, step: isize, cx: &mut Context<Self>) {
        let pane = &self.panes[self.pane];
        let next = (pane.active as isize + step).rem_euclid(pane.tabs.len() as isize);
        self.activate_tab(self.pane, next as usize);
        cx.notify();
    }

    pub fn act_next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        self.step_tab(1, cx);
    }

    pub fn act_previous_tab(&mut self, _: &PreviousTab, _: &mut Window, cx: &mut Context<Self>) {
        self.step_tab(-1, cx);
    }

    pub fn act_split(&mut self, _: &ToggleSplit, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_split();
        cx.notify();
    }

    pub fn act_search(&mut self, _: &Search, window: &mut Window, cx: &mut Context<Self>) {
        self.open_overlay(Overlay::Search(search::Search::default()), window, cx);
    }

    pub fn open_overlay(&mut self, o: Overlay, window: &mut Window, cx: &mut Context<Self>) {
        self.settle();
        self.overlay = Some(o);
        window.focus(&self.overlay_focus);
        cx.notify();
    }

    pub fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = None;
        window.focus(&self.focus);
        cx.notify();
    }
}
