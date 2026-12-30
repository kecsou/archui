use super::*;
use crate::sample::shop_platform;

#[test]
fn overview_merges_backend_to_data_into_one_arrow() {
    let (p, ids) = shop_platform();
    let edges = p.derived_edges(p.root_view());
    let bd = edges
        .iter()
        .find(|e| e.from == Endpoint::Node(ids.backend) && e.to == Endpoint::Node(ids.data))
        .expect("backend -> data arrow");
    assert_eq!(bd.count(), 5);
    assert_eq!(
        bd.kind, None,
        "sync and async mixed, so the merged arrow is neutral"
    );

    let wb = edges
        .iter()
        .find(|e| e.from == Endpoint::Node(ids.web) && e.to == Endpoint::Node(ids.backend))
        .expect("web -> backend arrow");
    assert_eq!(wb.count(), 1);
    assert_eq!(wb.kind, Some(RelKind::Sync));

    // Everything inside Backend (gateway -> token, payment -> messaging...) is hidden at this level.
    assert_eq!(edges.len(), 2);
    assert!(p.external_stubs(p.root_view()).is_empty());
}

#[test]
fn inside_auth_shows_stubs_for_outside_components() {
    let (mut p, ids) = shop_platform();
    let v = p.view_for(Some(ids.auth));
    let stubs = p.external_stubs(v);
    assert_eq!(stubs.len(), 4);
    for c in [ids.gateway, ids.postgres, ids.cache, ids.messaging] {
        assert!(stubs.contains(&c), "missing stub {}", p.name(c));
    }
    let edges = p.derived_edges(v);
    assert!(edges
        .iter()
        .any(|e| e.from == Endpoint::External(ids.gateway) && e.to == Endpoint::Node(ids.token)));
    assert!(edges
        .iter()
        .any(|e| e.from == Endpoint::Node(ids.token) && e.to == Endpoint::Node(ids.session)));
    let async_edge = edges
        .iter()
        .find(|e| e.to == Endpoint::External(ids.messaging))
        .unwrap();
    assert_eq!(async_edge.kind, Some(RelKind::Async));
}

#[test]
fn inside_backend_lifts_auth_internals_to_auth() {
    let (mut p, ids) = shop_platform();
    let v = p.view_for(Some(ids.backend));
    let edges = p.derived_edges(v);
    // gateway -> token lifts to gateway -> auth
    assert!(edges
        .iter()
        .any(|e| e.from == Endpoint::Node(ids.gateway) && e.to == Endpoint::Node(ids.auth)));
    // auth internals (token -> session) are hidden
    assert!(!edges
        .iter()
        .any(|e| e.from == Endpoint::Node(ids.auth) && e.to == Endpoint::Node(ids.auth)));
    // Web frontend is outside Backend, so it is a stub
    assert!(p.external_stubs(v).contains(&ids.web));
}

#[test]
fn entering_a_component_creates_its_view_once() {
    let (mut p, ids) = shop_platform();
    let before = p.views.len();
    let v1 = p.view_for(Some(ids.web));
    let v2 = p.view_for(Some(ids.web));
    assert_eq!(v1, v2);
    assert_eq!(p.views.len(), before + 1);
    assert!(
        p.view(v1).unwrap().nodes.is_empty(),
        "Web frontend has nothing inside yet"
    );
}

#[test]
fn path_gives_breadcrumbs() {
    let (p, ids) = shop_platform();
    let names: Vec<_> = p
        .path(ids.token)
        .iter()
        .map(|c| p.name(*c).to_string())
        .collect();
    assert_eq!(
        names,
        [
            "Backend platform",
            "Authentication service",
            "Token validation"
        ]
    );
}

#[test]
fn remove_from_view_keeps_the_component() {
    let (mut p, ids) = shop_platform();
    let root = p.root_view();
    let node = p
        .view(root)
        .unwrap()
        .node_for_component(ids.data)
        .unwrap()
        .id;
    p.remove_from_view(root, node).unwrap();
    assert!(p.component(ids.data).is_some());
    // With Data platform hidden, its relationships have nowhere to land in the overview.
    assert!(!p
        .derived_edges(root)
        .iter()
        .any(|e| e.to == Endpoint::Node(ids.data)));
}

#[test]
fn delete_component_removes_descendants_relationships_and_views() {
    let (mut p, ids) = shop_platform();
    let auth_view = p.view_for(Some(ids.auth));
    let rel_before = p.relationships.len();
    p.delete_component(ids.auth).unwrap();
    for c in [ids.auth, ids.token, ids.session, ids.idp] {
        assert!(p.component(c).is_none());
    }
    assert!(p.view(auth_view).is_none());
    assert!(p.relationships.len() < rel_before);
    assert!(p
        .relationships
        .values()
        .all(|r| r.from != ids.token && r.to != ids.token));
    let backend_view = p.view_for(Some(ids.backend));
    assert!(p
        .view(backend_view)
        .unwrap()
        .node_for_component(ids.auth)
        .is_none());
}

#[test]
fn connecting_shape_makes_visual_edge_and_components_make_relationship() {
    let (mut p, ids) = shop_platform();
    let root = p.root_view();
    let view = p.view(root).unwrap();
    let web = view.node_for_component(ids.web).unwrap().id;
    let data = view.node_for_component(ids.data).unwrap().id;
    let shape = view
        .nodes
        .iter()
        .find(|n| matches!(n.kind, NodeKind::Shape { .. }))
        .unwrap()
        .id;
    let rels = p.relationships.len();
    p.connect_nodes(root, web, shape).unwrap();
    assert_eq!(p.relationships.len(), rels);
    assert_eq!(p.view(root).unwrap().visual_edges.len(), 1);
    p.connect_nodes(root, web, data).unwrap();
    assert_eq!(p.relationships.len(), rels + 1);
}

#[test]
fn promote_shape_creates_component_in_view_owner() {
    let (mut p, _) = shop_platform();
    let root = p.root_view();
    let shape = p
        .view(root)
        .unwrap()
        .nodes
        .iter()
        .find(|n| matches!(n.kind, NodeKind::Shape { .. }))
        .unwrap()
        .id;
    let c = p.promote_shape(root, shape).unwrap();
    assert_eq!(p.component(c).unwrap().parent, None);
    assert_eq!(
        p.view(root).unwrap().node(shape).unwrap().kind,
        NodeKind::Component(c)
    );
}

#[test]
fn reparent_rejects_cycles() {
    let (mut p, ids) = shop_platform();
    assert_eq!(
        p.reparent(ids.backend, Some(ids.token)),
        Err(ModelError::WouldCreateCycle)
    );
    assert!(p.reparent(ids.token, Some(ids.backend)).is_ok());
}

#[test]
fn stub_layout_is_stable_and_user_positions_survive() {
    let (mut p, ids) = shop_platform();
    let v = p.view_for(Some(ids.auth));
    p.ensure_stub_layout(v);
    let first = p.view(v).unwrap().stub_rects.clone();
    assert_eq!(first.len(), 4);
    let gw = first[&ids.gateway];
    let token = p
        .view(v)
        .unwrap()
        .node_for_component(ids.token)
        .unwrap()
        .rect;
    assert!(gw.x + gw.w < token.x, "incoming-only stub goes on the left");
    p.view_mut(v)
        .unwrap()
        .stub_rects
        .get_mut(&ids.cache)
        .unwrap()
        .x = 999.0;
    p.ensure_stub_layout(v);
    assert_eq!(p.view(v).unwrap().stub_rects[&ids.cache].x, 999.0);
}

#[test]
fn json_round_trip() {
    let (mut p, ids) = shop_platform();
    p.view_for(Some(ids.auth));
    let json = p.to_json();
    let q = Project::from_json(&json).unwrap();
    assert_eq!(p, q);
    // New ids after loading don't collide with existing ones.
    let mut q = q;
    let (c, _) = q
        .add_component(None, "New", Rect::new(0.0, 0.0, 10.0, 10.0))
        .unwrap();
    assert!(p.component(c).is_none());
}

#[test]
fn border_point_hits_edge() {
    let r = Rect::new(0.0, 0.0, 100.0, 50.0);
    assert_eq!(r.border_point_towards(200.0, 25.0), (100.0, 25.0));
    assert_eq!(r.border_point_towards(50.0, 200.0), (50.0, 50.0));
}

#[test]
fn stubs_on_one_side_follow_their_partners_top_to_bottom() {
    // Inside Auth: PostgreSQL pairs with Token (top), Cache with Session, Messaging with the
    // identity adapter (bottom). Placing them in id order stacked Messaging above the others,
    // so arrows ran under the wrong stubs.
    let (mut p, ids) = shop_platform();
    let v = p.view_for(Some(ids.auth));
    p.ensure_stub_layout(v);
    let s = &p.view(v).unwrap().stub_rects;
    let (pg, cache, msg) = (s[&ids.postgres], s[&ids.cache], s[&ids.messaging]);
    assert!(pg.y + pg.h <= cache.y, "PostgreSQL above Cache");
    assert!(cache.y + cache.h <= msg.y, "Cache above Messaging");
}

#[test]
fn has_inside_counts_components_and_shapes() {
    let mut p = Project::new("t");
    let r = Rect::new(0.0, 0.0, 100.0, 60.0);
    let (a, _) = p.add_component(None, "A", r).unwrap();
    let (b, _) = p.add_component(None, "B", r).unwrap();
    // Entering creates the view, which alone is not content.
    let view = p.view_for(Some(a));
    assert!(!p.has_inside(a) && !p.has_inside(b));
    p.add_shape(view, "Note", r).unwrap();
    p.add_component(Some(b), "C", r).unwrap();
    assert!(p.has_inside(a) && p.has_inside(b));
}

#[test]
fn edited_since_ignores_the_camera_only() {
    let saved = shop_platform().0;
    let mut p = saved.clone();
    let root = p.root_view();
    p.view_mut(root).unwrap().camera.zoom = 2.0;
    assert!(!p.edited_since(&saved));
    p.view_mut(root).unwrap().nodes[0].rect.x += 1.0;
    assert!(p.edited_since(&saved));
}
