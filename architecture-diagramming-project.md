# Software Architecture Diagramming — Project Handoff

## Context and purpose

This document transfers an ongoing product brainstorming discussion from ChatGPT to Claude. It records the founder's intent, the decisions made so far, and potential directions to explore. It is not a finalized specification. Continue the discussion from this baseline rather than assuming all suggestions below have been approved.

## 1. Product vision

Build a lightweight, native desktop application for designing, documenting and exploring software architecture. The initial reference is draw.io (diagrams.net): users should ultimately have comparable freedom to manually create and edit diagrams, but the product should make complex architectures easier to understand by connecting diagrams into a navigable hierarchy.

The central problem is that a large software architecture cannot comfortably fit into a single readable diagram. Splitting it into multiple diagrams helps, but navigating between those diagrams and maintaining their relationships can become cumbersome. The proposed application should allow a user to begin with a high-level overview and drill into any modeled component to discover its internal architecture, recursively.

This is primarily a tool for software architecture, not a generic presentation editor. It should nevertheless preserve the manual editing flexibility that makes draw.io useful.

## 2. Decisions and expressed preferences

- **Language:** Rust.
- **GUI framework:** GPUI, the GPU-accelerated Rust UI framework used by Zed.
- **Delivery:** Native desktop application, as lightweight as practical.
- **Editing:** Full manual control over diagrams; draw.io-level feature parity is a long-term ambition, not necessarily an MVP requirement.
- **Navigation:** Clicking into a component should reveal a related internal architecture diagram. Users should be able to repeat this at multiple levels.
- **Interoperability:** Investigate importing existing draw.io files so that users can reuse their existing architecture diagrams rather than redraw them.

No product name, licensing model, pricing, storage format, operating-system launch priority, collaboration model or MVP scope has been finalized.

## 3. Core user experience

Imagine a user documenting a distributed application:

```text
System overview
├── Web frontend
├── Backend platform
│   ├── API gateway
│   ├── Authentication service
│   │   ├── Token validation
│   │   ├── Session management
│   │   └── Identity provider adapter
│   ├── Payment service
│   └── Messaging service
└── Data platform
    ├── PostgreSQL
    ├── Cache
    └── Object storage
```

This tree illustrates containment, not every dependency. Each level may contain its own freely arranged shapes, connectors, labels and relationships, including dependencies between components.

An architect starts at the system overview, selects the backend platform and enters its diagram. From there, they enter the authentication service and explore its internals. They can navigate back to the parent or root without losing their mental model of the system.

The desired interaction is conceptually like zooming into a component. Whether this should be implemented as animated semantic zoom, discrete diagram navigation, or both remains open. Ordinary geometric canvas zoom should remain distinct from entering a component's internal view. A practical editor must also distinguish selecting or moving a component from entering it (for example via double-click or a dedicated affordance).

## 4. Proposed architecture model (not yet approved)

A useful direction is to separate the logical architecture model from its visual representations. That could allow a component to appear in more than one diagram without becoming several unrelated entities.

Candidate concepts:

| Concept | Responsibility |
|---|---|
| Project | Contains the architecture, diagrams, assets and metadata |
| Component | A logical system, service, module, database or other modeled element, identified by a stable ID |
| Diagram/view | A visual representation of some portion of the architecture |
| Visual node | A component occurrence or purely decorative shape, with position, size and style |
| Relationship | A logical dependency or communication link between components |
| Visual edge | The diagram-specific representation, routing and style of a connection |
| Drill-down link | Connects a component occurrence or logical component to an internal diagram |

A diagram could have an optional parent component, while the overall dependency graph could contain cycles and cross-boundary relationships. Containment and dependency should not be confused. If the same component appears in multiple views, its identity may be shared while its layout remains view-specific.

Important design questions include whether views are reusable, whether components may have multiple child views, how nested diagrams expose connections to external systems, and how deletions or renames propagate. A simple link-based hierarchy might be sufficient initially; a shared graph model may be more powerful but more complex.

The C4 model is a relevant conceptual reference (system context, containers, components, code), but no requirement exists to impose its fixed levels or notation. Users should be able to organize their architecture in a way that suits their system.

## 5. Diagram editor capabilities

Long-term aspiration: the editing freedom of draw.io, including a general canvas with shapes, connectors, text, styling, layout controls and grouping.

A candidate MVP would prioritize:

- Create, open and save local projects.
- Create diagrams and add, move, resize and delete nodes.
- Add text labels and connectors anchored to nodes.
- Basic shape styling, selection, multi-selection and keyboard shortcuts.
- Pan and zoom the canvas; undo and redo changes.
- Create a child diagram from a node, enter it and navigate back via breadcrumbs or history.
- Save and restore nested diagrams reliably.
- Import a representative subset of existing draw.io diagrams.

Later candidates: richer shape libraries, alignment and distribution, snapping, layers, automatic edge routing, orthogonal connectors, grouping, reusable templates, search, minimap, exports, and more comprehensive draw.io compatibility. These are suggestions, not committed requirements.

## 6. Technical direction

Rust and GPUI are the selected starting point. The objective is a responsive desktop application without requiring a browser-based frontend. GPUI's suitability for a sophisticated diagram canvas, including text layout, clipping, hit testing, transforms and rendering large numbers of primitives, should be validated with a small prototype before committing to detailed architecture.

A possible separation of responsibilities:

```text
Desktop UI (GPUI)
    ├── Canvas renderer and viewport
    ├── Input, selection and editing tools
    ├── Navigation and diagram explorer
    └── Inspector / toolbar
            │
Editor application layer
    ├── Commands and undo/redo
    ├── Diagram navigation
    └── Import/export orchestration
            │
Domain model (UI-independent Rust)
    ├── Components, diagrams, relationships
    ├── Layout and visual properties
    └── Validation and stable identifiers
            │
Persistence and interoperability
    ├── Native project format
    └── draw.io import adapter
```

This is a proposed module boundary, not a mandated crate structure. Keeping core document data independent of GPUI would make it easier to test editing semantics, serialization and import without rendering the UI. Performance options to investigate include viewport culling, spatial indexing, efficient invalidation and cached rendering. Do not introduce them prematurely without measurement.

## 7. Draw.io interoperability

The existing discussion established an interest in importing draw.io diagrams. Draw.io uses XML-based documents, commonly stored as `.drawio` or `.xml` files. Its diagram content can be represented as an `mxGraphModel`, and some files contain encoded/compressed diagram payloads. Multi-page files, styles, geometry, connectors and shape libraries need consideration.

An import spike should use real example files and determine how to map:

- Pages to internal diagrams.
- Shape IDs, labels, geometry and style strings to visual nodes.
- Edge source/target references, routing points and labels to visual edges.
- Groups, nested cells and page links to appropriate internal representations.
- Unsupported custom shapes or styles to a documented fallback, rather than silently dropping data.

It is not yet decided whether import should preserve every visual detail, infer logical architecture components, or initially act as visual migration only. Existing draw.io files may lack explicit architecture semantics; the tool should not assume that every rectangle is a logical software component. Round-trip export to draw.io is a potential later feature, not an agreed requirement. The exact format details and current GPUI APIs should be checked against upstream documentation and examples before implementation.

## 8. Potential differentiators to investigate

Beyond nested diagram navigation, the following ideas were proposed during brainstorming:

- Semantic zoom and hierarchical exploration on an infinite canvas.
- Reusable logical components across multiple diagrams.
- Cross-diagram dependency visualization and impact analysis.
- Consistent renaming and metadata updates across component occurrences.
- Git-friendly serialization and version control, with stable IDs and readable diffs.
- Navigating from infrastructure and deployment architecture down to services, modules and source-code concepts.

None of these extensions is a confirmed requirement. In particular, automatic code analysis, AI-generated diagrams, real-time collaboration, cloud hosting and source-code synchronization were not agreed as part of the project.

## 9. Next discussion with Claude

Please continue as a technical and product design partner. The founder is a software engineer familiar with Rust and wants to investigate the architecture and product design collaboratively. Do not immediately generate a full implementation or assume a finalized feature set.

Suggested order of discussion:

1. Clarify the core navigation model: independent linked diagrams versus a recursive scene graph versus a shared architecture model with multiple views.
2. Define what happens to cross-boundary connectors when entering a component and how dependencies remain understandable at different levels of abstraction.
3. Evaluate the user experience of semantic zoom, explicit drill-down, breadcrumbs and navigation history.
4. Investigate GPUI's actual canvas/rendering primitives and the simplest feasible technical prototype.
5. Choose a native document model and persistence strategy that can evolve without locking the project into draw.io's format.
6. Determine the minimum draw.io import fidelity required for adoption and test it on real documents.
7. Establish the MVP, performance targets, testing strategy and phased roadmap only after the important modeling decisions are made.

Challenge assumptions, compare alternatives and explain their trade-offs. Distinguish the founder's confirmed decisions from your recommendations. Where technical facts depend on current upstream projects, verify them rather than guessing.

The guiding principle is to retain the flexibility of a manual diagram editor while making a large software architecture navigable as one coherent system.
