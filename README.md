# archui

A native desktop app for designing software architecture: draw.io-style manual editing, plus
drill-down into any component to see what is inside it, at as many levels as you need.

This is the first prototype. It exists to check that GPUI can carry a real diagram canvas
before the architecture is locked in.

## Run it

```sh
scripts/install-mac-app.sh         # build archui.app and install it in /Applications
cargo run -p archui-app            # reopens your last projects, otherwise asks for a file
cargo run -p archui-app -- my.json # open or create another file
cargo test --workspace
```

The Mac app does not update itself: run the install script again after changing the code.

Requires a recent stable Rust (built with 1.97) and, on macOS, Xcode command line tools.

## Layout

- `crates/archui-model`: UI-independent model (components, relationships, views), arrow lifting
  and merging, stubs, persistence as pretty JSON. Fully unit tested.
- `crates/archui-app`: GPUI app. `main.rs` has the canvas behavior, `paint.rs` draws it by hand,
  `workspace.rs` handles projects, tabs and the split view, `session.rs` what survives a restart,
  `search.rs` the search, and `panels.rs` everything around the canvas (GPUI divs).
  `icon.svg` is the Dock and top bar icon.

## Design decisions in code

1. Components form a strict tree. Drill-down follows it.
2. Each component gets one view, created the first time you enter it.
3. Plain shapes are allowed and can be promoted to components (`P`).
4. Alt-drag between two components creates a relationship. With a plain shape it is only a drawing.
5. Backspace removes from the view. Cmd+Backspace deletes the component and everything inside it.

Connections between nested components are lifted to whatever is visible and merged (`×5` badge,
click for the list). Inside a component, outside things show as dashed stubs. Relationships carry a
type (sync, async, data); async arrows are dashed and mixed merges are neutral.

## Controls

| | Edit mode | Explore mode |
|---|---|---|
| Click a component | select (drag to move, corner handle to resize) | enter it |
| ↘ button on a component (only when something is inside) | enter it | |
| Click a dashed stub | select, drag to move | jump to where it lives |
| Empty canvas drag / scroll | pan | pan |
| Trackpad pinch (macOS), Cmd or Ctrl + scroll | zoom (never enters) | zoom |
| Drag a side panel's inner edge | resize the panel | resize the panel |
| ◧ / ◨ in the top bar | hide or show the left / right panel | same |

Keys: `E` switch mode, `Esc` up one level, `Cmd+[` / `Cmd+]` back and forward, `Enter` enter the
selection, even an empty component, `N` new component, `S` new shape, `P` promote shape, `H` hide the open merged arrow,
`Shift+H` show hidden arrows, `Shift+1` fit, `Cmd+B` / `Cmd+Alt+B` hide or show the left / right
panel.

## Several projects at once

One window is a workspace: a list of projects on the left, and tabs that can show any of them. Each
project stays in its own file and is saved separately. Projects cannot link to each other yet.

| | |
|---|---|
| Click a project | go to its tab, or open one. Click again for its overview |
| Cmd-click a project or component | open it in a new tab |
| `+` above the list, or drop files and folders on it | add projects |
| × on a project | close it. Its file stays |
| `Cmd+O` / `Cmd+Shift+O` / `Cmd+N` | add project / add folder / new project |
| `Cmd+P` | search all open projects (`Tab` limits it to the current one) |
| `Cmd+D` | split view on or off |
| `Cmd+T` / `Cmd+W` / `Ctrl+Tab` | new tab / close tab / next tab |
| `Cmd+S` / `Cmd+Alt+S` | save this project / save all |
| `Cmd+Shift+N` | new window |

Closing and quitting ask about unsaved edits first. The next start brings back every window with its
projects and tabs (`~/Library/Application Support/archui/session.json`; set `ARCHUI_STATE_DIR` to
use another folder). *Save workspace as…* keeps the list in an `.archui-workspace` file with relative
paths, which you can share or put in git. It never holds diagram content.

## Not in this prototype yet

Text editing (renaming in place), undo/redo, draw.io import, styling, multi-selection, snapping, links between projects.

## Licence

[Apache 2.0](LICENSE)
