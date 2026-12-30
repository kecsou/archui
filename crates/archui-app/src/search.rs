//! Finding components across every open project.

use crate::{workspace::DocId, *};

#[derive(Default)]
pub struct Search {
    pub query: String,
    pub selected: usize,
    /// Only look in the current project.
    pub only_current: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub doc: DocId,
    /// `None` is the project itself.
    pub component: Option<ComponentId>,
    pub name: String,
    pub place: String,
}

const MAX_PER_PROJECT: usize = 20;

/// Lower case without the common Latin accents, so "reseau" finds "Réseau".
pub fn fold(s: &str) -> String {
    let plain = |c: char| match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        c => c,
    };
    s.to_lowercase().chars().map(plain).collect()
}

/// Components whose name has every word of `query`, names starting with it first.
pub fn matches(project: &Project, query: &str) -> Vec<ComponentId> {
    let query = fold(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut hits: Vec<(bool, String, ComponentId)> = project
        .components
        .values()
        .map(|c| (fold(&c.name), c.id))
        .filter(|(name, _)| words.iter().all(|w| name.contains(w)))
        .map(|(name, id)| (!name.starts_with(query.trim()), name, id))
        .collect();
    hits.sort();
    hits.into_iter().map(|(_, _, id)| id).collect()
}

impl ArchUi {
    /// Results grouped by project, in the order of the project list. No text lists the projects.
    pub fn found(&self) -> Vec<Found> {
        let Some(Overlay::Search(search)) = &self.overlay else {
            return vec![];
        };
        let current = self.tab().doc;
        let mut out = vec![];
        for doc in &self.docs {
            if search.only_current && doc.id != current {
                continue;
            }
            let p = &doc.project;
            if search.query.trim().is_empty() {
                out.push(Found {
                    doc: doc.id,
                    component: None,
                    name: "Open project".into(),
                    place: format!("{} components", p.components.len()),
                });
                continue;
            }
            for c in matches(p, &search.query).into_iter().take(MAX_PER_PROJECT) {
                let parent = p.component(c).and_then(|x| x.parent);
                out.push(Found {
                    doc: doc.id,
                    component: Some(c),
                    name: p.name(c).to_string(),
                    place: parent.map_or("Overview", |x| p.name(x)).to_string(),
                });
            }
        }
        out
    }

    pub fn open_found(
        &mut self,
        found: Found,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_overlay(window, cx);
        self.show_component(found.doc, found.component, new_tab, cx);
    }

    /// Go to a project, and to where one of its components lives.
    pub fn show_component(
        &mut self,
        doc: DocId,
        component: Option<ComponentId>,
        new_tab: bool,
        cx: &mut Context<Self>,
    ) {
        if new_tab {
            let root = self.doc(doc).project.root_view();
            self.new_tab(doc, root);
        } else {
            self.show_doc(doc);
        }
        if let Some(c) = component {
            self.reveal(c, cx);
        }
        cx.notify();
    }

    /// Keys while a menu or the search box is open.
    pub fn overlay_key(
        &mut self,
        ev: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &ev.keystroke;
        let command = key.modifiers.platform || key.modifiers.control;
        if key.key == "escape" || (command && key.key == "p") {
            return self.close_overlay(window, cx);
        }
        let found = self.found();
        let Some(Overlay::Search(search)) = &mut self.overlay else {
            return;
        };
        match key.key.as_str() {
            "enter" => {
                if let Some(f) = found.get(search.selected).cloned() {
                    return self.open_found(f, command, window, cx);
                }
            }
            "down" if !found.is_empty() => search.selected = (search.selected + 1) % found.len(),
            "up" if !found.is_empty() => {
                search.selected = (search.selected + found.len() - 1) % found.len()
            }
            "tab" => {
                search.only_current = !search.only_current;
                search.selected = 0;
            }
            "backspace" => {
                if command {
                    search.query.clear();
                } else {
                    search.query.pop();
                }
                search.selected = 0;
            }
            "v" if command => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    search
                        .query
                        .push_str(text.lines().next().unwrap_or_default());
                    search.selected = 0;
                }
            }
            _ if command => {}
            _ => {
                if let Some(text) = &key.key_char {
                    search.query.push_str(text);
                    search.selected = 0;
                }
            }
        }
        cx.notify();
    }
}
