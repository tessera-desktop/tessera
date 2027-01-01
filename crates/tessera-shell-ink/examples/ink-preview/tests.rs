use super::*;
use portico_ui::MouseButton;
use tessera_primitives::input::{KeyChar, Mods};
use tessera_shell_preview::testing::present;

const SIZE: (f32, f32) = (640., 360.);

fn frame(app: &mut InkPreview, host: &mut HostState, input: &Input) {
    app.before_frame(host, input);
    host.shell.prepare_frame(input);
    present(&mut host.shell);
}

fn setup(flags: &[&str]) -> (InkPreview, HostState) {
    let mut app = InkPreview::default();
    let action = parse_cli(META, flags.iter().map(|s| s.to_string()), |f, _| {
        app.parse_flag(f)
    });
    assert!(matches!(action, CliAction::Run(_)));
    let mut host = HostState::new(true, 1.).unwrap();
    host.reduced_motion = true;
    host.sync_design();
    app.mount(&mut host);
    frame(&mut app, &mut host, &Input::new(SIZE, 0.016));
    assert!(host.shell.requires_composition());
    (app, host)
}

fn ink(host: &HostState) -> &Ink {
    host.shell.component::<Ink>().unwrap()
}

#[test]
fn blank_starts_in_editing_and_agent_note_is_click_through() {
    let (_, blank) = setup(&[]);
    assert_eq!(ink(&blank).mode(), InkMode::Editing);
    assert!(blank.shell.captures_keyboard());
    let (_, note) = setup(&["--agent-note"]);
    assert_eq!(ink(&note).mode(), InkMode::Pinned);
    assert!(!note.shell.captures_keyboard());
}

#[test]
fn demo_stays_cleared_until_reset_and_uses_the_new_stage_size() {
    let (mut app, mut host) = setup(&["--demo", "--pinned"]);
    assert_eq!(ink(&host).mode(), InkMode::Pinned);
    assert_eq!(ink(&host).visible_strokes().count(), 4);
    app.apply_control(ControlEvent::Action("clear"), &mut host);
    let compact = Input::new((320., 480.), 0.016);
    frame(&mut app, &mut host, &compact);
    assert_eq!(ink(&host).visible_strokes().count(), 0);
    assert_eq!(ink(&host).mode(), InkMode::Pinned);
    assert!(!host.shell.requires_composition());
    app.apply_control(ControlEvent::Action("reset"), &mut host);
    frame(&mut app, &mut host, &compact);
    assert_eq!(ink(&host).visible_strokes().count(), 4);
    assert!(host.shell.requires_composition());
    assert!(
        ink(&host)
            .visible_strokes()
            .flat_map(|s| &s.points)
            .all(|&(x, _)| x < 320.)
    );
}

fn drag(app: &mut InkPreview, host: &mut HostState, tool: char, y: f32, dy: f32) {
    host.shell.key_char(KeyChar {
        ch: Some(tool),
        keysym: tool as u32,
        mods: Mods::NONE,
    });
    for (x, y, pressed, down) in [
        (40., y, true, true),
        (80., y, false, true),
        (200., y + dy, false, false),
    ] {
        let mut input = Input::new(SIZE, 0.016);
        input.set_cursor(x, y);
        input.set_mouse_down(MouseButton::Left, down);
        input.set_mouse_pressed(MouseButton::Left, pressed);
        input.set_mouse_released(MouseButton::Left, !down);
        frame(app, host, &input);
    }
}

#[test]
fn control_shortcuts_use_the_keysym_when_text_is_filtered() {
    let (mut app, mut host) = setup(&[]);
    drag(&mut app, &mut host, '3', 40., 20.);
    assert_eq!(
        ink(&host).visible_strokes().next().unwrap().points,
        [(40., 40.), (200., 60.)]
    );
    for (key, count) in [('z', 0), ('y', 1), ('l', 0), ('z', 1)] {
        host.shell.key_char(KeyChar {
            ch: None,
            keysym: key as u32,
            mods: Mods::CTRL,
        });
        assert_eq!(ink(&host).visible_strokes().count(), count);
    }
}

#[test]
fn live_export_draws_all_four_paths_at_scale_in_both_themes() {
    let (mut app, mut host) = setup(&[]);
    drag(&mut app, &mut host, '1', 60., 0.);
    drag(&mut app, &mut host, '2', 90., 0.);
    drag(&mut app, &mut host, '3', 120., 0.);
    drag(&mut app, &mut host, '4', 150., 50.);
    app.apply_control(ControlEvent::Choice("mode", "pinned"), &mut host);
    let path = std::env::temp_dir().join(format!("ink-preview-{}.png", std::process::id()));
    app.export_png(&path, (640, 360), 2., false, Some(&host))
        .unwrap();
    let image = tessera_image::decode_file(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(image.dimensions(), (2560, 720));
    for offset in [0, 1280] {
        let pixel = |x: u32, y: u32| image.get_pixel(offset + x * 2, y * 2);
        let backdrop = pixel(10, 10);
        let white = [245, 250, 255, 255];
        assert_eq!(pixel(120, 60), white, "pen");
        assert_ne!(pixel(120, 90), white, "highlighter is translucent");
        assert_ne!(pixel(120, 90), backdrop, "highlighter is visible");
        assert_eq!(pixel(120, 120), white, "arrow");
        assert_eq!(pixel(120, 150), white, "rectangle edge");
        assert_eq!(pixel(120, 175), backdrop, "rectangle interior");
        assert_eq!(pixel(60, 30), backdrop, "no unscaled duplicate");
    }
    assert_eq!(ink(&host).mode(), InkMode::Pinned);
    assert_eq!(ink(&host).visible_strokes().count(), 4);
}
