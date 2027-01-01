use portico_ui::{A11yNode, A11yRole, a11y_flags};
use tessera_desktop::settings::DockSettings;

use super::*;
use crate::kit::Panel;

/// Build one frame, present it, and return its accessibility tree.
fn present(
    ui: &mut portico_ui::Ui,
    host: &mut SettingsHost,
    input: &portico_ui::Input,
    size: (f32, f32),
    i18n: &Localizer,
) -> Vec<A11yNode> {
    ui.frame(input, |f| host.render(f, size, i18n));
    let snapshot = ui.snapshot().unwrap();
    ui.activate(&snapshot).unwrap();
    snapshot.accessibility_nodes()
}

fn snapshot(revision: u64) -> SettingsSnapshot {
    SettingsSnapshot {
        revision,
        ..SettingsSnapshot::default()
    }
}

fn connected() -> SettingsHost {
    let mut host = SettingsHost::new(None);
    host.apply_snapshot(snapshot(1));
    host
}

fn click(at: (f32, f32), size: (f32, f32), phase: u8) -> portico_ui::Input {
    let mut input = portico_ui::Input::new(size, 0.016);
    input.set_cursor(at.0, at.1);
    match phase {
        1 => {
            input.set_mouse_down(portico_ui::MouseButton::Left, true);
            input.set_mouse_pressed(portico_ui::MouseButton::Left, true);
        }
        2 => {
            input.set_mouse_released(portico_ui::MouseButton::Left, true);
        }
        _ => {}
    }
    input
}

/// Hover, press, and release at `at`, returning the tree after release.
fn click_at(
    ui: &mut portico_ui::Ui,
    host: &mut SettingsHost,
    at: (f32, f32),
    size: (f32, f32),
    i18n: &Localizer,
) -> Vec<A11yNode> {
    for phase in 0..3 {
        present(ui, host, &click(at, size, phase), size, i18n);
    }
    present(ui, host, &portico_ui::Input::new(size, 0.016), size, i18n)
}

fn center(node: &A11yNode) -> (f32, f32) {
    (
        node.bounds.x + node.bounds.w * 0.5,
        node.bounds.y + node.bounds.h * 0.5,
    )
}

#[test]
fn hot_zones_can_clear_the_shared_action_and_apply_once() {
    use tessera_desktop::dock::DockPosition;
    use tessera_desktop::hot_zone::{EdgeOffset, HotZonePlace};
    let size = (1080., 820.);
    let i18n = Localizer::new("en-US");
    let mut host = connected();
    assert!(host.navigate("hot-zones"));
    let mut ui = portico_ui::Ui::headless().unwrap();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let action = nodes
        .iter()
        .find(|n| {
            n.role == A11yRole::Disclosure
                && n.name.as_deref() == Some(i18n.text(Message::Notifications))
        })
        .expect("right click opens Notifications");
    let menu = click_at(&mut ui, &mut host, center(action), size, &i18n);
    let empty = menu
        .iter()
        .find(|n| {
            n.role == A11yRole::MenuItem && n.name.as_deref() == Some(i18n.text(Message::ZoneEmpty))
        })
        .expect("choose Unassigned");
    click_at(&mut ui, &mut host, center(empty), size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    assert!(!host.has_outbox());
    let apply = nodes
        .iter()
        .find(|n| {
            n.role == A11yRole::Button
                && n.name.as_deref() == Some(i18n.text(Message::SettingsApply))
        })
        .expect("an explicit edit");
    click_at(&mut ui, &mut host, center(apply), size, &i18n);
    let out = host.take_outbox();
    let [
        (
            Some(1),
            SettingsAction::SetHotZones {
                bindings: Some(bindings),
            },
        ),
    ] = out.as_slice()
    else {
        panic!("unexpected edit {out:?}")
    };
    let shared = bindings
        .iter()
        .find(|b| {
            b.place == HotZonePlace::edge(DockPosition::Top, EdgeOffset::DEFAULT_TOP_CONTROLS)
        })
        .unwrap();
    assert_eq!(shared.secondary, None);
    assert_eq!(bindings.len(), 5);
}

#[test]
fn every_control_has_an_accessible_name_on_every_page() {
    let i18n = Localizer::new("en-US");
    for size in [(1080.0, 760.0), (560.0, 720.0)] {
        let mut host = connected();
        let pages: Vec<_> = host.visible_modules(&i18n).iter().map(|m| m.id).collect();
        let mut ui = portico_ui::Ui::headless().unwrap();
        let idle = portico_ui::Input::new(size, 0.016);
        for page in pages {
            host.navigate(page.as_str());
            present(&mut ui, &mut host, &idle, size, &i18n);
            for node in present(&mut ui, &mut host, &idle, size, &i18n) {
                let interactive = [
                    A11yRole::Button,
                    A11yRole::Checkbox,
                    A11yRole::Slider,
                    A11yRole::TextField,
                    A11yRole::Disclosure,
                ]
                .contains(&node.role);
                if interactive {
                    assert!(
                        node.name
                            .as_deref()
                            .is_some_and(|name| !name.trim().is_empty() && !name.starts_with("##")),
                        "{} at {size:?}: unnamed {node:?}",
                        page.as_str()
                    );
                }
            }
        }
    }
}

#[test]
fn controls_carry_their_row_title_and_subtitle() {
    let i18n = Localizer::new("en-US");
    let size = (1080.0, 760.0);
    let mut host = connected();
    host.navigate("appearance");
    let mut ui = portico_ui::Ui::headless().unwrap();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let motion = nodes
        .iter()
        .find(|node| node.role == A11yRole::Checkbox)
        .expect("the reduced-motion switch");
    assert_eq!(
        motion.name.as_deref(),
        Some(i18n.text(Message::ReducedMotion))
    );
    assert_eq!(
        motion.description.as_deref(),
        Some(i18n.text(Message::ReducedMotionDescription))
    );
    assert!(
        nodes
            .iter()
            .any(|node| node.name.as_deref() == Some("Iris"))
    );
    // A slider reads out the same formatted value the row shows.
    let full = present(
        &mut ui,
        &mut host,
        &{
            let mut input = portico_ui::Input::new(size, 0.016);
            input.set_scroll_pixels(0.0, -4000.0);
            input.set_cursor(700.0, 400.0);
            input
        },
        size,
        &i18n,
    );
    let text_scale = full
        .iter()
        .chain(nodes.iter())
        .find(|node| {
            node.role == A11yRole::Slider
                && node.name.as_deref() == Some(i18n.text(Message::TextScale))
        })
        .expect("the text-scale slider");
    assert_eq!(text_scale.value.as_deref(), Some("100%"));
}

#[test]
fn about_replays_offline_and_the_compact_menu_stays_interactive() {
    let i18n = Localizer::new("zh-CN");
    let size = (540., 720.);
    let mut host = SettingsHost::new(Some("about"));
    let idle = portico_ui::Input::new(size, 0.016);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let replay = nodes
        .iter()
        .find(|node| node.name.as_deref() == Some(i18n.text(Message::ReplayDevice)))
        .expect("replay control");
    for phase in 0..3 {
        present(
            &mut ui,
            &mut host,
            &click(center(replay), size, phase),
            size,
            &i18n,
        );
    }
    assert!(host.illustration.unwrap().replay);
    assert!(!host.has_outbox());
    let trigger = nodes
        .iter()
        .find(|node| node.role == A11yRole::Disclosure)
        .unwrap();
    let open = click_at(&mut ui, &mut host, center(trigger), size, &i18n);
    assert!(host.overlay_open);
    assert!(open.iter().any(|node| node.role == A11yRole::Menu));
    assert!(!host.illustration.unwrap().replay);
}

#[test]
fn a_menu_opens_below_its_trigger_and_works_from_the_keyboard() {
    let i18n = Localizer::new("en-US");
    let size = (1080.0, 760.0);
    let mut host = connected();
    host.navigate("appearance");
    let mut ui = portico_ui::Ui::headless().unwrap();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let trigger = nodes
        .iter()
        .find(|node| node.role == A11yRole::Disclosure)
        .expect("the material menu")
        .clone();

    let nodes = click_at(&mut ui, &mut host, center(&trigger), size, &i18n);
    let menu = nodes
        .iter()
        .find(|node| node.role == A11yRole::Menu)
        .expect("the menu opens on click");
    let trigger_bottom = trigger.bounds.y + trigger.bounds.h;
    assert!(
        menu.bounds.y >= trigger_bottom - 1.0,
        "the menu covers its trigger: {menu:?} over {trigger:?}"
    );
    assert!(menu.bounds.x >= 0.0 && menu.bounds.x + menu.bounds.w <= size.0);
    let items: Vec<_> = nodes
        .iter()
        .filter(|node| node.role == A11yRole::MenuItem)
        .collect();
    assert_eq!(items.len(), 4, "one item per material");
    assert_eq!(
        items
            .iter()
            .filter(|item| item.flags & a11y_flags::SELECTED != 0)
            .count(),
        1,
        "exactly the current material is marked selected"
    );

    // Down, then Return, picks the next material from the keyboard.
    let mut down = portico_ui::Input::new(size, 0.016);
    down.push_key(portico_ui::key::DOWN, true, false);
    present(&mut ui, &mut host, &down, size, &i18n);
    let mut enter = portico_ui::Input::new(size, 0.016);
    enter.push_key(portico_ui::key::RETURN, true, false);
    present(&mut ui, &mut host, &enter, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    assert!(
        !nodes.iter().any(|node| node.role == A11yRole::Menu),
        "choosing closes the menu"
    );
    assert_eq!(
        host.modules.draft_state(host.selected()),
        DraftState::Dirty,
        "the keyboard choice reached the draft"
    );
}

#[test]
fn a_single_output_has_settings_without_a_redundant_picker() {
    use crate::modules::display::tests::output;
    let locale = Localizer::new("en-US");
    let mut host = SettingsHost::new(Some("display"));
    let mut settings = snapshot(1);
    settings.display.configurable = true;
    settings.display.outputs = vec![output("DP-1", 0, 0, 2560, 1440)];
    host.apply_snapshot(settings);
    let mut ui = portico_ui::Ui::headless().unwrap();
    for size in [(1080., 760.), (420., 720.)] {
        let input = portico_ui::Input::new(size, 0.016);
        present(&mut ui, &mut host, &input, size, &locale);
        let nodes = present(&mut ui, &mut host, &input, size, &locale);
        assert!(
            !nodes
                .iter()
                .any(|n| n.role == A11yRole::Button && n.name.as_deref() == Some("DP-1"))
        );
        assert!(nodes.iter().any(|n| n.role == A11yRole::Slider));
    }
}

#[test]
fn the_display_picker_locks_while_a_display_has_pending_edits() {
    use crate::modules::display::tests::output;
    let i18n = Localizer::new("en-US");
    let size = (1080.0, 760.0);
    let mut host = SettingsHost::new(Some("display"));
    let mut first = snapshot(1);
    first.display = tessera_desktop::settings::DisplayStatus {
        configurable: true,
        topology: tessera_desktop::output::DisplayTopology::Auto,
        outputs: vec![
            output("eDP-1", 0, 0, 1920, 1080),
            output("DP-1", 1920, 0, 2560, 1440),
        ],
        vrr_modes: Default::default(),
        error: None,
        pending_revert_seconds: None,
    };
    host.apply_snapshot(first);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &i18n);
    let tiles = |nodes: &[A11yNode]| {
        nodes
            .iter()
            .filter(|node| {
                node.role == A11yRole::Button
                    && matches!(node.name.as_deref(), Some("eDP-1" | "DP-1"))
            })
            .count()
    };
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    assert_eq!(tiles(&nodes), 2, "a clean editor can switch displays");

    // Edit the shown display: click near the high end of its scale slider.
    let scale = nodes
        .iter()
        .find(|node| node.role == A11yRole::Slider)
        .expect("the scale slider")
        .clone();
    let right = (
        scale.bounds.x + scale.bounds.w - 2.0,
        scale.bounds.y + scale.bounds.h * 0.5,
    );
    click_at(&mut ui, &mut host, right, size, &i18n);
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Dirty);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    assert_eq!(
        tiles(&nodes),
        1,
        "only the display being edited stays interactive until apply or revert"
    );
}

#[test]
fn escape_closes_an_open_menu_before_clearing_the_search() {
    let i18n = Localizer::new("en-US");
    let size = (1080.0, 760.0);
    let mut host = connected();
    host.navigate("appearance");
    host.set_search("a");
    let mut ui = portico_ui::Ui::headless().unwrap();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let trigger = nodes
        .iter()
        .find(|node| node.role == A11yRole::Disclosure)
        .unwrap()
        .clone();
    click_at(&mut ui, &mut host, center(&trigger), size, &i18n);
    present(&mut ui, &mut host, &idle, size, &i18n);
    assert!(!host.escape(), "the open menu takes Escape");
    assert_eq!(host.search_query(), "a");
    let mut escape = portico_ui::Input::new(size, 0.016);
    escape.push_key(portico_ui::key::ESCAPE, true, false);
    present(&mut ui, &mut host, &escape, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    assert!(!nodes.iter().any(|node| node.role == A11yRole::Menu));
    assert!(host.escape(), "with no menu open, Escape clears the search");
    assert_eq!(host.search_query(), "");
}

#[test]
fn controls_grow_with_the_text_scale() {
    let i18n = Localizer::new("en-US");
    let size = (1080.0, 760.0);
    let height_at = |scale: f64| {
        let mut host = SettingsHost::new(Some("appearance"));
        let mut first = snapshot(1);
        first.preferences.text_scale = scale;
        host.apply_snapshot(first);
        let mut ui = portico_ui::Ui::headless().unwrap();
        ui.set_text_scale(host.text_scale());
        let idle = portico_ui::Input::new(size, 0.016);
        present(&mut ui, &mut host, &idle, size, &i18n);
        present(&mut ui, &mut host, &idle, size, &i18n)
            .into_iter()
            .find(|node| node.role == A11yRole::Disclosure)
            .map(|node| node.bounds.h)
            .unwrap()
    };
    let normal = height_at(1.0);
    let large = height_at(2.0);
    assert!(
        large >= normal * 1.9,
        "a menu trigger must grow with its text: {normal} -> {large}"
    );
}

#[test]
fn either_contrast_preference_strengthens_the_window() {
    let mut host = connected();
    assert!(!host.high_contrast());
    let mut high = snapshot(2);
    high.preferences.accessibility.visual.high_contrast = true;
    host.apply_snapshot(high);
    assert!(host.high_contrast());
    let mut high = snapshot(3);
    high.preferences.contrast = tessera_desktop::settings::Contrast::High;
    host.apply_snapshot(high);
    assert!(host.high_contrast());
    assert!(host.palette().high_contrast);
}

#[test]
fn opens_on_the_deep_linked_module() {
    assert_eq!(
        SettingsHost::new(Some("power")).selected(),
        ModuleId::new("power")
    );
}

#[test]
fn normal_launch_and_unknown_routes_open_appearance() {
    for target in [None, Some("nope")] {
        assert_eq!(
            SettingsHost::new(target).selected(),
            ModuleId::new("appearance")
        );
    }
    assert_eq!(
        SettingsHost::new(Some("display")).selected(),
        ModuleId::new("display")
    );
}

#[test]
fn navigation_reports_whether_the_target_resolved() {
    let mut host = connected();
    assert!(host.navigate("Dock"));
    assert_eq!(host.selected(), ModuleId::new("dock"));
    assert!(!host.navigate("missing"));
    assert_eq!(host.selected(), ModuleId::new("dock"));
}

#[test]
fn older_snapshots_never_roll_the_page_back() {
    let mut host = connected();
    host.apply_snapshot(snapshot(5));
    host.apply_snapshot(snapshot(3));
    assert_eq!(host.snapshot().map(|s| s.revision), Some(5));
}

#[test]
fn the_outbox_keeps_the_newest_draft_of_each_kind() {
    let mut host = connected();
    let idle = |dim| SettingsAction::SetIdle {
        settings: {
            let mut p = tessera_desktop::power::PowerProfiles::default();
            p.profiles[0].battery.dim_after_seconds = dim;
            p
        },
    };
    host.queue(idle(10));
    host.queue(SettingsAction::SetDock {
        settings: DockSettings::default(),
    });
    host.queue(idle(20));
    let out = host.take_outbox();
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].0, Some(1));
    assert!(matches!(out[0].1, SettingsAction::SetDock { .. }));
    assert_eq!(out[1], (Some(2), idle(20)));
    assert!(host.take_outbox().is_empty());
}

#[test]
fn nothing_leaves_while_the_link_is_down_and_drafts_survive() {
    let mut host = connected();
    host.connection_lost("socket closed".into());
    host.queue(SettingsAction::SetDock {
        settings: DockSettings::default(),
    });
    assert!(host.take_outbox().is_empty());
    assert!(host.has_outbox());
    host.apply_snapshot(snapshot(2));
    assert_eq!(host.take_outbox().len(), 1);
}

#[test]
fn a_read_only_link_survives_snapshots_and_still_drains_drafts() {
    let mut host = SettingsHost::new(None);
    host.linked(Some("scope refused".into()));
    host.apply_snapshot(snapshot(1));
    assert_eq!(
        host.connection(),
        &Connection::ReadOnly {
            reason: "scope refused".into()
        }
    );
    host.queue(SettingsAction::SetDock {
        settings: DockSettings::default(),
    });
    assert_eq!(host.take_outbox().len(), 1, "the link refuses it visibly");
    host.linked(None);
    assert_eq!(host.connection(), &Connection::Connected);
}

#[test]
fn focus_search_targets_the_scoped_text_field() {
    let i18n = Localizer::new("en-US");
    let mut host = connected();
    let mut ui = portico_ui::Ui::headless().unwrap();
    let size = (960.0, 680.0);
    host.focus_search();
    let mut typed = portico_ui::Input::new(size, 0.016);
    typed.set_text("dock");
    present(&mut ui, &mut host, &typed, size, &i18n);
    assert_eq!(host.search_query(), "dock");
    let mut enter = portico_ui::Input::new(size, 0.016);
    enter.push_key(portico_ui::key::RETURN, true, false);
    let nodes = present(&mut ui, &mut host, &enter, size, &i18n);
    assert_eq!(host.selected().as_str(), "dock");
    let cancel = nodes
        .iter()
        .find(|n| {
            n.role == A11yRole::Button && n.name.as_deref() == Some(i18n.text(Message::Cancel))
        })
        .unwrap();
    click_at(&mut ui, &mut host, center(cancel), size, &i18n);
    assert_eq!(host.search_query(), "");
    assert_eq!(host.selected().as_str(), "dock");
}

#[test]
fn every_page_builds_with_unique_ids_in_both_schemes_and_widths() {
    let i18n = Localizer::new("en-US");
    for scheme in [
        tessera_desktop::settings::ColorScheme::Dark,
        tessera_desktop::settings::ColorScheme::Light,
    ] {
        // Wide sidebar and compact page menu.
        for size in [(1080.0, 760.0), (560.0, 720.0)] {
            let mut host = SettingsHost::new(None);
            let mut first = snapshot(1);
            first.preferences.color_scheme = scheme;
            host.apply_snapshot(first);
            let pages: Vec<_> = host
                .visible_modules(&i18n)
                .iter()
                .map(|module| module.id)
                .collect();
            let mut ui = portico_ui::Ui::headless().unwrap();
            for page in pages {
                assert!(host.navigate(page.as_str()));
                for _ in 0..2 {
                    let input = portico_ui::Input::new(size, 0.016);
                    ui.frame(&input, |f| host.render(f, size, &i18n));
                }
                assert!(
                    ui.stats().duplicate_count == 0,
                    "{} at {size:?} in {scheme:?} built duplicate widget ids",
                    page.as_str()
                );
            }
        }
    }
}

/// An explicit module whose draft the test drives directly.
struct FakeExplicit {
    state: std::rc::Rc<std::cell::Cell<DraftState>>,
    applied: std::rc::Rc<std::cell::Cell<u32>>,
    reverted: std::rc::Rc<std::cell::Cell<u32>>,
}

impl crate::module::SettingsModule for FakeExplicit {
    fn metadata(&self) -> ModuleMetadata {
        ModuleMetadata {
            id: ModuleId::new("fake"),
            title: Message::Display,
            summary: Message::DisplayDescription,
            icon: tessera_design::icons::Glyph::Info,
            category: ModuleCategory::System,
            keywords: &[],
            apply_policy: ApplyPolicy::Explicit,
        }
    }

    fn render(&mut self, _frame: &mut Frame, _kit: &Kit, _out: &mut ModuleEvents) {}

    fn update_settings(&mut self, _snapshot: &SettingsSnapshot) {}

    fn draft_state(&self) -> DraftState {
        self.state.get()
    }

    fn apply(&mut self, out: &mut ModuleEvents) {
        self.applied.set(self.applied.get() + 1);
        out.actions.push(SettingsAction::SetDock {
            settings: DockSettings::default(),
        });
        self.state.set(DraftState::Clean);
    }

    fn revert(&mut self) {
        self.reverted.set(self.reverted.get() + 1);
        self.state.set(DraftState::Clean);
    }
}

#[test]
fn the_apply_bar_applies_and_reverts_the_selected_draft() {
    use std::cell::Cell;
    use std::rc::Rc;
    let state = Rc::new(Cell::new(DraftState::Dirty));
    let applied = Rc::new(Cell::new(0));
    let reverted = Rc::new(Cell::new(0));
    let mut modules = ModuleRegistry::default();
    modules.register(FakeExplicit {
        state: state.clone(),
        applied: applied.clone(),
        reverted: reverted.clone(),
    });
    let mut host = SettingsHost::with_modules(modules, Some("fake"));
    host.apply_snapshot(snapshot(4));

    let i18n = Localizer::new("en-US");
    let size = (1080.0, 760.0);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let button = |nodes: &[A11yNode], label: Message| {
        nodes
            .iter()
            .find(|node| {
                node.role == A11yRole::Button && node.name.as_deref() == Some(i18n.text(label))
            })
            .cloned()
    };
    assert!(
        nodes.iter().any(|node| {
            node.bounds.x < metrics().sidebar_width
                && node.description.as_deref() == Some(i18n.text(Message::SettingsUnsavedChanges))
        }),
        "sidebar announces the pending draft"
    );
    let apply = button(&nodes, Message::SettingsApply).expect("a dirty draft shows the bar");
    click_at(&mut ui, &mut host, center(&apply), size, &i18n);
    assert_eq!(applied.get(), 1);
    let out = host.take_outbox();
    assert_eq!(
        out.len(),
        1,
        "the applied draft is queued with its revision"
    );
    assert_eq!(out[0].0, Some(4));

    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    assert!(
        button(&nodes, Message::SettingsApply).is_none(),
        "a clean draft hides the bar"
    );

    state.set(DraftState::Invalid(Message::InvalidPowerSettings));
    present(&mut ui, &mut host, &idle, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let apply = button(&nodes, Message::SettingsApply).expect("an invalid draft keeps the bar");
    click_at(&mut ui, &mut host, center(&apply), size, &i18n);
    assert_eq!(applied.get(), 1, "an invalid draft cannot be applied");
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let revert = button(&nodes, Message::SettingsRevert).unwrap();
    click_at(&mut ui, &mut host, center(&revert), size, &i18n);
    assert_eq!(reverted.get(), 1);

    // The minimum window still fits an ordinary draft in one row.
    state.set(DraftState::Dirty);
    let size = (420.0, 360.0);
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let status = nodes
        .iter()
        .find(|n| n.name.as_deref() == Some(i18n.text(Message::SettingsUnsavedChanges)))
        .unwrap();
    for label in [Message::SettingsRevert, Message::SettingsApply] {
        let bounds = button(&nodes, label).unwrap().bounds;
        assert!(bounds.y <= status.bounds.y && bounds.x >= status.bounds.x + status.bounds.w);
        assert!(bounds.x + bounds.w <= size.0 && bounds.y + bounds.h <= size.1);
    }
}

#[test]
fn search_filters_by_title_id_and_keyword() {
    let i18n = Localizer::new("en-US");
    let mut host = connected();
    let total = host.visible_modules(&i18n).len();
    host.set_search("mon");
    let ids: Vec<_> = host
        .visible_modules(&i18n)
        .iter()
        .map(|m| m.id.as_str())
        .collect();
    assert!(ids.contains(&"display"), "{ids:?}");
    host.set_search("zzz-nothing");
    assert!(host.visible_modules(&i18n).is_empty());
    assert!(!host.activate_first_result(&i18n));
    assert!(host.clear_search());
    assert_eq!(host.visible_modules(&i18n).len(), total);
    assert!(!host.clear_search());
}

#[test]
fn enter_in_search_opens_the_first_result() {
    let i18n = Localizer::new("en-US");
    let mut host = connected();
    host.set_search("dock");
    assert!(host.activate_first_result(&i18n));
    assert_eq!(host.selected(), ModuleId::new("dock"));
}

#[test]
fn a_rejection_raises_a_notice_that_navigation_clears() {
    let mut host = connected();
    host.rejected("revision conflict".into());
    assert_eq!(
        host.notice().map(|n| n.detail.as_str()),
        Some("revision conflict")
    );
    host.navigate("power");
    assert!(host.notice().is_none());
}

#[test]
fn the_snapshot_drives_the_scheme_and_text_scale() {
    let mut host = SettingsHost::new(None);
    let mut light = snapshot(1);
    light.preferences.color_scheme = tessera_desktop::settings::ColorScheme::Light;
    light.preferences.text_scale = 1.25;
    host.apply_snapshot(light);
    assert!(host.design().is_light());
    assert!((host.text_scale() - 1.25).abs() < f32::EPSILON);
}

#[test]
fn queued_multi_action_batch_chains_expected_revisions_sequentially() {
    let mut host = SettingsHost::new(None);
    host.apply_snapshot(snapshot(7));

    host.queue(SettingsAction::SetDesktopPreferences {
        preferences: tessera_desktop::settings::DesktopPreferences::default(),
    });
    host.queue(SettingsAction::SetWallpaper {
        settings: tessera_desktop::settings::WallpaperSettings {
            mode: tessera_desktop::settings::WallpaperMode::Video,
            source: Some("tests/fixtures/wallpapers/wallpaper.mp4".into()),
            ..Default::default()
        },
    });

    let outbox = host.take_outbox();
    assert_eq!(outbox.len(), 2);
    assert_eq!(outbox[0].0, Some(7));
    assert_eq!(outbox[1].0, Some(8));
    assert!(matches!(
        outbox[0].1,
        SettingsAction::SetDesktopPreferences { .. }
    ));
    assert!(matches!(outbox[1].1, SettingsAction::SetWallpaper { .. }));
}

#[test]
fn vista_title_tracks_the_localized_page() {
    let mut host = SettingsHost::new(Some("appearance"));
    let en = Localizer::new("en-US");
    let zh = Localizer::new("zh-CN");
    let first = host.window_title(&en);
    assert!(first.contains("Appearance"));
    assert!(host.navigate("display"));
    assert_ne!(first, host.window_title(&en));
    assert!(host.window_title(&en).contains("Display"));
    assert!(host.window_title(&zh).contains(zh.text(Message::Settings)));
}

#[test]
fn sound_page_toggles_only_the_selected_category_in_both_locales() {
    for locale in ["zh-CN", "en-US"] {
        let i18n = Localizer::new(locale);
        let size = (1080., 900.);
        let mut host = connected();
        assert!(host.navigate("sound"));
        let mut ui = portico_ui::Ui::headless().unwrap();
        let idle = portico_ui::Input::new(size, 0.016);
        present(&mut ui, &mut host, &idle, size, &i18n);
        let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
        let target = nodes
            .iter()
            .find(|n| {
                n.role == A11yRole::Checkbox
                    && n.name.as_deref() == Some(i18n.text(Message::SoundWorkspaces))
            })
            .unwrap();
        click_at(&mut ui, &mut host, center(target), size, &i18n);
        assert!(!host.pending_sound_drag());
        assert_eq!(
            host.take_outbox(),
            vec![(
                Some(1),
                SettingsAction::SetSounds {
                    settings: tessera_desktop::settings::SoundConfig {
                        workspaces: true,
                        ..Default::default()
                    }
                }
            )]
        );
    }
}

#[test]
fn dragging_sound_gain_coalesces_to_one_revision() {
    let mut host = connected();
    let mut settings = snapshot(1).sounds;
    for volume in [30, 25, 15] {
        settings.volume = volume;
        host.queue(SettingsAction::SetSounds { settings });
        assert!(host.pending_sound_drag());
    }
    assert_eq!(
        host.take_outbox(),
        vec![(Some(1), SettingsAction::SetSounds { settings })]
    );
}

#[test]
fn returning_to_initial_gain_cancels_only_an_unsent_drag() {
    let mut host = connected();
    let original = snapshot(1).sounds;
    let mut settings = original;
    settings.volume = 15;
    host.queue(SettingsAction::SetSounds { settings });
    host.queue(SettingsAction::SetSounds { settings: original });
    assert!(!host.has_outbox());

    host.queue(SettingsAction::SetSounds { settings });
    assert_eq!(host.take_outbox().len(), 1);
    host.queue(SettingsAction::SetSounds { settings: original });
    assert_eq!(host.take_outbox().len(), 1);
}

#[test]
fn appearance_preview_follows_the_visible_page_without_publishing_a_draft() {
    let i18n = Localizer::new("en-US");
    let size = (1080.0, 760.0);
    let mut host = connected();
    host.navigate("appearance");
    let mut ui = portico_ui::Ui::headless().unwrap();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let light = nodes
        .iter()
        .find(|n| n.name.as_deref() == Some(i18n.text(Message::PreferLight)))
        .expect("light scheme");
    click_at(&mut ui, &mut host, center(light), size, &i18n);
    assert!(host.design().is_light());
    assert!(!host.has_outbox());
    host.navigate("display");
    assert!(!host.design().is_light());
    host.navigate("appearance");
    assert!(host.design().is_light());
    host.revert_selected();
    assert!(!host.design().is_light());
    assert!(!host.has_outbox());
}

#[test]
fn palette_names_are_localized_and_retired_presets_are_absent() {
    let i18n = Localizer::new("zh-CN");
    let size = (1080., 760.);
    let mut host = connected();
    host.navigate("appearance");
    let mut ui = portico_ui::Ui::headless().unwrap();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let visible = |name| nodes.iter().any(|n| n.name.as_deref() == Some(name));
    assert!(visible("鸢尾") && visible("陶土"));
    for name in ["Iris", "Clay", "Forest", "Ocean", "森林", "海洋"] {
        assert!(!visible(name));
    }
}

#[test]
fn preset_changes_preview_without_publishing_and_apply_only_the_name() {
    let i18n = Localizer::new("en-US");
    let size = (1080., 760.);
    let mut host = connected();
    host.navigate("appearance");
    let mut ui = portico_ui::Ui::headless().unwrap();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &i18n);
    let nodes = present(&mut ui, &mut host, &idle, size, &i18n);
    let iris = nodes
        .iter()
        .find(|n| n.name.as_deref() == Some("Iris"))
        .unwrap();
    let initial = *host.design();
    click_at(&mut ui, &mut host, center(iris), size, &i18n);
    assert_ne!(
        host.design().colors.application_accent,
        initial.colors.application_accent
    );
    assert!(!host.has_outbox());
    host.apply_selected();
    let actions = host.take_outbox();
    assert!(
        matches!(&actions[0].1,SettingsAction::SetDesktopPreferences{preferences} if preferences.theme.as_deref()==Some("iris"))
    );
}

/// ADR-0295: a menu adds check and chevron masks to the same GPU pass
/// as every visible destination. A headless layout test cannot exercise it.
#[test]
fn full_sidebar_and_open_menu_submit_in_one_gpu_pass() {
    let Ok(device) = optics_gfx::Device::new(true, &[], &[], 0) else {
        eprintln!("Skipping Settings GPU submission: no Vulkan device");
        return;
    };
    let surface = optics_gfx::Surface::offscreen(&device, 1080, 760).unwrap();
    let mut canvas = optics_gfx::Canvas::new(&surface).unwrap();
    // SAFETY: the device outlives the UI and all its snapshots.
    let mut ui = unsafe { portico_ui::Ui::with_device(device.as_raw()) }.unwrap();
    tessera_design::icons::install(&mut ui).unwrap();
    let mut host = connected();
    let locale = Localizer::new("en-US");
    let size = (1080., 760.);
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &locale);
    let nodes = present(&mut ui, &mut host, &idle, size, &locale);
    let trigger = nodes
        .iter()
        .find(|node| node.role == A11yRole::Disclosure)
        .unwrap();
    click_at(&mut ui, &mut host, center(trigger), size, &locale);
    ui.frame(&idle, |f| host.render(f, size, &locale));
    let snapshot = ui.snapshot().unwrap();
    assert!(
        snapshot
            .accessibility_nodes()
            .iter()
            .any(|node| node.role == A11yRole::Menu)
    );
    let mut frame = surface
        .begin_frame_with_damage(&optics_gfx::Damage::Full)
        .unwrap();
    let pass = canvas
        .begin_session(&mut frame, optics_gfx::CanvasPassOptions::default())
        .unwrap();
    // SAFETY: the canvas pass is open on the same device as the snapshot.
    unsafe { snapshot.submit(pass.as_raw()).unwrap() };
    pass.end().unwrap();
    frame.submit().unwrap().present().unwrap();
}

#[test]
fn sidebar_symbols_share_the_label_target_and_search_removes_group_gaps() {
    let locale = Localizer::new("en-US");
    let size = (1080., 760.);
    let mut ui = portico_ui::Ui::headless().unwrap();
    tessera_design::icons::install(&mut ui).unwrap();
    let mut host = connected();
    let idle = portico_ui::Input::new(size, 0.016);
    let row = |nodes: &[A11yNode], name: &str| {
        nodes
            .iter()
            .find(|node| {
                node.bounds.x < metrics().sidebar_width
                    && node.role == A11yRole::Button
                    && node.name.as_deref() == Some(name)
            })
            .unwrap_or_else(|| panic!("missing {name} row"))
            .bounds
    };
    present(&mut ui, &mut host, &idle, size, &locale);
    let nodes = present(&mut ui, &mut host, &idle, size, &locale);
    let sound = row(&nodes, "Sound");
    let display = row(&nodes, "Display");
    let input = row(&nodes, "Input");
    assert_eq!(display.y - sound.y - sound.h, metrics().space_lg);
    let gap = input.y - display.y - display.h;
    assert!(gap < metrics().space_lg);
    let icon = (
        input.x + metrics().space_sm + metrics().nav_glyph_size * 0.5,
        input.y + input.h * 0.5,
    );
    click_at(&mut ui, &mut host, icon, size, &locale);
    assert_eq!(host.selected().as_str(), "input");
    host.set_search("e");
    present(&mut ui, &mut host, &idle, size, &locale);
    let nodes = present(&mut ui, &mut host, &idle, size, &locale);
    let sound = row(&nodes, "Sound");
    assert_eq!(row(&nodes, "Display").y - sound.y - sound.h, gap);
}

#[test]
fn font_family_selection_is_local_and_preserves_size() {
    let locale = Localizer::new("en-US");
    let size = (1080., 1200.);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let mut host = connected();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &locale);
    let nodes = present(&mut ui, &mut host, &idle, size, &locale);
    let choose = nodes
        .iter()
        .find(|n| {
            n.name.as_deref() == Some(locale.text(Message::InterfaceFont))
                && n.role == A11yRole::Disclosure
        })
        .unwrap();
    let options = click_at(&mut ui, &mut host, center(choose), size, &locale);
    let serif = options
        .iter()
        .find(|n| n.name.as_deref() == Some("Serif"))
        .unwrap();
    click_at(&mut ui, &mut host, center(serif), size, &locale);
    assert!(!host.has_outbox());
    host.apply_selected();
    assert!(
        matches!(&host.take_outbox()[0].1, SettingsAction::SetDesktopPreferences{preferences} if preferences.font_name=="Serif 10")
    );
}

#[test]
fn switching_presets_clears_only_the_previous_theme_accent() {
    let locale = Localizer::new("en-US");
    let size = (1080., 760.);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let mut host = connected();
    let mut initial = snapshot(2);
    initial.preferences.accent_color =
        Some(tessera_desktop::settings::AccentColor::parse_hex("#3366FF").unwrap());
    initial.preferences.icon_theme = "External".into();
    host.apply_snapshot(initial);
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &locale);
    let nodes = present(&mut ui, &mut host, &idle, size, &locale);
    let iris = nodes
        .iter()
        .find(|n| n.name.as_deref() == Some("Iris"))
        .unwrap();
    let next = click_at(&mut ui, &mut host, center(iris), size, &locale);
    let default = next
        .iter()
        .find(|n| n.name.as_deref() == Some("Default"))
        .unwrap();
    click_at(&mut ui, &mut host, center(default), size, &locale);
    host.apply_selected();
    assert!(!host.has_outbox());
    click_at(&mut ui, &mut host, center(iris), size, &locale);
    host.apply_selected();
    assert!(
        matches!(&host.take_outbox()[0].1, SettingsAction::SetDesktopPreferences{preferences} if preferences.accent_color.is_none() && preferences.icon_theme=="External")
    );
}

#[test]
fn desktop_preview_shares_apply_and_revert_but_simulated_power_stays_local() {
    let locale = Localizer::new("en-US");
    let size = (1080., 1080.);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let mut host = connected();
    let mut laptop = snapshot(1);
    laptop.power.has_battery = true;
    host.apply_snapshot(laptop);
    assert!(host.navigate("wallpaper"));
    assert_eq!(host.selected().as_str(), "appearance");
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &locale);
    let mut choose = |host: &mut SettingsHost, name: &str| {
        let nodes = present(&mut ui, host, &idle, size, &locale);
        let node = nodes
            .iter()
            .find(|n| n.name.as_deref() == Some(name) && n.bounds.y < 950.)
            .unwrap_or_else(|| panic!("missing {name}"));
        click_at(&mut ui, host, center(node), size, &locale);
    };
    choose(&mut host, "On battery");
    assert!(matches!(
        &host.panel,
        Some((
            _,
            Panel::Desktop {
                on_battery: true,
                ..
            }
        ))
    ));
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Clean);
    choose(&mut host, "Iris");
    choose(&mut host, "Video");
    assert_eq!(
        host.modules.draft_state(host.selected()),
        DraftState::Invalid(Message::WallpaperInvalid)
    );
    host.apply_selected();
    assert!(!host.has_outbox());
    host.revert_selected();
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Clean);
    choose(&mut host, "Clay");
    host.wallpaper_picked = Some(Ok((
        tessera_desktop::settings::WallpaperMode::Image,
        "/tmp/test.png".into(),
    )));
    present(&mut ui, &mut host, &idle, size, &locale);
    assert!(
        matches!(&host.panel,Some((_,Panel::Desktop{preferences,draft,..}))
        if preferences.theme.as_deref()==Some("clay") && draft.source.as_deref()==Some("/tmp/test.png"))
    );
    assert!(!host.has_outbox());
    host.apply_selected();
    assert!(matches!(
        host.take_outbox().as_slice(),
        [
            (Some(1), SettingsAction::SetDesktopPreferences { .. }),
            (Some(2), SettingsAction::SetWallpaper { .. })
        ]
    ));
}

#[test]
fn battery_controls_follow_live_capabilities_without_a_revision_change() {
    let mut host = connected();
    let locale = Localizer::new("en-US");
    let size = (1080., 1400.);
    let input = portico_ui::Input::new(size, 0.016);
    let mut ui = portico_ui::Ui::headless().unwrap();
    for (has_battery, on_battery) in [(false, false), (true, false), (true, true), (false, false)] {
        let mut data = snapshot(1);
        data.power.has_battery = has_battery;
        data.power.on_battery = on_battery;
        host.apply_snapshot(data);
        for (page, label) in [
            ("appearance", Message::WallpaperPauseOnBattery),
            ("power", Message::PowerResetAll),
            ("sound", Message::SoundBattery),
        ] {
            host.navigate(page);
            present(&mut ui, &mut host, &input, size, &locale);
            let nodes = present(&mut ui, &mut host, &input, size, &locale);
            assert_eq!(
                nodes
                    .iter()
                    .any(|n| n.name.as_deref() == Some(locale.text(label))),
                has_battery,
                "{page}"
            );
            if page == "appearance" {
                assert!(
                    matches!(host.panel,Some((_,Panel::Desktop{on_battery:value,..})) if value==on_battery)
                );
            }
        }
        assert!(!host.has_outbox());
    }
}

#[test]
fn named_palette_is_local_until_applied_and_survives_the_preview_reply() {
    let mut host = connected();
    let locale = Localizer::new("en-US");
    let size = (1080., 1400.);
    let idle = portico_ui::Input::new(size, 0.016);
    let mut ui = portico_ui::Ui::headless().unwrap();
    present(&mut ui, &mut host, &idle, size, &locale);
    let press = |ui: &mut portico_ui::Ui, host: &mut SettingsHost, title: Message| {
        let nodes = present(ui, host, &idle, size, &locale);
        let node = nodes
            .iter()
            .find(|n| {
                n.name.as_deref() == Some(locale.text(title))
                    && matches!(n.role, A11yRole::Button | A11yRole::TextField)
            })
            .unwrap_or_else(|| panic!("missing {title:?}"));
        click_at(ui, host, center(node), size, &locale);
    };
    press(&mut ui, &mut host, Message::PaletteNew);
    press(&mut ui, &mut host, Message::PaletteName);
    let mut text = portico_ui::Input::new(size, 0.016);
    text.set_text("Aurora");
    present(&mut ui, &mut host, &text, size, &locale);
    let sample = present(&mut ui, &mut host, &idle, size, &locale)
        .into_iter()
        .find(|n| n.name.as_deref() == Some("Accent · Iris"))
        .unwrap();
    click_at(&mut ui, &mut host, center(&sample), size, &locale);
    press(&mut ui, &mut host, Message::PaletteSave);
    assert!(host.save_palette());
    present(&mut ui, &mut host, &idle, size, &locale);
    assert_eq!(
        host.palettes["Aurora"].dark.accent,
        tessera_theme::builtin("iris").unwrap().dark.accent
    );
    assert_eq!(
        host.palettes["Aurora"].light,
        tessera_theme::ColorTheme::default().light
    );
    assert!(!host.has_outbox());
    host.apply_selected();
    let actions = host.take_outbox();
    let SettingsAction::SetDesktopPreferences { preferences } = &actions[0].1 else {
        panic!()
    };
    assert_eq!(preferences.theme.as_deref(), Some("Aurora"));
    let mut reply = snapshot(2);
    reply.preferences = preferences.clone();
    host.apply_snapshot(reply);
    assert_eq!(
        host.snapshot().unwrap().color_theme,
        Some(host.palettes["Aurora"])
    );
}

#[test]
fn palette_editor_allows_switching_back_to_the_source_and_other_themes() {
    let mut host = connected();
    let locale = Localizer::new("en-US");
    let size = (1080., 900.);
    let idle = portico_ui::Input::new(size, 0.016);
    let mut ui = portico_ui::Ui::headless().unwrap();
    present(&mut ui, &mut host, &idle, size, &locale);
    let press = |ui: &mut portico_ui::Ui, host: &mut SettingsHost, label: &str| {
        let nodes = present(ui, host, &idle, size, &locale);
        let node = nodes
            .iter()
            .find(|n| {
                n.name.as_deref() == Some(label)
                    && matches!(n.role, A11yRole::Button | A11yRole::TextField)
            })
            .unwrap_or_else(|| panic!("missing {label}"));
        click_at(ui, host, center(node), size, &locale);
    };
    let initial = *host.design();
    press(&mut ui, &mut host, "New palette");
    press(&mut ui, &mut host, "Collapse palette editor");
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Clean);
    press(&mut ui, &mut host, "Clay");
    let clay = *host.design();
    assert_ne!(initial, clay);
    press(&mut ui, &mut host, "New palette");
    press(&mut ui, &mut host, "Clay");
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Dirty);
    press(&mut ui, &mut host, "New palette");
    press(&mut ui, &mut host, locale.text(Message::PaletteName));
    let mut text = portico_ui::Input::new(size, 0.016);
    text.set_text("Aurora");
    present(&mut ui, &mut host, &text, size, &locale);
    press(&mut ui, &mut host, "Accent · Iris");
    let edited = *host.design();
    assert_ne!(edited, clay);
    press(&mut ui, &mut host, locale.text(Message::SystemDefault));
    assert_eq!(*host.design(), initial);
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Clean);
    press(&mut ui, &mut host, "Resume palette");
    assert_eq!(*host.design(), edited);
    press(&mut ui, &mut host, locale.text(Message::PaletteSave));
    assert!(host.save_palette());
    assert!(host.palettes.contains_key("Aurora"));
    assert!(!host.has_outbox());
}

#[test]
fn wallpaper_selection_has_no_path_editor_and_can_return_to_builtin() {
    let locale = Localizer::new("en-US");
    let size = (1080., 1400.);
    let idle = portico_ui::Input::new(size, 0.016);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let mut host = connected();
    present(&mut ui, &mut host, &idle, size, &locale);
    let initial = present(&mut ui, &mut host, &idle, size, &locale);
    let file = initial
        .iter()
        .find(|node| node.name.as_deref() == Some("Choose file"))
        .unwrap();
    assert!(
        !initial
            .iter()
            .any(|n| n.role == A11yRole::TextField && n.name.as_deref() == Some("Wallpaper file"))
    );
    click_at(&mut ui, &mut host, center(file), size, &locale);
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Clean);
    host.wallpaper_picked = Some(Ok((
        tessera_desktop::settings::WallpaperMode::Video,
        "/tmp/stale.mp4".into(),
    )));
    present(&mut ui, &mut host, &idle, size, &locale);
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Clean);
    host.wallpaper_picked = Some(Ok((
        tessera_desktop::settings::WallpaperMode::Image,
        "/tmp/My pictures/Lake.png".into(),
    )));
    let picked = present(&mut ui, &mut host, &idle, size, &locale);
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Dirty);
    assert!(picked.iter().any(|n| n.name.as_deref() == Some("Lake.png")));
    let reset = picked
        .iter()
        .find(|n| n.name.as_deref() == Some("Use default"))
        .unwrap();
    click_at(&mut ui, &mut host, center(reset), size, &locale);
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Clean);
    assert!(!host.has_outbox());
}

#[test]
fn size_menus_update_only_the_selected_property() {
    let locale = Localizer::new("en-US");
    let size = (1080., 1600.);
    let idle = portico_ui::Input::new(size, 0.016);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let mut host = connected();
    present(&mut ui, &mut host, &idle, size, &locale);
    for (label, choice) in [("10 pt", "12 pt"), ("100%", "125%"), ("24 px", "32 px")] {
        let nodes = present(&mut ui, &mut host, &idle, size, &locale);
        let trigger = nodes
            .iter()
            .find(|n| n.role == A11yRole::Disclosure && n.name.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("missing {label}"));
        let menu = click_at(&mut ui, &mut host, center(trigger), size, &locale);
        let target = menu
            .iter()
            .find(|n| n.name.as_deref() == Some(choice))
            .unwrap_or_else(|| panic!("missing {choice}"));
        click_at(&mut ui, &mut host, center(target), size, &locale);
    }
    assert!(!host.has_outbox());
    host.apply_selected();
    assert!(
        matches!(host.take_outbox().as_slice(),[(_,SettingsAction::SetDesktopPreferences{preferences})] if preferences.font_name=="Sans 12" && preferences.monospace_font_name=="Monospace 10" && preferences.text_scale==1.25 && preferences.cursor_size==32)
    );
}

#[test]
fn font_popup_is_anchored_searchable_and_keyboard_driven() {
    let locale = Localizer::new("en-US");
    let size = (1080., 1200.);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let mut host = connected();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &locale);
    let nodes = present(&mut ui, &mut host, &idle, size, &locale);
    let rect = |nodes: &[A11yNode], title: &str| {
        nodes
            .iter()
            .find(|n| n.name.as_deref() == Some(title) && n.role == A11yRole::Disclosure)
            .unwrap()
            .bounds
    };
    let before = rect(&nodes, "Monospace font");
    let trigger = rect(&nodes, "Interface font");
    let at = (trigger.x + 10., trigger.y + 10.);
    let opened = click_at(&mut ui, &mut host, at, size, &locale);
    assert_eq!(rect(&opened, "Monospace font").y, before.y);
    let popup = opened.iter().find(|n| n.role == A11yRole::Menu).unwrap();
    assert!((popup.bounds.x - trigger.x).abs() < 1.);
    assert!(
        popup.bounds.y + popup.bounds.h <= trigger.y + 1.
            || popup.bounds.y >= trigger.y + trigger.h - 1.
    );
    let mut input = portico_ui::Input::new(size, 0.016);
    input.set_text("eri");
    let filtered = present(&mut ui, &mut host, &input, size, &locale);
    assert!(filtered.iter().any(|n| n.name.as_deref() == Some("Serif")));
    assert!(
        !filtered
            .iter()
            .any(|n| n.role == A11yRole::MenuItem && n.name.as_deref() == Some("Monospace"))
    );
    let mut enter = portico_ui::Input::new(size, 0.016);
    enter.push_key(portico_ui::key::RETURN, true, false);
    present(&mut ui, &mut host, &enter, size, &locale);
    present(&mut ui, &mut host, &idle, size, &locale);
    assert!(!host.overlay_open);
    assert!(
        matches!(&host.panel,Some((_,Panel::Desktop{preferences,..})) if preferences.font_name=="Serif 10")
    );
    click_at(&mut ui, &mut host, at, size, &locale);
    let mut escape = portico_ui::Input::new(size, 0.016);
    escape.push_key(portico_ui::key::ESCAPE, true, false);
    present(&mut ui, &mut host, &escape, size, &locale);
    assert!(!host.overlay_open);
    assert!(!host.has_outbox());
}

#[test]
fn font_popup_virtualizes_and_reveals_the_current_family_above_the_trigger() {
    let locale = Localizer::new("en-US");
    let size = (1080., 980.);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let resources = crate::app::appearance::Resources {
        fonts: (0..1000).map(|i| format!("Font {i}")).collect(),
        ..Default::default()
    };
    let mut host = SettingsHost::with_modules(
        crate::catalog::with_local_data(
            Default::default(),
            crate::modules::PrivacyModule::empty(),
            resources,
        ),
        None,
    );
    let mut state = snapshot(1);
    state.preferences.font_name = "Font 850 12".into();
    host.apply_snapshot(state);
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &locale);
    let nodes = present(&mut ui, &mut host, &idle, size, &locale);
    let button = nodes
        .iter()
        .find(|n| n.role == A11yRole::Disclosure && n.name.as_deref() == Some("Interface font"))
        .unwrap();
    let open = click_at(&mut ui, &mut host, center(button), size, &locale);
    let popup = open.iter().find(|n| n.role == A11yRole::Menu).unwrap();
    assert!(popup.bounds.y + popup.bounds.h < button.bounds.y);
    let rows: Vec<_> = open
        .iter()
        .filter(|n| n.role == A11yRole::MenuItem)
        .collect();
    assert!(rows.len() <= 10);
    let selected = rows
        .iter()
        .find(|n| n.name.as_deref() == Some("Font 850"))
        .unwrap();
    assert!(
        selected.bounds.y >= popup.bounds.y
            && selected.bounds.y + selected.bounds.h <= popup.bounds.y + popup.bounds.h
    );
    let (x, y) = center(selected);
    let mut wheel = portico_ui::Input::new(size, 0.016);
    wheel.set_cursor(x, y).set_scroll(0., -1.);
    let moved = present(&mut ui, &mut host, &wheel, size, &locale);
    let next = moved
        .iter()
        .find(|n| n.role == A11yRole::MenuItem && n.name.as_deref() == Some("Font 851"))
        .unwrap();
    assert!((next.bounds.y - selected.bounds.y).abs() < 0.5);
    let mut touch = portico_ui::Input::new(size, 0.016);
    touch.set_cursor(x, y).set_scroll_pixels(0., -7.);
    let moved = present(&mut ui, &mut host, &touch, size, &locale);
    let next = moved
        .iter()
        .find(|n| n.role == A11yRole::MenuItem && n.name.as_deref() == Some("Font 851"))
        .unwrap();
    assert!((next.bounds.y - selected.bounds.y + 7.).abs() < 0.5);
    let mut down = portico_ui::Input::new(size, 0.016);
    down.push_key(portico_ui::key::DOWN, true, false);
    for _ in 0..10 {
        present(&mut ui, &mut host, &down, size, &locale);
    }
    let mut enter = portico_ui::Input::new(size, 0.016);
    enter.push_key(portico_ui::key::RETURN, true, false);
    present(&mut ui, &mut host, &enter, size, &locale);
    assert!(
        matches!(&host.panel, Some((_,Panel::Desktop{preferences,..})) if preferences.font_name=="Font 860 12")
    );
}

#[test]
fn window_controls_are_present_by_default_and_follow_compositor_state() {
    let locale = Localizer::new("en-US");
    for size in [(1080., 760.), (420., 360.)] {
        let mut host = connected();
        let mut ui = portico_ui::Ui::headless().unwrap();
        tessera_design::icons::install(&mut ui).unwrap();
        let input = portico_ui::Input::new(size, 0.016);
        let find = |nodes: &[A11yNode], msg| {
            nodes
                .iter()
                .find(|n| n.name.as_deref() == Some(locale.text(msg)))
                .cloned()
        };
        let nodes = present(&mut ui, &mut host, &input, size, &locale);
        assert!(find(&nodes, Message::CloseWindow).is_some());
        for (msg, action) in [
            (Message::MinimizeWindow, WindowAction::Minimize),
            (Message::MaximizeWindow, WindowAction::Maximize),
            (Message::RestoreWindow, WindowAction::Restore),
            (Message::CloseWindow, WindowAction::Close),
        ] {
            host.chrome.maximized = action == WindowAction::Restore;
            present(&mut ui, &mut host, &input, size, &locale);
            let nodes = present(&mut ui, &mut host, &input, size, &locale);
            let target = find(&nodes, msg).unwrap();
            let drag = host.drag_area.unwrap();
            assert!(
                drag.w >= 32. && drag.x >= target.bounds.x + target.bounds.w,
                "{drag:?}"
            );
            click_at(&mut ui, &mut host, center(&target), size, &locale);
            assert_eq!(host.window_action.take(), Some(action));
        }
        host.chrome.capabilities = Some((false, false));
        let nodes = present(&mut ui, &mut host, &input, size, &locale);
        assert!(find(&nodes, Message::MinimizeWindow).is_none());
        assert!(find(&nodes, Message::MaximizeWindow).is_none());
        host.chrome.fullscreen = true;
        let nodes = present(&mut ui, &mut host, &input, size, &locale);
        assert!(find(&nodes, Message::CloseWindow).is_none());
        assert!(host.drag_area.is_none());
    }
}

#[test]
fn sound_slider_keeps_its_track_stable_and_stacks_only_when_needed() {
    for lang in ["en-US", "zh-CN"] {
        let locale = Localizer::new(lang);
        for (width, scale) in [(1080., 1.), (420., 1.), (420., 2.)] {
            let mut ui = portico_ui::Ui::headless().unwrap();
            let size = (width, 1200.);
            let idle = portico_ui::Input::new(size, 0.016);
            let mut host = SettingsHost::new(Some("sound"));
            let mut previous = None;
            for volume in [9, 10, 100] {
                let mut state = snapshot(u64::from(volume));
                state.preferences.text_scale = scale;
                state.sounds.volume = volume;
                host.apply_snapshot(state);
                ui.set_text_scale(host.text_scale());
                present(&mut ui, &mut host, &idle, size, &locale);
                let nodes = present(&mut ui, &mut host, &idle, size, &locale);
                let target = nodes.iter().find(|n| n.role == A11yRole::Slider).unwrap();
                let label = nodes
                    .iter()
                    .find(|n| {
                        n.role != A11yRole::Slider
                            && n.name.as_deref() == Some(locale.text(Message::SoundGain))
                    })
                    .unwrap();
                let reading = format!("{volume}%");
                assert_eq!(target.value.as_deref(), Some(reading.as_str()));
                let track = target.bounds;
                assert!(track.w >= metrics().slider_track_min, "{track:?}");
                if scale == 1. {
                    assert!((center(label).1 - center(target).1).abs() < 2.);
                    assert!(track.x >= label.bounds.x + label.bounds.w);
                } else {
                    assert!(track.y >= label.bounds.y + label.bounds.h);
                }
                let geometry = (track.x, track.w);
                if let Some(old) = previous.replace(geometry) {
                    assert_eq!(old, geometry);
                }
            }
        }
    }
}

#[test]
fn account_rows_are_responsive_and_password_confirmation_has_no_secret_input() {
    for (width, lang) in [(1080., "en-US"), (420., "zh-CN")] {
        let mut host = SettingsHost::new(Some("users"));
        let locale = Localizer::new(lang);
        let mut ui = portico_ui::Ui::headless().unwrap();
        let size = (width, 1100.);
        let idle = portico_ui::Input::new(size, 0.016);
        let find = |nodes: &[A11yNode], label: Message| {
            nodes
                .iter()
                .find(|n| n.name.as_deref() == Some(locale.text(label)))
                .cloned()
        };
        present(&mut ui, &mut host, &idle, size, &locale);
        let nodes = present(&mut ui, &mut host, &idle, size, &locale);
        let left = find(&nodes, Message::AccountIdentity).unwrap();
        let right = find(&nodes, Message::AccountSignIn).unwrap();
        assert_eq!(left.bounds.y == right.bounds.y, width >= 600.);
        let password = find(&nodes, Message::AccountPassword).unwrap();
        let opened = click_at(&mut ui, &mut host, center(&password), size, &locale);
        assert!(find(&opened, Message::AccountContinue).is_some());
        assert!(opened.iter().all(|n| n.role != A11yRole::TextField
            || n.bounds.x < metrics().sidebar_width && width >= 640.));
        assert!(host.account_request.is_none());
        let cancel = find(&opened, Message::Cancel).unwrap();
        let closed = click_at(&mut ui, &mut host, center(&cancel), size, &locale);
        assert!(find(&closed, Message::AccountContinue).is_none());
        let link = find(&closed, Message::AccountScreenLock).unwrap();
        click_at(&mut ui, &mut host, center(&link), size, &locale);
        assert_eq!(host.selected().as_str(), "power");
        assert!(host.take_outbox().is_empty());
    }
}

#[test]
fn account_actions_follow_capabilities_and_reset_needs_confirmation() {
    let mut host = SettingsHost::new(Some("users"));
    let account = host.account.as_mut().unwrap();
    account.rename = false;
    account.password = false;
    host.portrait_custom = true;
    let locale = Localizer::new("en-US");
    let mut ui = portico_ui::Ui::headless().unwrap();
    let size = (1080., 900.);
    let idle = portico_ui::Input::new(size, 0.016);
    let find = |nodes: &[A11yNode], label: Message| {
        nodes
            .iter()
            .find(|n| n.name.as_deref() == Some(locale.text(label)))
            .cloned()
    };
    present(&mut ui, &mut host, &idle, size, &locale);
    let nodes = present(&mut ui, &mut host, &idle, size, &locale);
    for label in [
        Message::AccountEdit,
        Message::AccountPassword,
        Message::AccountManage,
        Message::AccountDefault,
    ] {
        assert!(find(&nodes, label).is_none());
    }
    let photo = find(&nodes, Message::AccountPhotoMenu).unwrap();
    let opened = click_at(&mut ui, &mut host, center(&photo), size, &locale);
    let reset = find(&opened, Message::AccountDefault).unwrap();
    let confirm = click_at(&mut ui, &mut host, center(&reset), size, &locale);
    assert!(find(&confirm, Message::AccountResetHint).is_some());
    let cancel = find(&confirm, Message::Cancel).unwrap();
    let closed = click_at(&mut ui, &mut host, center(&cancel), size, &locale);
    assert!(find(&closed, Message::AccountResetHint).is_none());
    assert!(host.portrait_custom && host.take_outbox().is_empty());
}

#[test]
fn privacy_expands_and_confirms_before_revoking() {
    use Message::*;
    let mut ui = portico_ui::Ui::headless().unwrap();
    let mut host = SettingsHost::with_modules(
        crate::catalog::with_local_data(
            Default::default(),
            crate::modules::PrivacyModule::preview(),
            Default::default(),
        ),
        Some("privacy"),
    );
    host.apply_snapshot(snapshot(1));
    let size = (1080., 820.);
    let locale = Localizer::new("en-US");
    let mut nodes = present(
        &mut ui,
        &mut host,
        &portico_ui::Input::new(size, 0.016),
        size,
        &locale,
    );
    let mut press = |label: Message| {
        let pos = center(
            nodes
                .iter()
                .find(|node| node.name.as_deref() == Some(locale.text(label)))
                .unwrap_or_else(|| panic!("missing {}", locale.text(label))),
        );
        nodes = click_at(&mut ui, &mut host, pos, size, &locale);
        nodes
            .iter()
            .filter(|node| node.name.as_deref() == Some(locale.text(PrivacyRevoke)))
            .count()
    };
    assert_eq!(press(PrivacyDetails), 5);
    press(PrivacyRevoke);
    assert_eq!(press(Cancel), 5);
    press(PrivacyRevoke);
    press(PrivacyRevoke);
    assert_eq!(press(PrivacyDetails), 4);
    press(PrivacyRevokeAll);
    assert_eq!(press(Cancel), 4);
    press(PrivacyRevokeAll);
    assert_eq!(press(PrivacyRevokeAll), 0);
    assert_eq!(press(PrivacyRefresh), 0);
}

#[test]
fn shortcut_edit_is_local_validated_and_applied_once() {
    use tessera_desktop::keybind::Action;
    use tessera_primitives::input::{Mods, XKB_KEY_Left, XKB_KEY_Print};
    let mut host = connected();
    assert!(host.navigate("shortcuts"));
    let locale = Localizer::new("en-US");
    let size = (1080., 820.);
    let mut ui = portico_ui::Ui::headless().unwrap();
    let idle = portico_ui::Input::new(size, 0.016);
    present(&mut ui, &mut host, &idle, size, &locale);
    let mut nodes = present(&mut ui, &mut host, &idle, size, &locale);
    let mut click = |host: &mut SettingsHost, name: &str| {
        let at = center(
            nodes
                .iter()
                .find(|node| node.role != A11yRole::Label && node.name.as_deref() == Some(name))
                .unwrap_or_else(|| {
                    panic!(
                        "missing {name} in {:?}",
                        nodes.iter().map(|n| n.name.as_deref()).collect::<Vec<_>>()
                    )
                }),
        );
        nodes = click_at(&mut ui, host, at, size, &locale);
    };
    click(&mut host, "Toggle Ink editing · Super + PrintScreen");
    click(&mut host, "Super");
    assert_eq!(
        host.modules.draft_state(host.selected()),
        DraftState::Invalid(Message::ShortcutDuplicate)
    );
    assert!(!host.has_outbox());
    click(&mut host, "Ctrl");
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Dirty);
    click(&mut host, locale.text(Message::WallpaperDefault));
    assert_eq!(host.modules.draft_state(host.selected()), DraftState::Clean);
    click(&mut host, "Ctrl");
    click(&mut host, locale.text(Message::ShortcutKey));
    click(&mut host, "Left");
    assert!(!host.has_outbox());
    click(&mut host, locale.text(Message::SettingsApply));
    let out = host.take_outbox();
    let [(Some(1), SettingsAction::SetShortcuts { bindings })] = out.as_slice() else {
        panic!("unexpected edit {out:?}");
    };
    let mut expected = snapshot(1).shortcuts;
    let ink = expected
        .iter_mut()
        .find(|b| b.action == Action::ToggleInk)
        .unwrap();
    assert_eq!(ink.keysym, XKB_KEY_Print);
    ink.mods = Mods::CTRL | Mods::SUPER;
    ink.keysym = XKB_KEY_Left;
    assert_eq!(*bindings, expected);
}
