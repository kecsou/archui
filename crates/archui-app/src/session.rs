//! What survives a restart: every window's workspace, and recently opened projects.

use crate::ArchUi;
use archui_model::workspace::Workspace;
use gpui::{App, Global, WindowHandle};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

const MAX_RECENT: usize = 8;

#[derive(Default)]
pub struct Session {
    /// `None` keeps nothing on disk (tests).
    pub file: Option<PathBuf>,
    /// Open windows by id, so in the order they were opened.
    pub windows: BTreeMap<u64, (WindowHandle<ArchUi>, Workspace, Option<PathBuf>)>,
    pub recent: Vec<PathBuf>,
}

impl Global for Session {}

#[derive(Default, Serialize, Deserialize)]
pub struct Stored {
    pub windows: Vec<StoredWindow>,
    #[serde(default)]
    pub recent: Vec<PathBuf>,
}

#[derive(Serialize, Deserialize)]
pub struct StoredWindow {
    pub workspace: Workspace,
    /// The named workspace file this window came from.
    #[serde(default)]
    pub file: Option<PathBuf>,
}

impl Session {
    /// Read what the last run left. An unreadable file counts as nothing.
    pub fn load(file: Option<PathBuf>) -> (Self, Vec<StoredWindow>) {
        let stored: Stored = file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let session = Session {
            file,
            windows: BTreeMap::new(),
            recent: stored.recent,
        };
        (session, stored.windows)
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        let stored = Stored {
            windows: self
                .windows
                .values()
                .filter(|(_, w, _)| !w.projects.is_empty())
                .map(|(_, workspace, file)| StoredWindow {
                    workspace: workspace.clone(),
                    file: file.clone(),
                })
                .collect(),
            recent: self.recent.clone(),
        };
        let json = serde_json::to_string_pretty(&stored).expect("session serializes");
        if let Err(e) = write_whole(file, &json) {
            eprintln!("archui: could not remember open projects: {e}");
        }
    }

    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(MAX_RECENT);
    }

    /// Another window that already has this project.
    pub fn window_with(&self, path: &Path, not: u64) -> Option<WindowHandle<ArchUi>> {
        self.windows
            .iter()
            .find(|(id, (_, w, _))| **id != not && w.projects.iter().any(|p| p == path))
            .map(|(_, (handle, ..))| *handle)
    }
}

/// Replace a file in one step, so a crash never leaves half of it.
pub fn write_whole(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = file.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, file)
}

/// `ARCHUI_STATE_DIR` overrides the usual place, to try things without touching the real session.
pub fn default_file() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let dir = var("ARCHUI_STATE_DIR").or_else(|| {
        let home = var("HOME")?;
        Some(if cfg!(target_os = "macos") {
            home.join("Library/Application Support/archui")
        } else {
            home.join(".local/state/archui")
        })
    })?;
    Some(dir.join("session.json"))
}

pub fn recent(cx: &App) -> Vec<PathBuf> {
    cx.global::<Session>().recent.clone()
}
