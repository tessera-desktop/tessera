//! Decoration preferences and live desktop policy on a private client connection.
use super::*;
use tessera_desktop::window::DecorationPolicy;

#[test]
fn decoration_joins_initial_commit_and_reconfigures_the_same_surface() {
    let mut server = Server::new_without_listener().unwrap();
    server.set_outputs(vec![test_output()]);
    server.reconcile_maximized_and_fullscreen(tessera_primitives::Rect::new(0, 32, 1920, 1048));
    let mut client = WireClient::connect(&mut server);
    let registry = client.send_get_registry();
    let mut globals = Vec::new();
    client
        .roundtrip(&mut server, registry, &mut globals)
        .unwrap();
    let global = |name| globals.iter().find(|g| g.interface == name).unwrap();
    let compositor = client.send_bind(registry, global("wl_compositor"));
    let wm = client.send_bind(registry, global("xdg_wm_base"));
    let manager = client.send_bind(registry, global("zxdg_decoration_manager_v1"));
    let surface = client.alloc_id();
    let xdg = client.alloc_id();
    let top = client.alloc_id();
    let deco = client.alloc_id();
    client.send(compositor, 0, &surface.to_ne_bytes());
    client.send(wm, 2, &[xdg.to_ne_bytes(), surface.to_ne_bytes()].concat());
    client.send(xdg, 1, &top.to_ne_bytes());
    client.send(
        manager,
        1,
        &[deco.to_ne_bytes(), top.to_ne_bytes()].concat(),
    );
    client.send(
        deco,
        1,
        &ffi::ZXDG_TOPLEVEL_DECORATION_V1_MODE_SERVER_SIDE.to_ne_bytes(),
    );
    client
        .roundtrip(&mut server, registry, &mut globals)
        .unwrap();
    assert!(
        !client
            .object_events
            .iter()
            .any(|(id, op, _)| *op == 0 && [xdg, top, deco].contains(id))
    );

    let batch = |client: &mut WireClient, server: &mut Server, mode: u32| {
        client.roundtrip(server, registry, &mut Vec::new()).unwrap();
        let events: Vec<_> = client
            .object_events
            .drain(..)
            .filter(|(id, op, _)| {
                (*op == 0 && [xdg, top, deco].contains(id)) || (*id == top && *op == 2)
            })
            .collect();
        assert_eq!(
            events.iter().map(|e| (e.0, e.1)).collect::<Vec<_>>(),
            [(deco, 0), (top, 2), (top, 0), (xdg, 0)]
        );
        assert_eq!(events[0].2, mode.to_ne_bytes());
        assert_eq!(
            events[1].2,
            [1920_i32.to_ne_bytes(), 1048_i32.to_ne_bytes()].concat()
        );
        client.send(xdg, 4, &events[3].2);
    };
    server.set_decoration_policy(DecorationPolicy::ClientSide);
    client.send(surface, 6, &[]); // Initial bufferless commit.
    batch(
        &mut client,
        &mut server,
        ffi::ZXDG_TOPLEVEL_DECORATION_V1_MODE_CLIENT_SIDE,
    );
    server.set_decoration_policy(DecorationPolicy::Borderless);
    batch(
        &mut client,
        &mut server,
        ffi::ZXDG_TOPLEVEL_DECORATION_V1_MODE_SERVER_SIDE,
    );
    server.set_decoration_policy(DecorationPolicy::ClientSide);
    batch(
        &mut client,
        &mut server,
        ffi::ZXDG_TOPLEVEL_DECORATION_V1_MODE_CLIENT_SIDE,
    );
    server.set_decoration_policy(DecorationPolicy::ClientSide);
    client
        .roundtrip(&mut server, registry, &mut globals)
        .unwrap();
    assert!(
        !client
            .object_events
            .iter()
            .any(|(id, _, _)| [xdg, top, deco].contains(id))
    );
    client.send(deco, 0, &[]);
    client.send(top, 0, &[]);
    client.send(xdg, 0, &[]);
    client.send(surface, 0, &[]);
    client
        .roundtrip(&mut server, registry, &mut globals)
        .unwrap();
}
