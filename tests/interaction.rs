//! Render the same interaction on real Settings and Pivot surfaces. Compare
//! each wash over its own resting pixels so material and theme can differ.

use optics_gfx::{Canvas, CanvasPassOptions};
use portico_ui::{A11yRole, Color, Input, MouseButton, Ui};
use tessera_design::{CursorShape, Design, PointerState, interaction};
use tessera_desktop::app::{ApplicationTarget, Entry};
use tessera_desktop::settings::{Contrast, SettingsSnapshot};
use tessera_i18n::Localizer;
use tessera_settings::SettingsHost;
use tessera_shell::{Shell, component::AppCatalog};
use tessera_shell_pivot::Pivot;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

// Each SDK has its own release cadence. Compare the loaded libraries with
// their respective bindgen headers, including in a patched worktree.
#[test]
fn graphics_runtimes_match_their_bindings() {
    use optics_gfx::sys as gfx;
    use portico_ui::sys as ui;

    assert!(
        optics_gfx::version_check(
            gfx::OPTICS_GFX_VERSION_MAJOR,
            gfx::OPTICS_GFX_VERSION_MINOR,
            gfx::OPTICS_GFX_VERSION_PATCH,
        ),
        "loaded optics-gfx {}",
        optics_gfx::version()
    );
    assert!(
        portico_ui::version_check(
            ui::PORTICO_UI_VERSION_MAJOR as i32,
            ui::PORTICO_UI_VERSION_MINOR as i32,
            ui::PORTICO_UI_VERSION_PATCH as i32,
        ),
        "loaded portico-ui {}",
        portico_ui::version()
    );
}

fn sample(canvas: &mut Canvas, width: u32, x: u32, rows: [u32; 2]) -> TestResult<[Color; 2]> {
    let rgba = canvas.pixels().ok_or("missing CPU canvas pixels")?;
    Ok(rows.map(|y| {
        let i = ((y * width + x) * 4) as usize;
        assert_eq!(rgba[i + 3], 255);
        Color::rgb(rgba[i], rgba[i + 1], rgba[i + 2])
    }))
}

fn check_overlay(surface: &str, base: Color, tint: Color, actual: Color) {
    let expected = base.lerp(tint.with_alpha(255), f32::from(tint.a()) / 255.);
    // Allow the two 8-bit round trips through the CPU renderer.
    assert!(
        expected.r().abs_diff(actual.r()) <= 2
            && expected.g().abs_diff(actual.g()) <= 2
            && expected.b().abs_diff(actual.b()) <= 2,
        "{surface} over {:?} expected {:?}, got {:?}",
        base.components(),
        expected.components(),
        actual.components()
    );
    assert_ne!(actual, base);
}

fn settings(design: Design) -> TestResult {
    let mut host = SettingsHost::new(Some("input"));
    let mut settings = SettingsSnapshot::default();
    settings.preferences.color_scheme = design.scheme;
    settings.preferences.contrast = design.contrast;
    settings.preferences.reduced_motion = true;
    host.apply_snapshot(settings);
    let mut ui = Ui::headless()?;
    tessera_design::icons::install(&mut ui)?;
    interaction::configure_motion(&mut ui, host.reduced_motion());
    let loc = Localizer::new("en");
    let mut canvas = Canvas::new_cpu(960, 650, 1.)?;
    let size = (960., 650.);
    // Locate the actual sidebar rows after layout. Navigation order and
    // category spacing can change independently of pointer feedback.
    ui.frame(&Input::new(size, 1. / 60.), |f| host.render(f, size, &loc));
    let snapshot = ui.snapshot()?;
    ui.activate(&snapshot)?;
    let nodes = snapshot.accessibility_nodes();
    let row = |name: &str| {
        nodes
            .iter()
            .filter(|n| n.role == A11yRole::Button && n.name.as_deref() == Some(name))
            .min_by(|a, b| a.bounds.x.total_cmp(&b.bounds.x))
            .map(|n| n.bounds)
            .ok_or_else(|| format!("missing Settings row {name}"))
    };
    let input_row = row("Input")?;
    let display_row = row("Display")?;
    let current_y = input_row.y + input_row.h / 2.;
    let other_y = display_row.y + display_row.h / 2.;
    let cursor_x = input_row.x + input_row.w / 2.;
    // Sample the blank trailing edge, away from the label and icon.
    let sample_x = (input_row.x + input_row.w - 10.) as u32;
    let mut render = |y, pressed| {
        let mut input = Input::new(size, 1. / 60.);
        input.set_cursor(cursor_x, y);
        input.set_mouse_down(MouseButton::Left, pressed);
        input.set_mouse_pressed(MouseButton::Left, pressed);
        ui.frame(&input, |f| host.render(f, size, &loc));
        assert_eq!(ui.cursor_hint(), portico_ui::CursorHint::Default);
        let snap = ui.snapshot()?;
        ui.activate(&snap)?;
        let pass = canvas.begin_session(
            (),
            CanvasPassOptions {
                clear: Some(0xff000000),
                ..Default::default()
            },
        )?;
        // SAFETY: the CPU session remains live until submission completes.
        unsafe { snap.submit(pass.as_raw().cast())? };
        pass.end()?;
        sample(
            &mut canvas,
            size.0 as u32,
            sample_x,
            [current_y as u32, other_y as u32],
        )
    };
    render(0., false)?;
    let [current, base] = render(0., false)?;
    assert_eq!(render(current_y, false)?, [current, base]);
    let [still, hover] = render(other_y, false)?;
    assert_eq!(still, current);
    let [_, press] = render(other_y, true)?;
    check_overlay(
        "Settings current",
        base,
        design.interaction.current,
        current,
    );
    check_overlay(
        "Settings hover",
        base,
        design.interaction.row.tint(PointerState::Hover),
        hover,
    );
    check_overlay(
        "Settings press",
        base,
        design.interaction.row.tint(PointerState::Press),
        press,
    );
    assert_ne!(hover, press);
    Ok(())
}

fn pivot(design: Design) -> TestResult {
    let mut shell = Shell::headless()?;
    shell.set_design(design);
    shell.set_reduced_motion(true);
    shell.add(Box::new(Pivot::new()));
    let mut catalog = AppCatalog::default();
    for name in ["One", "Two", "Three"] {
        catalog.apps.push(Entry {
            target: ApplicationTarget::External,
            id: format!("{name}.desktop"),
            name: name.to_string(),
            ..Default::default()
        });
    }
    shell.set_app_catalog(catalog);
    shell.with_component_mut::<Pivot, _>(Pivot::open);
    let mut canvas = Canvas::new_cpu(640, 510, 1.)?;
    let size = (640., 510.);
    // Between title and shortcut on the first two 42 px app rows.
    let mut render = |y| {
        let mut input = Input::new(size, 1. / 60.);
        input.set_cursor(316., y);
        shell.mark_dirty();
        shell.prepare_frame(&input);
        assert_eq!(
            shell.cursor_shape_at(316., y, size),
            Some(CursorShape::Default)
        );
        let pass = canvas.begin_session(
            (),
            CanvasPassOptions {
                clear: Some(0xff202020),
                ..Default::default()
            },
        )?;
        // SAFETY: the CPU session remains live until submission completes.
        unsafe { shell.submit(pass.as_raw().cast())? };
        pass.end()?;
        sample(&mut canvas, size.0 as u32, 316, [160, 204])
    };
    render(160.)?;
    let [current, base] = render(160.)?;
    let [still, hover] = render(204.)?;
    assert_eq!(still, current);
    check_overlay("Pivot current", base, design.interaction.current, current);
    check_overlay(
        "Pivot hover",
        base,
        design.interaction.row.tint(PointerState::Hover),
        hover,
    );
    assert_eq!(render(160.)?, [current, base]);
    Ok(())
}

#[test]
fn shared_row_feedback_reaches_both_renderers_without_stacking() -> TestResult {
    for base in [Design::dark(), Design::light()] {
        for contrast in [Contrast::Normal, Contrast::High] {
            let design = base.with_contrast(contrast);
            settings(design)?;
            pivot(design)?;
        }
    }
    Ok(())
}
