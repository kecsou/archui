//! Drives the real window (without a screen): keys, clicks and native questions included.

use super::*;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::path::Path;

/// A folder of its own for each test, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("archui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(workspace::canonical(&dir))
    }

    /// A project with `Api` (holding `Payment service`) and `Database`.
    fn project(&self, name: &str) -> PathBuf {
        let mut p = Project::new(name);
        let rect = Rect::new(0.0, 0.0, 220.0, 100.0);
        let (api, _) = p.add_component(None, "Api", rect).unwrap();
        p.add_component(None, "Database", rect).unwrap();
        p.add_component(Some(api), "Payment service", rect).unwrap();
        let path = self.0.join(format!("{name}.json"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, p.to_json()).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Win<'a> = (gpui::Entity<ArchUi>, &'a mut VisualTestContext);

fn setup(cx: &mut TestAppContext, session: Option<PathBuf>) {
    cx.update(|cx| {
        cx.bind_keys(key_bindings());
        let (session, _) = session::Session::load(session);
        cx.set_global(session);
        cx.on_action(|_: &Quit, cx| quit(cx));
    });
}

fn window(cx: &mut TestAppContext) -> Win<'static> {
    let handle = cx.update(|cx| open_window(cx).unwrap());
    let entity = cx.update(|cx| handle.update(cx, |_, _, cx| cx.entity()).unwrap());
    let cx = VisualTestContext::from_window(handle.into(), cx).into_mut();
    cx.run_until_parked();
    (entity, cx)
}

fn open(w: &mut Win, paths: Vec<PathBuf>) {
    w.0.update_in(w.1, |this, window, cx| {
        this.open_paths(paths, false, window, cx)
    });
    w.1.run_until_parked();
}

fn names(this: &ArchUi) -> Vec<String> {
    this.docs.iter().map(|d| d.project.name.clone()).collect()
}

/// (project, place) of every tab of every pane, and the focused pane.
fn tabs(this: &ArchUi) -> (Vec<Vec<(String, String)>>, usize) {
    let title = |t: &workspace::Tab| {
        let p = &this.doc(t.doc).project;
        let owner = p.view(t.view).unwrap().owner;
        let place = owner.map_or("Overview", |o| p.name(o));
        (p.name.clone(), place.to_string())
    };
    let panes = this.panes.iter();
    let panes = panes.map(|p| p.tabs.iter().map(title).collect()).collect();
    (panes, this.pane)
}

fn t(project: &str, place: &str) -> (String, String) {
    (project.into(), place.into())
}

#[gpui::test]
fn projects_open_side_by_side_and_save_separately(cx: &mut TestAppContext) {
    let dir = Folder::new("save");
    let (a, b) = (dir.project("shop"), dir.project("billing"));
    let before = std::fs::read_to_string(&a).unwrap();
    setup(cx, None);
    let mut w = window(cx);
    open(&mut w, vec![a.clone(), b.clone()]);
    // The sample made room, and opening a file twice does not add it twice.
    open(&mut w, vec![a.clone()]);
    w.0.read_with(w.1, |this, _| {
        assert_eq!(names(this), ["shop", "billing"]);
        assert_eq!(this.tab().doc, this.docs[0].id);
    });
    w.0.update(w.1, |this, cx| {
        this.show_doc(this.docs[1].id);
        cx.notify();
    });
    w.1.simulate_keystrokes("n");
    w.0.read_with(w.1, |this, _| {
        assert!(!this.docs[0].dirty() && this.docs[1].dirty());
    });
    w.1.simulate_keystrokes("cmd-s");
    w.0.read_with(w.1, |this, _| assert!(!this.docs[1].dirty()));
    assert_eq!(std::fs::read_to_string(&a).unwrap(), before);
    let saved = Project::from_json(&std::fs::read_to_string(&b).unwrap()).unwrap();
    assert_eq!(saved.components.len(), 4);
}

#[gpui::test]
fn tabs_split_and_merge_without_losing_any(cx: &mut TestAppContext) {
    let dir = Folder::new("tabs");
    let paths = vec![dir.project("shop"), dir.project("billing")];
    setup(cx, None);
    let mut w = window(cx);
    open(&mut w, paths);
    w.1.simulate_keystrokes("cmd-d");
    w.0.update_in(w.1, |this, _, cx| {
        assert_eq!(this.pane, 1);
        let shop = this.docs[0].id;
        let api = search::matches(&this.docs[0].project, "payment")[0];
        this.show_component(shop, Some(api), false, cx);
    });
    let expected = vec![
        vec![t("shop", "Overview"), t("billing", "Overview")],
        vec![t("billing", "Overview"), t("shop", "Api")],
    ];
    w.0.read_with(w.1, |this, _| {
        assert_eq!(tabs(this), (expected, 1));
        assert!(!this.right.open);
        assert!(this.tab().selection.is_some());
    });
    w.1.simulate_keystrokes("cmd-d");
    w.0.read_with(w.1, |this, _| {
        let all = vec![
            t("shop", "Overview"),
            t("billing", "Overview"),
            t("shop", "Api"),
        ];
        assert_eq!(tabs(this), (vec![all], 0));
        assert_eq!(this.panes[0].active, 2);
        assert!(this.right.open);
    });
    w.1.simulate_keystrokes("cmd-w cmd-w");
    w.0.read_with(w.1, |this, _| {
        assert_eq!(tabs(this).0, [[t("shop", "Overview")]]);
        assert_eq!(this.docs.len(), 2);
    });
}

#[gpui::test]
fn deleting_in_one_pane_updates_the_other(cx: &mut TestAppContext) {
    let dir = Folder::new("delete");
    setup(cx, None);
    let mut w = window(cx);
    open(&mut w, vec![dir.project("shop")]);
    w.1.simulate_keystrokes("cmd-d");
    w.0.update_in(w.1, |this, _, cx| {
        let api = search::matches(this.project(), "api")[0];
        let inside = this.project_mut().view_for(Some(api));
        this.go_to(inside, true, None, None, cx);
        this.focus_pane(0);
        this.reveal(api, cx);
    });
    w.1.simulate_keystrokes("cmd-backspace");
    w.0.read_with(w.1, |this, _| {
        assert_eq!(this.project().components.len(), 1);
        let gone = [t("shop", "Overview")];
        assert_eq!(tabs(this).0, [gone.clone(), gone]);
    });
}

#[gpui::test]
fn closing_asks_first_and_cancel_keeps_the_project(cx: &mut TestAppContext) {
    let dir = Folder::new("close");
    let paths = vec![dir.project("shop"), dir.project("billing")];
    setup(cx, None);
    let mut w = window(cx);
    open(&mut w, paths);
    w.1.simulate_keystrokes("n");
    let close = |w: &mut Win, answer: Option<&str>| {
        w.0.update_in(w.1, |this, window, cx| {
            this.close_doc(this.docs.last().unwrap().id, window, cx)
        });
        w.1.run_until_parked();
        assert_eq!(w.1.has_pending_prompt(), answer.is_some());
        if let Some(answer) = answer {
            w.1.simulate_prompt_answer(answer);
            w.1.run_until_parked();
        }
    };
    close(&mut w, Some("Cancel"));
    w.0.read_with(w.1, |this, _| assert_eq!(names(this), ["shop", "billing"]));
    close(&mut w, Some("Don't Save"));
    w.0.read_with(w.1, |this, _| assert_eq!(names(this), ["shop"]));
    // The last one leaves an empty project behind.
    close(&mut w, None);
    w.0.read_with(w.1, |this, _| assert_eq!(names(this), ["Untitled"]));
}

#[gpui::test]
fn search_types_letters_instead_of_running_shortcuts(cx: &mut TestAppContext) {
    let dir = Folder::new("search");
    let paths = vec![dir.project("shop"), dir.project("billing")];
    setup(cx, None);
    let mut w = window(cx);
    open(&mut w, paths);
    w.1.simulate_keystrokes("cmd-p");
    w.0.read_with(w.1, |this, _| assert_eq!(this.found().len(), 2));
    w.1.simulate_input("pyment ne");
    w.0.read_with(w.1, |this, _| {
        assert!(this.found().is_empty());
        assert!(
            this.docs.iter().all(|d| !d.dirty()),
            "n must not add a component"
        );
    });
    w.1.simulate_keystrokes("cmd-backspace");
    w.1.simulate_input("payment");
    w.0.read_with(w.1, |this, _| {
        let found = this.found();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].place, "Api");
    });
    w.1.simulate_keystrokes("up enter");
    w.0.read_with(w.1, |this, _| {
        assert!(this.overlay.is_none());
        assert_eq!(tabs(this).0[0][1], t("billing", "Api"));
        assert_eq!(this.panes[0].active, 1);
    });
    // Shortcuts work again.
    w.1.simulate_keystrokes("n");
    w.0.read_with(w.1, |this, _| assert!(this.docs[1].dirty()));
}

#[gpui::test]
fn folders_are_searched_for_projects(cx: &mut TestAppContext) {
    // The search runs on real files, in the background.
    cx.executor().allow_parking();
    let dir = Folder::new("folder");
    dir.project("one/shop");
    dir.project("two/deep/billing");
    dir.project("node_modules/x/ignored");
    std::fs::write(dir.0.join("package.json"), r#"{"name": "x"}"#).unwrap();
    setup(cx, None);
    let mut w = window(cx);
    open(&mut w, vec![dir.0.clone()]);
    w.0.read_with(w.1, |this, _| {
        assert_eq!(names(this), ["one/shop", "two/deep/billing"])
    });
}

#[gpui::test]
fn the_next_start_brings_everything_back(cx: &mut TestAppContext) {
    let dir = Folder::new("session");
    let (a, b) = (dir.project("shop"), dir.project("billing"));
    let session = dir.0.join("state/session.json");
    setup(cx, Some(session.clone()));
    let mut w = window(cx);
    open(&mut w, vec![a.clone(), b.clone()]);
    w.1.simulate_keystrokes("cmd-d");
    w.0.update_in(w.1, |this, _, cx| {
        let api = search::matches(this.project(), "api")[0];
        this.reveal(api, cx);
    });
    w.1.simulate_keystrokes("enter");
    w.1.run_until_parked();
    let before = w.0.read_with(w.1, |this, _| this.state());
    assert_eq!(before.panes.len(), 2);
    assert!(before.panes[1].tabs[0].inside.is_some());

    std::fs::remove_file(&a).unwrap();
    let (loaded, windows) = session::Session::load(Some(session));
    assert_eq!(loaded.recent, [b, a.clone()]);
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].workspace, before);
    // A file that is gone is remembered, not dropped.
    let state = windows[0].workspace.clone();
    w.0.update_in(w.1, |this, _, cx| this.restore(state, None, cx));
    w.1.run_until_parked();
    w.0.read_with(w.1, |this, _| {
        assert_eq!(names(this), ["billing"]);
        assert_eq!(this.missing, std::slice::from_ref(&a));
        assert!(this.state().projects.contains(&a));
        assert_eq!(
            tabs(this).0,
            [[t("billing", "Overview")], [t("billing", "Api")]]
        );
    });
}

#[gpui::test]
fn a_named_workspace_follows_the_window(cx: &mut TestAppContext) {
    let dir = Folder::new("named");
    let (a, b) = (dir.project("shop"), dir.project("sub/billing"));
    let file = dir.0.join("Commerce.archui-workspace");
    setup(cx, None);
    let mut w = window(cx);
    open(&mut w, vec![a]);
    w.0.update_in(w.1, |this, window, cx| this.save_workspace_as(window, cx));
    let chosen = file.clone();
    w.1.simulate_new_path_selection(move |_: &Path| Some(chosen));
    w.1.run_until_parked();
    open(&mut w, vec![b]);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("\"shop.json\"") && text.contains("\"sub/billing.json\""),
        "{text}"
    );

    let mut other = window(cx);
    open(&mut other, vec![file.clone()]);
    other.0.read_with(other.1, |this, _| {
        assert!(this.status.contains("another window"), "{}", this.status);
    });
    w.0.update_in(w.1, |this, window, cx| this.close_window(window, cx));
    w.1.run_until_parked();
    open(&mut other, vec![file]);
    other.0.read_with(other.1, |this, _| {
        assert_eq!(names(this), ["shop", "sub/billing"]);
        assert_eq!(this.workspace_name(), "Commerce");
    });
}

#[gpui::test]
fn one_file_is_never_open_in_two_windows(cx: &mut TestAppContext) {
    let dir = Folder::new("windows");
    let a = dir.project("shop");
    setup(cx, None);
    let mut first = window(cx);
    open(&mut first, vec![a.clone()]);
    let mut second = window(cx);
    open(&mut second, vec![a]);
    second
        .0
        .read_with(second.1, |this, _| assert!(this.docs[0].sample));
}

#[gpui::test]
fn the_mouse_acts_on_the_pane_under_it(cx: &mut TestAppContext) {
    let dir = Folder::new("mouse");
    setup(cx, None);
    let mut w = window(cx);
    open(&mut w, vec![dir.project("shop")]);
    w.1.simulate_keystrokes("cmd-d");
    // Tests have no animation frames: draw once for the size, once to fit the diagram.
    for _ in 0..2 {
        w.0.update(w.1, |_, cx| cx.notify());
        w.1.run_until_parked();
    }
    // Middle of the "Database" box in the left pane, which does not have the keyboard.
    let at = w.0.update(w.1, |this, _| {
        assert_eq!(this.pane, 1);
        this.on_pane(0, |this| {
            let v = this.project().view(this.tab().view).unwrap();
            let (x, y) = v.nodes[1].rect.center();
            let (cam, b) = (this.cam(), this.panes[0].bounds.get().unwrap());
            gpui::point(
                b.origin.x + px(x * cam.zoom + cam.pan_x),
                b.origin.y + px(y * cam.zoom + cam.pan_y),
            )
        })
    });
    w.1.simulate_click(at, Modifiers::none());
    w.0.read_with(w.1, |this, _| {
        assert_eq!(this.pane, 0);
        assert!(this.panes[0].tabs[0].selection.is_some());
        assert!(this.panes[1].tabs[0].selection.is_none());
        assert!(this.drag.is_none());
    });
}

#[test]
fn search_ignores_accents_and_word_order() {
    let mut p = Project::new("x");
    let r = Rect::new(0.0, 0.0, 1.0, 1.0);
    for name in ["Passerelle réseau", "Réseau privé", "Base"] {
        p.add_component(None, name, r).unwrap();
    }
    let found = |q| -> Vec<_> {
        let ids = search::matches(&p, q);
        ids.into_iter().map(|c| p.name(c).to_string()).collect()
    };
    assert_eq!(found("reseau"), ["Réseau privé", "Passerelle réseau"]);
    assert_eq!(found("RÉS pass"), ["Passerelle réseau"]);
}

#[test]
fn zoom_keeps_the_point_under_the_cursor() {
    let cam = Camera {
        zoom: 0.8,
        pan_x: 30.0,
        pan_y: -12.0,
    };
    let world = |c: Camera| ((400.0 - c.pan_x) / c.zoom, (250.0 - c.pan_y) / c.zoom);
    for factor in [0.9, 1.2, 100.0, -3.0] {
        let z = zoom_cam(cam, 400.0, 250.0, factor);
        let (a, b) = (world(cam), world(z));
        assert!((a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01);
        assert!((0.15..=6.0).contains(&z.zoom));
    }
}
