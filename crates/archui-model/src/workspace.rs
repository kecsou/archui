//! What a window remembers: which projects are open and which views are in its tabs.
//!
//! A workspace never holds diagram data. Every project stays in its own file.

use crate::ComponentId;
use serde::{Deserialize, Serialize};
use std::path::{Component as Part, Path, PathBuf};

/// File extension of a workspace saved by name.
pub const EXTENSION: &str = "archui-workspace";

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Workspace {
    pub projects: Vec<PathBuf>,
    /// One entry, or two when the canvas is split.
    #[serde(default)]
    pub panes: Vec<PaneState>,
    #[serde(default)]
    pub focused: usize,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PaneState {
    pub tabs: Vec<TabState>,
    #[serde(default)]
    pub active: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabState {
    /// Index into `Workspace::projects`.
    pub project: usize,
    /// The component whose inside the tab shows; `None` for the overview.
    /// View ids are not used: a view that was never saved would not exist after a restart.
    #[serde(default)]
    pub inside: Option<ComponentId>,
}

impl Workspace {
    /// Text of a workspace file living in `dir`. Paths are relative to it when possible, so the
    /// file keeps working for someone else who clones the same folders.
    pub fn to_json(&self, dir: &Path) -> String {
        let mut out = self.clone();
        for p in &mut out.projects {
            *p = relative_to(dir, p);
        }
        serde_json::to_string_pretty(&out).expect("workspace serializes")
    }

    pub fn from_json(s: &str, dir: &Path) -> Result<Self, serde_json::Error> {
        let mut w: Workspace = serde_json::from_str(s)?;
        for p in &mut w.projects {
            *p = normalize(&dir.join(&*p));
        }
        Ok(w)
    }
}

/// Resolve `.` and `..` by text only, so it also works for files that are missing right now.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Part::CurDir => {}
            Part::ParentDir => {
                out.pop();
            }
            p => out.push(p),
        }
    }
    out
}

fn relative_to(dir: &Path, path: &Path) -> PathBuf {
    let (d, p): (Vec<_>, Vec<_>) = (dir.components().collect(), path.components().collect());
    let shared = d.iter().zip(&p).take_while(|(a, b)| a == b).count();
    // Only the root in common (or another drive): a chain of `..` would help nobody.
    if shared < 2 {
        return path.to_path_buf();
    }
    let up = d[shared..].iter().map(|_| Part::ParentDir);
    up.chain(p[shared..].iter().copied()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(paths: &[&str]) -> Workspace {
        Workspace {
            projects: paths.iter().map(PathBuf::from).collect(),
            panes: vec![PaneState {
                tabs: vec![TabState {
                    project: 1,
                    inside: Some(ComponentId(7)),
                }],
                active: 0,
            }],
            focused: 0,
        }
    }

    #[test]
    fn paths_are_relative_in_the_file_and_absolute_in_memory() {
        let dir = Path::new("/home/k/code");
        let w = workspace(&[
            "/home/k/code/shop/a.json",
            "/home/k/billing/b.json",
            "/opt/c.json",
        ]);
        let json = w.to_json(dir);
        assert!(json.contains("\"shop/a.json\""), "{json}");
        assert!(json.contains("\"../billing/b.json\""), "{json}");
        assert!(json.contains("\"/opt/c.json\""), "{json}");
        assert_eq!(Workspace::from_json(&json, dir).unwrap(), w);
    }

    #[test]
    fn a_moved_folder_keeps_its_relative_projects() {
        let json = workspace(&["/a/b/x.json", "/a/b/y.json"]).to_json(Path::new("/a/b"));
        let moved = Workspace::from_json(&json, Path::new("/new/place")).unwrap();
        assert_eq!(moved.projects[0], PathBuf::from("/new/place/x.json"));
    }

    #[test]
    fn a_project_file_is_not_a_workspace() {
        let json = crate::Project::new("x").to_json();
        assert!(Workspace::from_json(&json, Path::new("/")).is_err());
    }
}
