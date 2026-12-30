//! The example architecture used in the design discussion and the UI mockups.

use crate::{ComponentId, Project, Rect, RelKind};

pub struct SampleIds {
    pub web: ComponentId,
    pub backend: ComponentId,
    pub data: ComponentId,
    pub gateway: ComponentId,
    pub auth: ComponentId,
    pub payment: ComponentId,
    pub messaging: ComponentId,
    pub token: ComponentId,
    pub session: ComponentId,
    pub idp: ComponentId,
    pub postgres: ComponentId,
    pub cache: ComponentId,
    pub storage: ComponentId,
}

pub fn shop_platform() -> (Project, SampleIds) {
    let mut p = Project::new("shop-platform");
    let r = |x: f32, y: f32| Rect::new(x, y, 220.0, 100.0);

    let (web, _) = p
        .add_component(None, "Web frontend", r(80.0, 140.0))
        .unwrap();
    let (backend, _) = p
        .add_component(None, "Backend platform", r(400.0, 140.0))
        .unwrap();
    let (data, _) = p
        .add_component(None, "Data platform", r(400.0, 420.0))
        .unwrap();
    let root = p.root_view();
    p.add_shape(
        root,
        "Q3: move payments to the event bus",
        Rect::new(80.0, 420.0, 220.0, 100.0),
    )
    .unwrap();

    let (gateway, _) = p
        .add_component(Some(backend), "API gateway", r(80.0, 140.0))
        .unwrap();
    let (auth, _) = p
        .add_component(Some(backend), "Authentication service", r(400.0, 140.0))
        .unwrap();
    let (payment, _) = p
        .add_component(Some(backend), "Payment service", r(400.0, 400.0))
        .unwrap();
    let (messaging, _) = p
        .add_component(Some(backend), "Messaging service", r(720.0, 400.0))
        .unwrap();

    let (token, _) = p
        .add_component(Some(auth), "Token validation", r(320.0, 140.0))
        .unwrap();
    let (session, _) = p
        .add_component(Some(auth), "Session management", r(320.0, 340.0))
        .unwrap();
    let (idp, _) = p
        .add_component(Some(auth), "Identity provider adapter", r(320.0, 540.0))
        .unwrap();

    let (postgres, _) = p
        .add_component(Some(data), "PostgreSQL", r(80.0, 140.0))
        .unwrap();
    let (cache, _) = p
        .add_component(Some(data), "Cache", r(400.0, 140.0))
        .unwrap();
    let (storage, _) = p
        .add_component(Some(data), "Object storage", r(720.0, 140.0))
        .unwrap();

    for (id, kind, desc) in [
        (
            backend,
            "Service group",
            "Core APIs and business services behind the gateway.",
        ),
        (
            auth,
            "Service",
            "Issues and validates tokens and keeps user sessions.",
        ),
        (data, "Data stores", "Databases, cache and blob storage."),
    ] {
        let c = p.components.get_mut(&id).unwrap();
        c.kind = kind.into();
        c.description = desc.into();
    }

    use RelKind::*;
    let rels = [
        (web, gateway, Sync, "REST"),
        (gateway, token, Sync, "HTTPS"),
        (token, session, Sync, ""),
        (session, idp, Sync, ""),
        (idp, messaging, Async, "event"),
        (token, postgres, Sync, "SQL"),
        (session, cache, Sync, "Redis"),
        (payment, postgres, Sync, "SQL"),
        (messaging, storage, Async, ""),
        (gateway, cache, Sync, ""),
        (payment, messaging, Async, "event"),
    ];
    for (a, b, k, label) in rels {
        p.add_relationship(a, b, Some(k), label).unwrap();
    }

    let ids = SampleIds {
        web,
        backend,
        data,
        gateway,
        auth,
        payment,
        messaging,
        token,
        session,
        idp,
        postgres,
        cache,
        storage,
    };
    (p, ids)
}
