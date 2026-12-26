//! [INV-ARCH-192] Interruptions between any two prepared frames must
//! preserve ownership, including zero-dt rebuilds and disappearing clients.
use super::{Reel, Vista};
use proptest::prelude::*;
use tessera_desktop::window::{Window, WindowId};
use tessera_primitives::Rect;
use tessera_shell::{Chrome, Input, Shell};

#[derive(Clone, Copy, Debug)]
enum Action {
    Open,
    Release,
    Tick,
    Swipe(f32),
    Motion(bool),
    Clients(usize),
}

fn action() -> impl Strategy<Value = Action> {
    prop_oneof![
        1 => Just(Action::Open),
        1 => Just(Action::Release),
        4 => Just(Action::Tick),
        1 => (-1000i16..=1000).prop_map(|v| Action::Swipe(f32::from(v) / 1000.0)),
        1 => any::<bool>().prop_map(Action::Motion),
        1 => (0usize..=7).prop_map(Action::Clients),
    ]
}

proptest! {
    #[test]
    fn interrupted_previews_keep_composition_until_the_scene_is_gone(
        steps in prop::collection::vec((action(), prop_oneof![Just(0u16), 1u16..=250]), 1..65)
    ) {
        let display = (800.0, 600.0);
        let bounds = Rect::new(0, 0, 800, 600);
        let ids = (1..=7).map(WindowId).collect::<Vec<_>>();
        let windows = ids.iter().copied().map(Window::new).collect::<Vec<_>>();
        let mut clients = windows.len();
        let mut eligible = 0;
        // Separate hosts: these previews are mutually exclusive in a desktop.
        let mut vista_host = Shell::headless().unwrap();
        vista_host.add(Box::new(Vista::new()));
        vista_host.set_windows(windows.clone(), true, true);
        let mut reel = Reel::new();
        for (action, ms) in steps.into_iter().chain([(Action::Release, 16)]).chain(
            std::iter::repeat_n((Action::Tick, 16), 60)
        ) {
            match action {
                Action::Open => {
                    if !reel.captures_keyboard() {
                        eligible = clients;
                    }
                    reel.start();
                    vista_host.with_component_mut::<Vista, _>(|v| if !v.is_active() { v.toggle() });
                }
                Action::Release => {
                    reel.finish();
                    vista_host.with_component_mut::<Vista, _>(|v| if v.is_active() { v.toggle() });
                }
                Action::Swipe(travel) => {
                    vista_host.with_component_mut::<Vista, _>(|v| v.swipe(Some(travel)));
                }
                Action::Motion(reduced) => {
                    vista_host.set_reduced_motion(reduced);
                    reel.update(tessera_shell::component::ChromeUpdate::ReducedMotion(reduced));
                }
                Action::Clients(n) => {
                    clients = n;
                    eligible = eligible.min(n);
                    vista_host.set_windows(windows[..clients].to_vec(), true, true);
                }
                Action::Tick => {}
            }
            let input = Input::new(display, f32::from(ms) / 1000.0);
            let order = &ids[..eligible];
            let scene = reel.prepare(
                &input, bounds, &windows[..clients], order, order.first().copied(),
            );
            prop_assert_eq!(scene.is_some(), reel.requires_composition());
            prop_assert_eq!(scene.is_some(), reel.modal_active());
            if let Some(scene) = scene {
                prop_assert!((0.0..=1.0).contains(&scene.visibility));
                prop_assert!(reel.captures_keyboard() || reel.anim_pending());
                prop_assert!(scene.cards.iter().all(|card| order.contains(&card.window)));
            }
            vista_host.prepare_frame(&input);
            let vista = vista_host.component::<Vista>().unwrap();
            let visible = vista.reveal().is_some();
            prop_assert!(!visible || vista.is_active() || vista_host.anim_pending());
            prop_assert_eq!(visible, vista_host.requires_composition());
            prop_assert_eq!(visible, vista_host.modal_or_exclusive_active());
            prop_assert_eq!(visible, vista_host.compositor_catalog_visible());
            vista_host.activate_scene().unwrap();
        }
        prop_assert!(!vista_host.requires_composition() && !vista_host.anim_pending());
        prop_assert!(!reel.is_active() && !reel.anim_pending());
    }
}
