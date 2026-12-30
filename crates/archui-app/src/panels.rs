//! Everything around the canvas: top bar, project list, tabs, inspector, menus and search box.

use crate::{
    workspace::{Doc, DocId, Overlay},
    *,
};
use gpui::{AnyElement, ClickEvent, ExternalPaths, FontWeight};
use std::path::Path;

/// Project badges. Dark enough for white text; the letter tells projects apart without color.
pub const COLORS: [u32; 8] = [
    0x0f766e, 0x7c3aed, 0xb45309, 0xbe185d, 0x1d4ed8, 0x4d7c0f, 0xb91c1c, 0x475569,
];
const BORDER: u32 = 0xe2e2de;
const HOVER: u32 = 0xf1f1ee;
const CURRENT: u32 = 0xe8efff;
const CURRENT_INK: u32 = 0x1d4ed8;
const TOP_BAR_H: f32 = 52.0;

/// `truncate()` measures its text once without a width in GPUI 0.2.2 and then cuts it with no "…".
trait OneLine: Styled {
    fn one_line(self) -> Self {
        self.overflow_hidden().text_ellipsis().line_clamp(1)
    }
}
impl OneLine for gpui::Div {}
impl OneLine for gpui::Stateful<gpui::Div> {}

/// Path with the home folder as `~`.
fn short(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home.and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

fn badge(doc: &Doc) -> impl IntoElement {
    let letter = doc.project.name.chars().find(|c| c.is_alphanumeric());
    div()
        .flex_none()
        .size(px(18.))
        .rounded(px(5.))
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(COLORS[doc.color]))
        .text_color(rgb(0xffffff))
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .child(letter.unwrap_or('?').to_uppercase().to_string())
}

/// Small clickable text or symbol that does not pass the click on to what is under it.
fn small_button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .cursor_pointer()
        .text_color(rgb(MUTED))
        .hover(|s| s.bg(rgb(0xe2e2de)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |ev, w, cx| {
            cx.stop_propagation();
            on(ev, w, cx)
        })
        .child(label)
}

impl ArchUi {
    /// Name to show for a project; two with the same name also get their file name.
    fn doc_label(&self, doc: &Doc) -> String {
        let name = &doc.project.name;
        let twins = self.docs.iter().filter(|d| d.project.name == *name).count();
        match doc.file.as_ref().filter(|_| twins > 1) {
            Some(file) => {
                let mut parts: Vec<_> = file.components().rev().take(2).collect();
                parts.reverse();
                format!("{name} ({})", parts.iter().collect::<PathBuf>().display())
            }
            None => name.clone(),
        }
    }

    fn top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let seg = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .px_3p5()
                .py_1p5()
                .rounded_md()
                .text_sm()
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(rgb(0xffffff))
                        .shadow_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK))
                })
                .when(!active, |d| d.text_color(rgb(MUTED)))
                .child(label)
        };
        let field = |id: &'static str| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_2()
                .px_2p5()
                .py_1p5()
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(HOVER)))
        };
        div()
            .h(px(TOP_BAR_H))
            .flex_none()
            .px_4()
            .flex()
            .items_center()
            .gap_4()
            .bg(rgb(0xffffff))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        img(ImageSource::Resource(Resource::Embedded("icon.svg".into())))
                            .size(px(28.)),
                    )
                    .child(div().text_xl().child(nav_button(
                        "toggle-left",
                        "◧",
                        true,
                        cx.listener(|this, _, w, cx| this.act_toggle_left(&ToggleLeftPanel, w, cx)),
                    )))
                    .child(
                        field("workspace")
                            .min_w_0()
                            .child(div().one_line().child(self.workspace_name()))
                            .child(div().text_color(rgb(MUTED)).child("▾"))
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.open_overlay(Overlay::WorkspaceMenu, w, cx)
                            })),
                    )
                    .child(
                        field("search")
                            .flex_none()
                            .w(px(220.))
                            .justify_between()
                            .bg(rgb(0xf7f7f5))
                            .text_color(rgb(MUTED))
                            .child("Search all projects")
                            .child("⌘P")
                            .on_click(
                                cx.listener(|this, _, w, cx| this.act_search(&Search, w, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .p(px(3.))
                    .gap(px(2.))
                    .bg(rgb(0xeeeeeb))
                    .rounded_lg()
                    .child(
                        seg("mode-edit", "Edit", self.mode == Mode::Edit)
                            .on_click(cx.listener(|this, _, _, cx| this.set_mode(Mode::Edit, cx))),
                    )
                    .child(
                        seg("mode-explore", "Explore", self.mode == Mode::Explore).on_click(
                            cx.listener(|this, _, _, cx| this.set_mode(Mode::Explore, cx)),
                        ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(div().one_line().child(match self.mode {
                        Mode::Edit => "N component · S shape · Alt-drag connects",
                        Mode::Explore => "Click a component to enter it",
                    }))
                    .child(div().text_xl().child(nav_button(
                        "toggle-right",
                        "◨",
                        true,
                        cx.listener(|this, _, w, cx| {
                            this.act_toggle_right(&ToggleRightPanel, w, cx)
                        }),
                    ))),
            )
    }

    // ---- Project list --------------------------------------------------

    fn explorer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut col = div()
            .id("explorer")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .pb_3()
            .flex()
            .flex_col()
            .gap(px(2.));
        for doc in &self.docs {
            col = col.child(self.project_row(doc, cx));
            if doc.tree_open {
                col = col.children(self.tree_rows(doc, cx));
            }
        }
        for (i, path) in self.missing.iter().enumerate() {
            let (retry, forget) = (path.clone(), path.clone());
            col = col.child(
                div()
                    .id(("missing", i))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl(px(26.))
                    .pr_2()
                    .py_1p5()
                    .rounded_md()
                    .text_color(rgb(MUTED))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(HOVER)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().one_line().child(short(path)))
                            .child(div().text_xs().child("Not found · click to retry")),
                    )
                    .child(small_button(
                        ("forget", i),
                        "×",
                        cx.listener(move |this, _, _, cx| {
                            this.missing.retain(|p| *p != forget);
                            cx.notify();
                        }),
                    ))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.open_projects(vec![retry.clone()], w, cx)
                    })),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xffffff))
            .border_r_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl_4()
                    .pr_3()
                    .py_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTED))
                            .child("Projects"),
                    )
                    .child(div().text_lg().child(nav_button(
                        "add-project",
                        "+",
                        true,
                        cx.listener(|this, _, w, cx| this.open_overlay(Overlay::AddMenu, w, cx)),
                    ))),
            )
            .child(col)
            .drag_over::<ExternalPaths>(|s, _, _, _| s.bg(rgb(CURRENT)))
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, w, cx| {
                this.open_paths(dropped.paths().to_vec(), false, w, cx)
            }))
    }

    fn project_row(&self, doc: &Doc, cx: &mut Context<Self>) -> impl IntoElement {
        let id = doc.id;
        let active = self.tab().doc == id;
        let current = active && self.owner().is_none();
        let group = SharedString::from(format!("project-{id}"));
        div()
            .id(("project", id as usize))
            .group(group.clone())
            .flex_none()
            .flex()
            .items_center()
            .gap_1p5()
            .pl_1()
            .pr_1()
            .py_1p5()
            .rounded_md()
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .map(|d| match (current, active) {
                (true, _) => d.bg(rgb(CURRENT)).text_color(rgb(CURRENT_INK)),
                (_, true) => d.bg(rgb(HOVER)),
                _ => d.hover(|s| s.bg(rgb(HOVER))),
            })
            .child(small_button(
                ("fold", id as usize),
                if doc.tree_open { "▾" } else { "▸" },
                cx.listener(move |this, _, _, cx| {
                    let doc = this.doc_mut(id);
                    doc.tree_open = !doc.tree_open;
                    cx.notify();
                }),
            ))
            .child(badge(doc))
            .child(div().flex_1().w_0().one_line().child(self.doc_label(doc)))
            .when(doc.dirty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(rgb(MUTED))
                        .child("● unsaved"),
                )
            })
            .child(
                small_button(
                    ("close-project", id as usize),
                    "×",
                    cx.listener(move |this, _, w, cx| this.close_doc(id, w, cx)),
                )
                .invisible()
                .group_hover(group, |s| s.visible()),
            )
            // The first click goes to the project, the next one to its overview.
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                let was_here = this.tab().doc == id;
                if ev.modifiers().secondary() {
                    return this.show_component(id, None, true, cx);
                }
                this.show_doc(id);
                if was_here {
                    let root = this.project().root_view();
                    this.go_to(root, true, None, None, cx);
                }
                cx.notify();
            }))
    }

    fn tree_rows(&self, doc: &Doc, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let id = doc.id;
        let current = self.owner().filter(|_| self.tab().doc == id);
        let mut rows = vec![];
        let mut stack: Vec<(ComponentId, usize)> = vec![];
        let push = |stack: &mut Vec<_>, parent, depth| {
            let kids = doc.project.children(parent);
            stack.extend(kids.into_iter().rev().map(|c| (c, depth)));
        };
        push(&mut stack, None, 0);
        while let Some((c, depth)) = stack.pop() {
            let open = doc.expanded.contains(&c);
            let has_kids = doc.project.components.values().any(|x| x.parent == Some(c));
            // Ids are only unique inside one project.
            let key = |what| SharedString::from(format!("{what}-{id}-{}", c.0));
            let fold = has_kids.then(|| {
                small_button(
                    key("fold"),
                    if open { "▾" } else { "▸" },
                    cx.listener(move |this, _, _, cx| {
                        let expanded = &mut this.doc_mut(id).expanded;
                        if !expanded.remove(&c) {
                            expanded.insert(c);
                        }
                        cx.notify();
                    }),
                )
            });
            rows.push(
                div()
                    .id(key("tree"))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl(px(20.0 + depth as f32 * 16.0))
                    .pr_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .map(|d| match current == Some(c) {
                        true => d
                            .bg(rgb(CURRENT))
                            .text_color(rgb(CURRENT_INK))
                            .font_weight(FontWeight::SEMIBOLD),
                        false => d.hover(|s| s.bg(rgb(HOVER))),
                    })
                    .child(match fold {
                        Some(b) => b.into_any_element(),
                        None => div().flex_none().w(px(20.)).into_any_element(),
                    })
                    .child(
                        div()
                            .min_w_0()
                            .one_line()
                            .child(doc.project.name(c).to_string()),
                    )
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        this.show_component(id, Some(c), ev.modifiers().secondary(), cx)
                    }))
                    .into_any_element(),
            );
            if open {
                push(&mut stack, Some(c), depth + 1);
            }
        }
        rows
    }

    // ---- Tabs and canvas -----------------------------------------------

    fn tab_strip(&self, pane: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.panes[pane];
        let only = self.panes.len() == 1 && p.tabs.len() == 1;
        let mut strip = div()
            .id(("tabs", pane))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .overflow_x_scroll()
            .track_scroll(&p.scroll);
        for (i, tab) in p.tabs.iter().enumerate() {
            let doc = self.doc(tab.doc);
            let active = i == p.active;
            let owner = doc.project.view(tab.view).and_then(|v| v.owner);
            let title = owner
                .map_or("Overview", |o| doc.project.name(o))
                .to_string();
            strip = strip.child(
                div()
                    .id(("tab", pane * 1000 + i))
                    .relative()
                    .flex_none()
                    .h_full()
                    .px_2p5()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_r_1()
                    .border_color(rgb(BORDER))
                    .cursor_pointer()
                    .when(active, |d| {
                        d.bg(rgb(paint::CANVAS_BG))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(pane == self.pane, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .right_0()
                                        .h(px(2.))
                                        .bg(rgb(paint::ACCENT)),
                                )
                            })
                    })
                    .when(!active, |d| d.hover(|s| s.bg(rgb(0xe9e9e5))))
                    .child(badge(doc))
                    .child(div().flex_none().max_w(px(180.)).one_line().child(title))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(130.))
                            .one_line()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(rgb(MUTED))
                            .child(self.doc_label(doc)),
                    )
                    .when(doc.dirty(), |d| {
                        d.child(div().flex_none().text_xs().child("●"))
                    })
                    .when(!only, |d| {
                        d.child(small_button(
                            ("close-tab", pane * 1000 + i),
                            "×",
                            cx.listener(move |this, _, _, cx| {
                                this.close_tab(pane, i);
                                cx.notify();
                            }),
                        ))
                    })
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, _, cx| {
                            this.close_tab(pane, i);
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| {
                        w.focus(&this.focus);
                        this.activate_tab(pane, i);
                        cx.notify();
                    })),
            );
        }
        let split = self.panes.len() == 2;
        div()
            .flex_none()
            .h(px(38.))
            .flex()
            .items_center()
            .bg(rgb(HOVER))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(strip)
            .when(pane + 1 == self.panes.len(), |d| {
                d.child(
                    div()
                        .id("split")
                        .flex_none()
                        .mx_1p5()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_xs()
                        .cursor_pointer()
                        .text_color(rgb(MUTED))
                        .hover(|s| s.bg(rgb(0xe2e2de)))
                        .child(if split { "Close split" } else { "Split" })
                        .on_click(
                            cx.listener(|this, _, w, cx| this.act_split(&ToggleSplit, w, cx)),
                        ),
                )
            })
    }

    fn breadcrumbs(&self, pane: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.panes[pane];
        let tab = &p.tabs[p.active];
        let doc = self.doc(tab.doc);
        let owner = doc.project.view(tab.view).and_then(|v| v.owner);
        let path = owner.map(|o| doc.project.path(o)).unwrap_or_default();
        let key = |what: &str| SharedString::from(format!("{what}-{pane}"));
        let mut row = div()
            .flex_none()
            .h(px(36.))
            .px_3()
            .flex()
            .items_center()
            .gap_1p5()
            .overflow_hidden()
            .bg(rgb(0xffffff))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(nav_button(
                key("back"),
                "‹",
                !tab.back.is_empty(),
                cx.listener(move |this, _, w, cx| {
                    this.focus_pane(pane);
                    this.act_back(&Back, w, cx)
                }),
            ))
            .child(nav_button(
                key("forward"),
                "›",
                !tab.forward.is_empty(),
                cx.listener(move |this, _, w, cx| {
                    this.focus_pane(pane);
                    this.act_forward(&Forward, w, cx)
                }),
            ))
            .child(badge(doc))
            .child(crumb(
                key("crumb-root"),
                &self.doc_label(doc),
                path.is_empty(),
                cx.listener(move |this, _, _, cx| {
                    this.focus_pane(pane);
                    let root = this.project().root_view();
                    this.go_to(root, true, None, None, cx);
                }),
            ));
        for c in path {
            row = row
                .child(div().text_color(rgb(0xb0b0aa)).child("›"))
                .child(crumb(
                    SharedString::from(format!("crumb-{pane}-{}", c.0)),
                    doc.project.name(c),
                    Some(c) == owner,
                    cx.listener(move |this, _, _, cx| {
                        this.focus_pane(pane);
                        let v = this.automatic(|p| p.view_for(Some(c)));
                        this.go_to(v, true, None, None, cx);
                    }),
                ));
        }
        row
    }

    fn canvas_pane(&self, pane: usize, scene: Scene, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.panes[pane];
        let bounds_cell = p.bounds.clone();
        let drag = self.drag.filter(|_| pane == self.pane);
        let cursor = match (self.mode, p.tabs[p.active].hover, drag) {
            (_, _, Some(Drag::Pan { .. })) => CursorStyle::ClosedHand,
            (_, _, Some(Drag::Resize { .. })) => CursorStyle::ResizeUpLeftDownRight,
            (_, _, Some(Drag::Panel(_))) => CursorStyle::ResizeColumn,
            (_, Hit::Badge(_), _) | (Mode::Edit, Hit::EnterButton(_), _) => {
                CursorStyle::PointingHand
            }
            (Mode::Explore, Hit::Node(_) | Hit::Stub(_), _) => CursorStyle::PointingHand,
            (Mode::Edit, Hit::ResizeHandle(_), _) => CursorStyle::ResizeUpLeftDownRight,
            _ => CursorStyle::Arrow,
        };
        let canvas = div()
            .id(("canvas", pane))
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .cursor(cursor)
            .child(
                gpui::canvas(
                    move |bounds, _, _| bounds_cell.set(Some(bounds)),
                    move |bounds, _, window, cx| paint::paint_scene(&scene, bounds, window, cx),
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev, w, cx| {
                    this.focus_pane(pane);
                    this.mouse_down(ev, w, cx)
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev, w, cx| {
                // A drag belongs to the pane it started in, wherever the pointer is.
                let target = if this.drag.is_some() { this.pane } else { pane };
                this.on_pane(target, |this| this.mouse_move(ev, w, cx))
            }))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if !over && pane < this.panes.len() {
                    this.on_pane(pane, |this| this.tab_mut().hover = Hit::Empty);
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_scroll_wheel(cx.listener(move |this, ev, w, cx| {
                this.on_pane(pane, |this| this.scroll(ev, w, cx))
            }));
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .when(pane > 0, |d| d.border_l_1().border_color(rgb(0xc9c9c3)))
            .child(self.tab_strip(pane, cx))
            .child(self.breadcrumbs(pane, cx))
            .child(canvas)
    }

    /// Fixed-width side panel with a drag handle on the edge that touches the canvas.
    fn side_panel(
        &self,
        side: Side,
        content: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (id, width) = match side {
            Side::Left => ("resize-left", self.left.width),
            Side::Right => ("resize-right", self.right.width),
        };
        let active = matches!(self.drag, Some(Drag::Panel(s)) if s == side);
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h_full()
            .overflow_hidden()
            .child(content)
            .child(
                div()
                    .id(id)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(6.))
                    .map(|d| match side {
                        Side::Left => d.right_0(),
                        Side::Right => d.left_0(),
                    })
                    .cursor(CursorStyle::ResizeColumn)
                    .hover(|s| s.bg(rgb(0xd6e2ff)))
                    .when(active, |d| d.bg(rgb(0xd6e2ff)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.drag = Some(Drag::Panel(side));
                            cx.notify();
                        }),
                    ),
            )
    }

    fn inspector(&self) -> impl IntoElement {
        let mut col = div().p_4().flex().flex_col().gap_4();
        let section = |title: &str| {
            div()
                .pt_3()
                .border_t_1()
                .border_color(rgb(0xeeeeeb))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title.to_string()),
                )
        };
        let row = |l: String, r: String| {
            div()
                .flex()
                .justify_between()
                .gap_2()
                .child(div().min_w_0().one_line().child(l))
                .child(div().flex_none().text_color(rgb(MUTED)).child(r))
        };

        let selected_comp = match self.tab().selection {
            Some(Selection::Node(n)) => self.node_component(n),
            Some(Selection::Stub(c)) => Some(c),
            None => None,
        };
        let (heading, comp) = match (selected_comp, self.owner()) {
            (Some(c), _) => ("COMPONENT", Some(c)),
            (None, Some(o)) => ("YOU ARE INSIDE", Some(o)),
            (None, None) => ("OVERVIEW", None),
        };
        col = col.child(
            div()
                .text_xs()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(MUTED))
                .child(heading),
        );
        match comp {
            Some(c) => {
                let comp = self.project().component(c).unwrap();
                col = col.child(
                    div()
                        .text_lg()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(comp.name.clone()),
                );
                if !comp.kind.is_empty() {
                    col = col.child(div().text_color(rgb(MUTED)).child(comp.kind.clone()));
                }
                if !comp.description.is_empty() {
                    col = col.child(div().child(comp.description.clone()));
                }
                let kids = self.project().children(Some(c)).len();
                col =
                    col.child(section("Inside").child(row("Components".into(), kids.to_string())));
                let (inc, out) = self.project().relationships_touching(c);
                let mut rel = section("Relationships");
                for id in out.iter().take(6) {
                    let r = &self.project().relationships[id];
                    rel = rel.child(row(
                        format!("→ {}", self.project().name(r.to)),
                        r.kind.map(|k| k.label()).unwrap_or("").into(),
                    ));
                }
                for id in inc.iter().take(6) {
                    let r = &self.project().relationships[id];
                    rel = rel.child(row(
                        format!("← {}", self.project().name(r.from)),
                        r.kind.map(|k| k.label()).unwrap_or("").into(),
                    ));
                }
                col = col.child(rel);
            }
            None => {
                let n = self.project().children(None).len();
                col = col.child(
                    div()
                        .text_lg()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(self.project().name.clone()),
                );
                col = col.child(
                    div()
                        .text_color(rgb(MUTED))
                        .child(format!("{n} top-level components")),
                );
            }
        }
        let doc = self.doc(self.tab().doc);
        col = col.child(
            section("Project")
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(badge(doc))
                        .child(div().min_w_0().one_line().child(doc.project.name.clone())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(match &doc.file {
                            Some(file) => short(file),
                            None => "Not saved to a file yet".into(),
                        }),
                )
                .when(doc.dirty() || doc.file.is_some(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(if doc.dirty() {
                                "Unsaved changes · ⌘S saves this project only"
                            } else {
                                "All changes saved"
                            }),
                    )
                }),
        );
        // The scroll box is separate so its fixed height never squeezes the content.
        div()
            .id("inspector")
            .size_full()
            .overflow_y_scroll()
            .bg(rgb(0xffffff))
            .border_l_1()
            .border_color(rgb(0xe2e2de))
            .text_sm()
            .child(col)
    }

    fn status_bar(&self) -> impl IntoElement {
        let hint = match self.mode {
            Mode::Edit => "↘ or Enter goes inside · Esc up · ⌘P search · ⌘D split · ⌘T new tab · ⌘O add project · ⌘S save",
            Mode::Explore => "Click enters · dashed boxes jump to where they live · Esc up · ⌘[ ⌘] history · E edit",
        };
        let unsaved = self.docs.iter().filter(|d| d.dirty()).count();
        div()
            .h(px(28.))
            .flex_none()
            .px_4()
            .flex()
            .items_center()
            .gap_4()
            .bg(rgb(0xffffff))
            .border_t_1()
            .border_color(rgb(BORDER))
            .text_xs()
            .text_color(rgb(MUTED))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(INK))
                    .child(match self.mode {
                        Mode::Edit => "Edit mode",
                        Mode::Explore => "Explore mode",
                    }),
            )
            .child(div().min_w_0().one_line().child(hint))
            .child(div().flex_1())
            .child(div().min_w_0().one_line().child(self.status.clone()))
            .when(unsaved > 0, |d| {
                d.child(div().flex_none().child(format!("{unsaved} unsaved")))
            })
    }

    // ---- Menus and search ----------------------------------------------

    fn overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = || {
            div()
                .absolute()
                .bg(rgb(0xffffff))
                .border_1()
                .border_color(rgb(0xd6d6d0))
                .rounded_lg()
                .shadow_lg()
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let (content, dim) = match self.overlay.as_ref()? {
            Overlay::AddMenu => {
                let left = if self.left.open {
                    self.left.width - 36.0
                } else {
                    16.0
                };
                let menu = card()
                    .left(px(left))
                    .top(px(TOP_BAR_H + 38.0))
                    .w(px(380.))
                    .p_2();
                (self.add_menu(menu, cx).into_any_element(), false)
            }
            Overlay::WorkspaceMenu => {
                let menu = card()
                    .left(px(80.))
                    .top(px(TOP_BAR_H - 4.0))
                    .w(px(380.))
                    .p_2();
                (self.workspace_menu(menu, cx).into_any_element(), false)
            }
            Overlay::Search(search) => {
                let card = card().relative().mt(px(120.)).w(px(640.)).max_h(px(560.));
                (self.search_card(card, search, cx).into_any_element(), true)
            }
        };
        Some(
            div()
                .id("overlay")
                .key_context("Overlay")
                .track_focus(&self.overlay_focus)
                .on_key_down(cx.listener(Self::overlay_key))
                .absolute()
                .inset_0()
                .occlude()
                .when(dim, |d| {
                    d.bg(gpui::rgba(0x1a1a1a47))
                        .flex()
                        .justify_center()
                        .items_start()
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, w, cx| this.close_overlay(w, cx)),
                )
                .child(content)
                .into_any_element(),
        )
    }

    fn add_menu(&self, menu: gpui::Div, cx: &mut Context<Self>) -> impl IntoElement {
        let recent: Vec<PathBuf> = session::recent(cx)
            .into_iter()
            .filter(|p| self.doc_at(p).is_none() && p.exists())
            .collect();
        let mut menu = menu
            .child(menu_item(
                "menu-add",
                "Add project…",
                "Pick one or more archui files",
                "⌘O",
                cx.listener(|this, ev: &ClickEvent, w, cx| {
                    this.close_overlay(w, cx);
                    this.pick(false, ev.modifiers().secondary(), w, cx);
                }),
            ))
            .child(menu_item(
                "menu-folder",
                "Add folder…",
                "Adds every archui project found inside it",
                "⇧⌘O",
                cx.listener(|this, ev: &ClickEvent, w, cx| {
                    this.close_overlay(w, cx);
                    this.pick(true, ev.modifiers().secondary(), w, cx);
                }),
            ))
            .child(menu_item(
                "menu-new",
                "New project…",
                "Starts empty, in this workspace",
                "⌘N",
                cx.listener(|this, _, w, cx| {
                    this.close_overlay(w, cx);
                    this.new_project(w, cx);
                }),
            ));
        if !recent.is_empty() {
            menu = menu.child(menu_line()).child(menu_note("Recent"));
        }
        for (i, path) in recent.into_iter().enumerate() {
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let detail = short(&path);
            menu = menu.child(menu_item(
                SharedString::from(format!("recent-{i}")),
                name,
                detail,
                "Add",
                cx.listener(move |this, ev: &ClickEvent, w, cx| {
                    this.close_overlay(w, cx);
                    this.open_paths(vec![path.clone()], ev.modifiers().secondary(), w, cx);
                }),
            ));
        }
        menu.child(menu_line()).child(menu_note(
            "Hold ⌘ to open in a new window instead. You can also drop files or folders on the project list.",
        ))
    }

    fn workspace_menu(&self, menu: gpui::Div, cx: &mut Context<Self>) -> impl IntoElement {
        let note = match &self.workspace_file {
            Some(file) => format!("{} keeps this list of projects and tabs.", short(file)),
            None => "Your open projects and tabs come back on the next start. Save the workspace to keep it under a name or share it.".into(),
        };
        menu.child(menu_item(
            "menu-open-workspace",
            "Open workspace…",
            "Replaces the projects in this window",
            "",
            cx.listener(|this, _, w, cx| {
                this.close_overlay(w, cx);
                this.act_open_workspace(&OpenWorkspace, w, cx);
            }),
        ))
        .child(menu_item(
            "menu-save-workspace",
            "Save workspace as…",
            "Remembers projects and tabs, not their content",
            "",
            cx.listener(|this, _, w, cx| {
                this.close_overlay(w, cx);
                this.save_workspace_as(w, cx);
            }),
        ))
        .child(menu_item(
            "menu-new-window",
            "New window",
            "With its own list of projects",
            "⇧⌘N",
            cx.listener(|this, _, w, cx| {
                this.close_overlay(w, cx);
                cx.defer(|cx| {
                    open_window(cx);
                });
            }),
        ))
        .child(menu_line())
        .child(menu_note(note))
    }

    fn search_card(
        &self,
        card: gpui::Div,
        search: &search::Search,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let empty = search.query.is_empty();
        let scope = if search.only_current {
            "This project"
        } else {
            "All projects"
        };
        let found = self.found();
        let mut list = div()
            .id("found")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col();
        if found.is_empty() {
            list = list.child(menu_note("Nothing found"));
        }
        let mut last: Option<DocId> = None;
        for (i, f) in found.into_iter().enumerate() {
            if last != Some(f.doc) {
                last = Some(f.doc);
                let doc = self.doc(f.doc);
                list = list.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .pt_2()
                        .pb_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(badge(doc))
                        .child(self.doc_label(doc)),
                );
            }
            list = list.child(
                div()
                    .id(("found", i))
                    .flex_none()
                    .flex()
                    .justify_between()
                    .gap_4()
                    .pl(px(34.))
                    .pr_3()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .when(i == search.selected, |d| d.bg(rgb(CURRENT)))
                    .when(i != search.selected, |d| d.hover(|s| s.bg(rgb(HOVER))))
                    .child(div().min_w_0().one_line().child(f.name.clone()))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(260.))
                            .one_line()
                            .text_color(rgb(MUTED))
                            .child(f.place.clone()),
                    )
                    .on_click(cx.listener(move |this, ev: &ClickEvent, w, cx| {
                        this.open_found(f.clone(), ev.modifiers().secondary(), w, cx)
                    })),
            );
        }
        card.child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_3()
                .border_b_1()
                .border_color(rgb(BORDER))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .text_base()
                        .when(!empty, |d| d.child(search.query.clone()))
                        .child(div().w(px(1.5)).h(px(18.)).bg(rgb(paint::ACCENT)))
                        .when(empty, |d| {
                            d.child(div().text_color(rgb(MUTED)).child("Find a component"))
                        }),
                )
                .child(
                    div()
                        .id("scope")
                        .flex_none()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(BORDER))
                        .text_xs()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(HOVER)))
                        .child(format!("{scope} · Tab"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(Overlay::Search(s)) = &mut this.overlay {
                                s.only_current = !s.only_current;
                                s.selected = 0;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(list)
        .child(
            div()
                .flex_none()
                .px_4()
                .py_2()
                .border_t_1()
                .border_color(rgb(BORDER))
                .text_xs()
                .text_color(rgb(MUTED))
                .child(
                    "Return shows it in its project's tab · ⌘Return opens a new tab · Esc closes",
                ),
        )
    }
}

fn menu_item(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    key: &'static str,
    on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .px_2p5()
        .py_1p5()
        .rounded_md()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(HOVER)))
        .on_click(on)
        .child(
            div()
                .min_w_0()
                .child(
                    div()
                        .one_line()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.into()),
                )
                .child(
                    div()
                        .one_line()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(detail.into()),
                ),
        )
        .child(div().flex_none().text_color(rgb(MUTED)).child(key))
}

fn menu_line() -> impl IntoElement {
    div()
        .flex_none()
        .my_1p5()
        .mx_2p5()
        .h(px(1.))
        .bg(rgb(0xeeeeeb))
}

fn menu_note(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .flex_none()
        .px_2p5()
        .py_1()
        .text_xs()
        .text_color(rgb(MUTED))
        .child(text.into())
}

fn nav_button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    enabled: bool,
    on: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .text_color(rgb(if enabled { 0x44443f } else { 0xc4c4be }))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(rgb(0xf1f1ee)))
                .on_click(on)
        })
        .child(label)
}

fn crumb(
    id: impl Into<gpui::ElementId>,
    label: &str,
    current: bool,
    on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .px_1()
        .min_w_0()
        .one_line()
        .rounded_sm()
        .cursor_pointer()
        .when(current, |d| {
            d.font_weight(FontWeight::SEMIBOLD).text_color(rgb(INK))
        })
        .when(!current, |d| {
            d.text_color(rgb(MUTED)).hover(|s| s.text_color(rgb(INK)))
        })
        .on_click(on)
        .child(label.to_string())
}

impl Render for ArchUi {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.pane;
        let mut scenes = vec![];
        for pane in 0..self.panes.len() {
            // A line being drawn belongs to the pane it started in.
            let drag = if pane == focused {
                None
            } else {
                self.drag.take()
            };
            let scene = self.on_pane(pane, |this| {
                let veil = this.tick_transition();
                let waiting = this.fit_when_sized();
                if waiting || this.tab().transition.is_some() {
                    window.request_animation_frame();
                }
                this.build_scene(veil)
            });
            self.drag = self.drag.or(drag);
            scenes.push(scene);
        }
        self.remember(window, cx);
        window.set_window_title(&format!("{} · archui", self.project().name));

        let mut panes = div().flex_1().min_w_0().h_full().flex();
        for (pane, scene) in scenes.into_iter().enumerate() {
            panes = panes.child(self.canvas_pane(pane, scene, cx));
        }
        let overlay = self.overlay(cx);
        div()
            // Letters type into the search box while it is open, instead of being shortcuts.
            .when(overlay.is_none(), |d| d.key_context("ArchUi"))
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::act_up))
            .on_action(cx.listener(Self::act_back))
            .on_action(cx.listener(Self::act_forward))
            .on_action(cx.listener(Self::act_toggle_mode))
            .on_action(cx.listener(Self::act_enter))
            .on_action(cx.listener(Self::act_remove))
            .on_action(cx.listener(Self::act_delete))
            .on_action(cx.listener(Self::act_new_component))
            .on_action(cx.listener(Self::act_new_shape))
            .on_action(cx.listener(Self::act_promote))
            .on_action(cx.listener(Self::act_hide))
            .on_action(cx.listener(Self::act_show_hidden))
            .on_action(cx.listener(Self::act_fit))
            .on_action(cx.listener(Self::act_toggle_left))
            .on_action(cx.listener(Self::act_toggle_right))
            .on_action(cx.listener(Self::act_open))
            .on_action(cx.listener(Self::act_add_folder))
            .on_action(cx.listener(Self::act_new_project))
            .on_action(cx.listener(Self::act_open_workspace))
            .on_action(cx.listener(Self::act_save_workspace))
            .on_action(cx.listener(Self::act_save))
            .on_action(cx.listener(Self::act_save_all))
            .on_action(cx.listener(Self::act_new_tab))
            .on_action(cx.listener(Self::act_close_tab))
            .on_action(cx.listener(Self::act_next_tab))
            .on_action(cx.listener(Self::act_previous_tab))
            .on_action(cx.listener(Self::act_split))
            .on_action(cx.listener(Self::act_search))
            .on_mouse_move(cx.listener(Self::resize_panel))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xf7f7f5))
            .text_color(rgb(INK))
            .text_sm()
            .child(self.top_bar(cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .min_h_0()
                    .when(self.left.open, |d| {
                        d.child(self.side_panel(Side::Left, self.explorer(cx), cx))
                    })
                    .child(panes)
                    .when(self.right.open, |d| {
                        d.child(self.side_panel(Side::Right, self.inspector(), cx))
                    }),
            )
            .child(self.status_bar())
            .children(overlay)
    }
}
