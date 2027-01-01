use super::*;

#[test]
fn ink_returns_to_idle_after_pinning_and_destruction() {
    use tessera_shell::Shell;
    use tessera_shell_preview::testing::{assert_converges_to_idle, input_at};
    let display = (960., 640.);
    let center = (480., 320.);
    let dt = 1. / 60.;
    let mut shell = Shell::headless().unwrap();
    shell.add(Box::new(Ink::new()));
    assert!(shell.idle_composition_violations().is_empty());
    shell.set_space_use(tessera_desktop::window::SpaceUse::Fullscreen);
    assert_eq!(
        shell.composition_requirements(display),
        tessera_shell::CompositionRequirements::default()
    );
    assert!(!shell.requires_composition());
    shell.with_component_mut::<Ink, _>(|ink| ink.apply(InkAction::Toggle));
    shell.prepare_frame(&input_at(display, dt, center));
    assert!(shell.requires_composition(), "Ink(editing) should compose");
    shell.with_component_mut::<Ink, _>(|ink| ink.apply(InkAction::Toggle));
    shell.prepare_frame(&input_at(display, dt, center));
    assert_eq!(shell.component::<Ink>().unwrap().mode(), InkMode::Pinned);
    assert_eq!(
        shell.composition_requirements(display),
        tessera_shell::CompositionRequirements::default(),
        "blank pinned Ink must release fullscreen presentation"
    );
    assert!(
        !shell.captures_pointer_at(center.0, center.1, display),
        "Ink(pinned) must pass pointer through"
    );
    assert_converges_to_idle("blank pinned Ink", &mut shell, display, center, dt, 10);
    shell.with_component_mut::<Ink, _>(|ink| ink.apply(InkAction::Destroy));
    assert_converges_to_idle("Ink", &mut shell, display, center, dt, 10);
}

#[test]
fn agent_ink_is_atomic_temporary_and_independent_of_manual_history() {
    let mut ink = Ink::new();
    let bounds = Rect::new(0, 0, 640, 480);
    let at = Point { x: 10, y: 20 };
    let color = InkColor::Sky;
    let note = InkMark::Text {
        at,
        color,
        text: "重点".into(),
    };
    let arrow = InkMark::Arrow {
        points: [at, Point { x: 60, y: 80 }],
        color,
    };
    ink.set_agent_marks(vec![note.clone(), arrow.clone()], bounds)
        .unwrap();
    assert_eq!(ink.mode(), InkMode::Pinned);
    assert!(ink.requires_composition() && ink.persistent_decoration());
    assert!(!ink.captures_keyboard());
    assert_eq!(ink.visible_strokes().next().unwrap().tool, InkTool::Arrow);
    assert_eq!(ink.agent_texts[0].text, "重点");
    assert!(ink.undo_stack.is_empty());
    let rev = ink.revision();
    assert!(
        ink.set_agent_marks(vec![note.clone(), arrow], Rect::new(0, 0, 30, 30))
            .is_err()
    );
    assert_eq!(ink.revision(), rev);
    assert_eq!(ink.visible_strokes().count(), 1);
    ink.set_agent_marks(vec![], bounds).unwrap();
    assert!(!ink.is_active());
    assert!(!ink.requires_composition());
    assert_ne!(ink.revision(), rev);
    ink.apply(InkAction::Toggle);
    assert!(ink.set_agent_marks(vec![note.clone()], bounds).is_err());
    ink.texts.push(InkText {
        position: (0.0, 0.0),
        color: PALETTE[0],
        text: "manual".into(),
    });
    ink.undo_stack.push(UndoEntry::Text);
    ink.apply(InkAction::Toggle);
    ink.set_agent_marks(vec![note], bounds).unwrap();
    ink.set_agent_marks(vec![], bounds).unwrap();
    assert_eq!(ink.mode(), InkMode::Pinned);
    assert_eq!(ink.texts[0].text, "manual");
    assert!(ink.requires_composition(), "a manual note remains visible");
    ink.undo();
    assert!(ink.texts.is_empty());
    assert!(!ink.requires_composition());
}

#[test]
fn three_state_lifecycle_preserves_marks_in_pinned_and_clear_keeps_canvas_alive() {
    let mut ann = Ink::new();
    let mut events = ChromeEvents::default();
    assert_eq!(ann.mode(), InkMode::Destroyed);
    assert!(!ann.requires_composition());
    assert!(!ann.captures_keyboard());

    // 1. Toggle creates and enters Editing mode.
    ann.apply(InkAction::Toggle);
    assert_eq!(ann.mode(), InkMode::Editing);
    assert!(ann.requires_composition());
    assert!(ann.captures_keyboard());

    // Add a stroke and a text note.
    ann.strokes.push(InkStroke {
        tool: InkTool::Pen,
        color: [245, 250, 255, 255],
        width: 3.0,
        points: vec![(10.0, 10.0), (50.0, 40.0)],
    });
    ann.bump_strokes();
    let rev_after_stroke = ann.revision();
    ann.texts.push(InkText {
        position: (100.0, 100.0),
        color: [245, 250, 255, 255],
        text: "Key point".into(),
    });

    // 2. Escape exits editing into Pinned (passthrough) — marks stay visible,
    //    input passes completely through to underlying windows.
    ann.key_char(
        &KeyChar {
            keysym: XKB_KEY_Escape,
            ch: None,
            mods: Mods::NONE,
        },
        &mut events,
    );
    assert_eq!(ann.mode(), InkMode::Pinned);
    assert!(ann.requires_composition());
    assert!(!ann.captures_keyboard());
    let workspaces = tessera_desktop::workspace::WorkspaceModel::new().snapshot();
    assert!(!ann.captures_pointer(200.0, 200.0, (1920.0, 1080.0), &[], &workspaces));
    assert_eq!(ann.visible_strokes().count(), 1);
    assert_eq!(ann.texts.len(), 1);

    // 3. Clear empties canvas content, bumps stroke_revision for damage,
    //    and does NOT destroy the canvas.
    ann.apply(InkAction::Clear);
    assert_eq!(ann.mode(), InkMode::Pinned);
    assert!(ann.is_active());
    assert!(!ann.requires_composition());
    assert!(!ann.persistent_decoration());
    assert!(ann.visible_strokes().next().is_none());
    assert!(ann.texts.is_empty());
    assert_ne!(ann.revision(), rev_after_stroke);

    // 4. Undo after Clear restores the cleared content and bumps revision.
    let rev_after_clear = ann.revision();
    ann.undo();
    assert!(ann.requires_composition() && ann.persistent_decoration());
    assert_eq!(ann.visible_strokes().count(), 1);
    assert_eq!(ann.texts.len(), 1);
    assert_ne!(ann.revision(), rev_after_clear);

    // 5. Destroy tears down the canvas completely and bumps revision so
    //    compositor damage clears the final stroke pixels.
    let rev_before_destroy = ann.revision();
    ann.apply(InkAction::Destroy);
    assert_eq!(ann.mode(), InkMode::Destroyed);
    assert!(!ann.requires_composition());
    assert!(ann.visible_strokes().next().is_none());
    assert!(ann.texts.is_empty());
    assert_ne!(ann.revision(), rev_before_destroy);
}

#[test]
fn stationary_or_incomplete_shape_does_not_keep_costing_frames() {
    let mut ink = Ink::new();
    ink.apply(InkAction::Toggle);
    ink.tool = InkTool::Rect;
    let mut input = Input::new((960., 640.), 1. / 120.);
    input.set_cursor(16., 20.);
    input.set_mouse_down(portico_ui::MouseButton::Left, true);
    ink.handle_pointer(&input);
    input.set_cursor(32., 100.);
    ink.handle_pointer(&input);
    assert_eq!(ink.visible_strokes().count(), 1);
    let revision = ink.revision();
    ink.handle_pointer(&input);
    assert_eq!(ink.revision(), revision, "stationary drag owes no damage");
    input.set_cursor(16., 100.);
    ink.handle_pointer(&input);
    assert_ne!(ink.revision(), revision, "erase the previous rectangle");
    assert!(ink.visible_strokes().next().is_none());
    ink.apply(InkAction::Toggle);
    assert_eq!(ink.mode(), InkMode::Pinned);
    assert!(!ink.requires_composition());
    assert!(ink.undo_stack.is_empty());
}

#[test]
fn text_tool_supports_ime_preedit_and_cjk_commit() {
    let mut ann = Ink::new();
    let mut events = ChromeEvents::default();
    ann.apply(InkAction::Toggle);
    ann.tool = InkTool::Text;
    ann.active_text = Some(ActiveTextDraft {
        position: (120.0, 200.0),
        color: PALETTE[0],
        field: TextField::default(),
    });

    // IME is enabled while an inline text draft is open.
    assert!(ann.text_input_state().is_some());

    // Commit CJK text through IME edit_text.
    ann.edit_text(
        TextEdit {
            commit: Some("架构重点".to_owned()),
            ..Default::default()
        },
        &mut events,
    );
    assert!(events.scene_changed);

    // Return commits the draft into persistent texts and disables IME.
    ann.key_char(
        &KeyChar {
            keysym: XKB_KEY_Return,
            ch: None,
            mods: Mods::NONE,
        },
        &mut events,
    );
    assert!(ann.text_input_state().is_none());
    assert_eq!(ann.texts.len(), 1);
    assert_eq!(ann.texts[0].text, "架构重点");
}

#[test]
fn stroke_logical_bounds_encloses_arrow_and_pen_extents() {
    let arrow = InkStroke {
        tool: InkTool::Arrow,
        color: PALETTE[1],
        width: 3.0,
        points: vec![(100.0, 200.0), (300.0, 250.0)],
    };
    let bounds = arrow.logical_bounds().expect("arrow bounds");
    assert!(bounds.origin.x <= 75);
    assert!(bounds.origin.y <= 175);
    assert!(bounds.origin.x + bounds.size.w >= 325);
    assert!(bounds.origin.y + bounds.size.h >= 275);
}

#[test]
fn long_strokes_and_many_short_ones_keep_their_last_segments() {
    let mut ink = Ink::new();
    ink.apply(InkAction::Toggle);
    let pen = |points| InkStroke {
        tool: InkTool::Pen,
        width: 3.,
        color: PALETTE[0],
        points,
    };
    for i in 0..80 {
        let y = (i * 4 + 2) as f32;
        ink.strokes.push(pen(vec![(2., y), (24., y)]));
    }
    ink.strokes
        .push(pen((0..2048).map(|x| (x as f32, 324.)).collect()));
    let mut canvas = optics_gfx::Canvas::new_cpu(2048, 332, 1.).unwrap();
    let pass = canvas
        .begin_session(
            (),
            optics_gfx::CanvasPassOptions {
                clear: Some(0),
                ..Default::default()
            },
        )
        .unwrap();
    ink.draw_strokes(&pass, 1.);
    pass.end().unwrap();
    let pixels = canvas.pixels().unwrap();
    let alpha = |x: usize, y: usize| pixels[(y * 2048 + x) * 4 + 3];
    assert_eq!(alpha(12, 318), 255, "last short stroke");
    assert_eq!(alpha(2040, 324), 255, "tail of the long stroke");
}
