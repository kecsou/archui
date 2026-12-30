//! Custom canvas painting: everything here is in world coordinates, transformed by the view camera.

use archui_model::{Camera, Rect, RelKind};
use gpui::{
    point, px, quad, rgb, rgba, App, Background, BorderStyle, Bounds, FontWeight, Hsla,
    PathBuilder, Pixels, Point, Rgba, TextRun, Window,
};

pub const ACCENT: u32 = 0x2563eb;
pub const INK: u32 = 0x1a1a1a;
pub const MUTED: u32 = 0x5f6368;
pub const CANVAS_BG: u32 = 0xfbfbfa;

#[derive(Clone, Copy, PartialEq)]
pub enum NodeStyle {
    Component,
    Shape,
    Stub,
}

#[derive(Clone)]
pub struct NodeDraw {
    pub rect: Rect,
    pub title: String,
    pub subtitle: String,
    pub style: NodeStyle,
    pub selected: bool,
    pub hovered: bool,
    pub show_enter: bool,
    pub show_handles: bool,
}

#[derive(Clone)]
pub struct EdgeDraw {
    pub from: Rect,
    pub to: Rect,
    pub kind: Option<RelKind>,
    pub count: usize,
    pub label: String,
    pub visual_only: bool,
    pub highlighted: bool,
}

#[derive(Clone)]
pub struct Popover {
    pub anchor: (f32, f32),
    pub title: String,
    pub rows: Vec<(String, String)>,
    pub footer: String,
}

/// A snapshot of what to draw this frame, built from the model in `render`.
#[derive(Clone)]
pub struct Scene {
    pub cam: Camera,
    pub band: Option<(Rect, String)>,
    pub nodes: Vec<NodeDraw>,
    pub edges: Vec<EdgeDraw>,
    pub connect_preview: Option<(Rect, (f32, f32))>,
    pub popover: Option<Popover>,
    /// 0..1 white veil drawn over everything (drill-down transition).
    pub veil: f32,
}

pub fn enter_button_rect(r: &Rect) -> Rect {
    Rect::new(r.x + r.w - 36.0, r.y + 8.0, 28.0, 28.0)
}

pub fn resize_handle_rect(r: &Rect) -> Rect {
    Rect::new(r.x + r.w - 6.0, r.y + r.h - 6.0, 12.0, 12.0)
}

pub fn edge_midpoint(e: &EdgeDraw) -> (f32, f32) {
    let (a, b) = edge_endpoints(&e.from, &e.to);
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

pub fn badge_rect(e: &EdgeDraw) -> Rect {
    let (mx, my) = edge_midpoint(e);
    Rect::new(mx - 20.0, my - 12.0, 40.0, 24.0)
}

fn edge_endpoints(from: &Rect, to: &Rect) -> ((f32, f32), (f32, f32)) {
    let (tc, fc) = (to.center(), from.center());
    let a = from.border_point_towards(tc.0, tc.1);
    let b = to.border_point_towards(fc.0, fc.1);
    (a, b)
}

struct Xf {
    origin: Point<Pixels>,
    cam: Camera,
}

impl Xf {
    fn p(&self, x: f32, y: f32) -> Point<Pixels> {
        point(
            self.origin.x + px(x * self.cam.zoom + self.cam.pan_x),
            self.origin.y + px(y * self.cam.zoom + self.cam.pan_y),
        )
    }
    fn r(&self, r: &Rect) -> Bounds<Pixels> {
        Bounds {
            origin: self.p(r.x, r.y),
            size: gpui::size(px(r.w * self.cam.zoom), px(r.h * self.cam.zoom)),
        }
    }
    fn s(&self, v: f32) -> Pixels {
        px(v * self.cam.zoom)
    }
}

fn with_alpha(c: u32, a: f32) -> Rgba {
    let mut c = rgb(c);
    c.a = a;
    c
}

fn fill_rect(window: &mut Window, b: Bounds<Pixels>, radius: Pixels, bg: impl Into<Background>) {
    window.paint_quad(quad(
        b,
        radius,
        bg,
        px(0.),
        gpui::transparent_black(),
        BorderStyle::Solid,
    ));
}

fn box_rect(
    window: &mut Window,
    b: Bounds<Pixels>,
    radius: Pixels,
    bg: impl Into<Background>,
    border: Pixels,
    border_color: impl Into<Hsla>,
    style: BorderStyle,
) {
    window.paint_quad(quad(b, radius, bg, border, border_color, style));
}

/// Shapes and paints one line of text; returns its width in screen pixels.
#[allow(clippy::too_many_arguments)]
fn text(
    window: &mut Window,
    cx: &mut App,
    s: &str,
    at: Point<Pixels>,
    size: Pixels,
    color: u32,
    bold: bool,
    center_in: Option<Pixels>,
) -> Pixels {
    if s.is_empty() {
        return px(0.);
    }
    let mut font = window.text_style().font();
    if bold {
        font.weight = FontWeight::SEMIBOLD;
    }
    let run = TextRun {
        len: s.len(),
        font,
        color: rgb(color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(s.to_string().into(), size, &[run], None);
    let width = line.width;
    let origin = match center_in {
        Some(w) => point(at.x + (w - width) / 2.0, at.y),
        None => at,
    };
    let _ = line.paint(origin, size * 1.25, window, cx);
    width
}

fn measure(window: &Window, s: &str, size: Pixels, bold: bool) -> Pixels {
    let mut font = window.text_style().font();
    if bold {
        font.weight = FontWeight::SEMIBOLD;
    }
    let run = TextRun {
        len: s.len(),
        font,
        color: rgb(INK).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(s.to_string().into(), size, &[run], None)
        .width
}

/// Splits a title into at most two lines that fit `max`.
fn wrap_two(window: &Window, s: &str, size: Pixels, max: Pixels) -> Vec<String> {
    if measure(window, s, size, true) <= max {
        return vec![s.to_string()];
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    for split in (1..words.len()).rev() {
        let a = words[..split].join(" ");
        if measure(window, &a, size, true) <= max {
            return vec![a, words[split..].join(" ")];
        }
    }
    vec![s.to_string()]
}

pub fn paint_scene(scene: &Scene, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let xf = Xf {
        origin: bounds.origin,
        cam: scene.cam,
    };
    let z = scene.cam.zoom;

    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
        fill_rect(window, bounds, px(0.), rgb(CANVAS_BG));

        // Dot grid, skipped when zoomed far out.
        let step = 20.0 * z;
        if step >= 8.0 {
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            let ox = scene.cam.pan_x.rem_euclid(step);
            let oy = scene.cam.pan_y.rem_euclid(step);
            let dot = rgb(0xd9d9d4);
            let mut y = oy;
            while y < h {
                let mut x = ox;
                while x < w {
                    fill_rect(
                        window,
                        Bounds {
                            origin: point(bounds.origin.x + px(x), bounds.origin.y + px(y)),
                            size: gpui::size(px(1.5), px(1.5)),
                        },
                        px(0.),
                        dot,
                    );
                    x += step;
                }
                y += step;
            }
        }

        if let Some((r, label)) = &scene.band {
            box_rect(
                window,
                xf.r(r),
                xf.s(16.0),
                with_alpha(ACCENT, 0.04),
                px(1.),
                rgb(0xbcd0fb),
                BorderStyle::Solid,
            );
            if z > 0.35 {
                let p = xf.p(r.x + 16.0, r.y + 12.0);
                text(window, cx, label, p, xf.s(11.0), 0x1d4ed8, true, None);
            }
        }

        for e in &scene.edges {
            paint_edge(e, &xf, window, cx);
        }

        for n in &scene.nodes {
            paint_node(n, &xf, window, cx);
        }

        if let Some((from, (tx, ty))) = &scene.connect_preview {
            let a = from.border_point_towards(*tx, *ty);
            let mut b = PathBuilder::stroke(px(2.)).dash_array(&[px(5.), px(4.)]);
            b.move_to(xf.p(a.0, a.1));
            b.line_to(xf.p(*tx, *ty));
            if let Ok(path) = b.build() {
                window.paint_path(path, rgb(ACCENT));
            }
        }

        if let Some(pop) = &scene.popover {
            paint_popover(pop, &xf, bounds, window, cx);
        }

        if scene.veil > 0.0 {
            fill_rect(
                window,
                bounds,
                px(0.),
                with_alpha(CANVAS_BG, scene.veil.min(1.0)),
            );
        }
    });
}

fn paint_node(n: &NodeDraw, xf: &Xf, window: &mut Window, cx: &mut App) {
    let z = xf.cam.zoom;
    let b = xf.r(&n.rect);
    match n.style {
        NodeStyle::Component => {
            let (bw, bc) = if n.selected || n.hovered {
                (2.0, ACCENT)
            } else {
                (1.0, 0xc9c9c3)
            };
            box_rect(
                window,
                b,
                xf.s(12.0),
                rgb(0xffffff),
                px(bw),
                rgb(bc),
                BorderStyle::Solid,
            );
        }
        NodeStyle::Shape => {
            let (bw, bc) = if n.selected {
                (2.0, ACCENT)
            } else {
                (1.0, 0xe8d48a)
            };
            box_rect(
                window,
                b,
                xf.s(4.0),
                rgb(0xfff6d6),
                px(bw),
                rgb(bc),
                BorderStyle::Solid,
            );
        }
        NodeStyle::Stub => {
            let (bw, bc) = if n.selected || n.hovered {
                (2.0, ACCENT)
            } else {
                (1.5, 0x8a8a84)
            };
            box_rect(
                window,
                b,
                xf.s(10.0),
                rgb(0xf2f2ef),
                px(bw),
                rgb(bc),
                BorderStyle::Dashed,
            );
        }
    }

    if z > 0.2 {
        let title_size = xf.s(if n.style == NodeStyle::Stub {
            13.0
        } else {
            15.0
        });
        let sub_size = xf.s(12.0);
        let max = b.size.width - xf.s(24.0);
        let title_lines = if n.style == NodeStyle::Shape {
            wrap_two(window, &n.title, sub_size * 1.08, max)
        } else {
            wrap_two(window, &n.title, title_size, max)
        };
        let line_h = title_size * 1.3;
        let total = line_h * title_lines.len() as f32
            + if n.subtitle.is_empty() {
                px(0.)
            } else {
                sub_size * 1.5
            };
        let mut y = b.origin.y + (b.size.height - total) / 2.0;
        let color = if n.style == NodeStyle::Shape {
            0x4a3f12
        } else {
            INK
        };
        for l in &title_lines {
            let size = if n.style == NodeStyle::Shape {
                sub_size * 1.08
            } else {
                title_size
            };
            text(
                window,
                cx,
                l,
                point(b.origin.x, y),
                size,
                color,
                n.style != NodeStyle::Shape,
                Some(b.size.width),
            );
            y += line_h;
        }
        if !n.subtitle.is_empty() {
            text(
                window,
                cx,
                &n.subtitle,
                point(b.origin.x, y + sub_size * 0.2),
                sub_size,
                MUTED,
                false,
                Some(b.size.width),
            );
        }
    }

    if n.show_enter {
        let er = enter_button_rect(&n.rect);
        let eb = xf.r(&er);
        let (bg, fg) = if n.selected {
            (rgb(ACCENT), 0xffffffu32)
        } else {
            (rgb(0xf3f3f0), 0x44443f)
        };
        box_rect(
            window,
            eb,
            xf.s(8.0),
            bg,
            px(1.),
            if n.selected {
                rgb(ACCENT)
            } else {
                rgb(0xd6d6d0)
            },
            BorderStyle::Solid,
        );
        // ↘ glyph drawn as paths so it does not depend on fonts.
        let s = |dx: f32, dy: f32| xf.p(er.x + dx, er.y + dy);
        let mut p = PathBuilder::stroke(px((1.6 * z).max(1.0)));
        p.move_to(s(9.0, 9.0));
        p.line_to(s(19.0, 19.0));
        p.move_to(s(19.0, 12.0));
        p.line_to(s(19.0, 19.0));
        p.line_to(s(12.0, 19.0));
        if let Ok(path) = p.build() {
            window.paint_path(path, rgb(fg));
        }
    }

    if n.show_handles {
        let r = n.rect;
        for (hx, hy) in [
            (r.x, r.y),
            (r.x + r.w, r.y),
            (r.x, r.y + r.h),
            (r.x + r.w, r.y + r.h),
        ] {
            let c = xf.p(hx, hy);
            box_rect(
                window,
                Bounds {
                    origin: point(c.x - px(4.), c.y - px(4.)),
                    size: gpui::size(px(8.), px(8.)),
                },
                px(1.),
                rgb(0xffffff),
                px(2.),
                rgb(ACCENT),
                BorderStyle::Solid,
            );
        }
    }
}

fn paint_edge(e: &EdgeDraw, xf: &Xf, window: &mut Window, cx: &mut App) {
    let z = xf.cam.zoom;
    let (a, b) = edge_endpoints(&e.from, &e.to);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let color = if e.highlighted {
        ACCENT
    } else if e.visual_only {
        0xa3a39d
    } else if e.count > 1 {
        0x44443f
    } else {
        0x6b6b66
    };
    let width = if e.count > 1 {
        3.0
    } else if e.visual_only {
        1.5
    } else {
        2.0
    };
    let head_len = 10.0 + width;
    let head_w = 5.0 + width * 0.8;
    let end = (b.0 - ux * head_len * 0.8, b.1 - uy * head_len * 0.8);

    let mut builder = PathBuilder::stroke(px(width * z.max(0.5)));
    if e.kind == Some(RelKind::Async) {
        builder = builder.dash_array(&[px(6.0 * z), px(5.0 * z)]);
    }
    builder.move_to(xf.p(a.0, a.1));
    builder.line_to(xf.p(end.0, end.1));
    if let Ok(path) = builder.build() {
        window.paint_path(path, rgb(color));
    }

    let base = (b.0 - ux * head_len, b.1 - uy * head_len);
    let (nx, ny) = (-uy, ux);
    let mut head = PathBuilder::fill();
    head.move_to(xf.p(b.0, b.1));
    head.line_to(xf.p(base.0 + nx * head_w, base.1 + ny * head_w));
    head.line_to(xf.p(base.0 - nx * head_w, base.1 - ny * head_w));
    head.close();
    if let Ok(path) = head.build() {
        window.paint_path(path, rgb(color));
    }

    if z < 0.4 {
        return;
    }
    let (mx, my) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    if e.count > 1 {
        let br = badge_rect(e);
        let bb = xf.r(&br);
        box_rect(
            window,
            bb,
            xf.s(12.0),
            rgb(0xe8efff),
            px(1.),
            rgb(ACCENT),
            BorderStyle::Solid,
        );
        text(
            window,
            cx,
            &format!("×{}", e.count),
            point(bb.origin.x, bb.origin.y + xf.s(5.0)),
            xf.s(12.0),
            0x1d4ed8,
            true,
            Some(bb.size.width),
        );
    } else if !e.label.is_empty() {
        // Label beside the line: above horizontal-ish lines, to the right of vertical-ish ones.
        let (lx, ly) = if ux.abs() > uy.abs() {
            (mx - 40.0, my - 22.0)
        } else {
            (mx + 10.0, my - 8.0)
        };
        let center = if ux.abs() > uy.abs() {
            Some(xf.s(80.0))
        } else {
            None
        };
        text(
            window,
            cx,
            &e.label,
            xf.p(lx, ly),
            xf.s(12.0),
            MUTED,
            false,
            center,
        );
    }
}

fn paint_popover(
    pop: &Popover,
    xf: &Xf,
    canvas: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    // Drawn at fixed screen size next to its anchor, so it stays readable at any zoom.
    let anchor = xf.p(pop.anchor.0, pop.anchor.1);
    let pad = px(12.);
    // Sized to its content so long names and the kind column are never cut off.
    let content = pop
        .rows
        .iter()
        .map(|(l, r)| {
            measure(window, l, px(12.), false) + px(24.) + measure(window, r, px(12.), false)
        })
        .chain([
            measure(window, &pop.title, px(13.), true),
            measure(window, &pop.footer, px(12.), false),
        ])
        .fold(px(0.), |a, b| a.max(b));
    let width = (content + pad * 2.0).max(px(240.));
    let row_h = px(20.);
    let height = px(44.) + row_h * pop.rows.len() as f32 + px(28.);
    // Right of the anchor, or left of it when that would leave the canvas; always kept inside.
    let margin = px(8.);
    let right = canvas.origin.x + canvas.size.width - margin;
    let bottom = canvas.origin.y + canvas.size.height - margin;
    let mut x = anchor.x + px(28.);
    if x + width > right {
        x = anchor.x - px(28.) - width;
    }
    let x = x.min(right - width).max(canvas.origin.x + margin);
    let y = (anchor.y - px(40.))
        .min(bottom - height)
        .max(canvas.origin.y + margin);
    let origin = point(x, y);
    let b = Bounds {
        origin,
        size: gpui::size(width, height),
    };
    window.paint_quad(gpui::PaintQuad {
        bounds: b,
        corner_radii: px(10.).into(),
        background: rgb(0xffffff).into(),
        border_widths: px(1.).into(),
        border_color: rgb(0xd6d6d0).into(),
        border_style: BorderStyle::Solid,
    });
    text(
        window,
        cx,
        &pop.title,
        point(origin.x + pad, origin.y + pad),
        px(13.),
        INK,
        true,
        None,
    );
    let mut y = origin.y + px(40.);
    for (left, right) in &pop.rows {
        text(
            window,
            cx,
            left,
            point(origin.x + pad, y),
            px(12.),
            INK,
            false,
            None,
        );
        let w = measure(window, right, px(12.), false);
        text(
            window,
            cx,
            right,
            point(origin.x + width - pad - w, y),
            px(12.),
            MUTED,
            false,
            None,
        );
        y += row_h;
    }
    fill_rect(
        window,
        Bounds {
            origin: point(origin.x + pad, y + px(2.)),
            size: gpui::size(width - pad * 2.0, px(1.)),
        },
        px(0.),
        rgba(0xeeeeebff),
    );
    text(
        window,
        cx,
        &pop.footer,
        point(origin.x + pad, y + px(8.)),
        px(12.),
        MUTED,
        false,
        None,
    );
}
