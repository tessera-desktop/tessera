//! Shared headless test helpers for chrome component invariant testing.
//!
//! Kept in dev-only `tessera-shell-preview` so production `tessera-shell` carries
//! zero test-harness code while every component crate and host process shares
//! one authoritative implementation of the input-region and idle-convergence
//! assertions.

use tessera_desktop::workspace::WorkspaceSnapshot;
use tessera_shell::{Chrome, Input, Shell};

/// Activate the pending scene of a headless [`Shell`] without drawing to a GPU
/// canvas, mirroring the second half of [`Shell::submit`].
pub fn present(shell: &mut Shell) {
    shell
        .activate_scene()
        .unwrap_or_else(|err| panic!("activate prepared chrome scene failed: {err:?}"));
}

/// Construct a pointer-positioned [`Input`] snapshot for one headless frame.
#[must_use]
pub fn input_at(display: (f32, f32), dt: f32, cursor: (f32, f32)) -> Input {
    let mut input = Input::new(display, dt);
    input.set_cursor(cursor.0, cursor.1);
    input
}

/// Verify that every point where `component` captures the pointer lies inside
/// its declared [`Chrome::input_region`] (ADR-0297).
pub fn assert_input_region_covers_capture(component: &dyn Chrome, display: (f32, f32)) {
    let workspaces = WorkspaceSnapshot {
        outputs: Vec::new(),
    };
    let region = component.input_region(display, &[], &workspaces);
    let inside = |x: f32, y: f32| {
        region
            .iter()
            .any(|r| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h)
    };
    let mut y = 0.0;
    while y < display.1 {
        let mut x = 0.0;
        while x < display.0 {
            if component.captures_pointer(x, y, display, &[], &workspaces) {
                assert!(
                    inside(x, y),
                    "{} captures ({x}, {y}) outside its input region {region:?}",
                    component.chrome_name()
                );
            }
            x += 7.0;
        }
        y += 7.0;
    }
}

/// [INV-ARCH-192] Replay the actual retained display list without a
/// preparation tick. Rebuilding here could silently clear a stranded frame.
pub fn assert_clear_scene(label: &str, shell: &mut Shell, display: (f32, f32)) {
    assert!(
        !shell.requires_composition(),
        "{label} still owns composition"
    );
    assert!(
        shell
            .backdrop_bodies()
            .iter()
            .all(|body| body.opacity <= 0.0),
        "{label} left an active backdrop"
    );
    let width = (display.0 * shell.scale()).ceil() as u32;
    let height = (display.1 * shell.scale()).ceil() as u32;
    let mut canvas = optics_gfx::Canvas::new_cpu(width, height, 1.0)
        .unwrap_or_else(|err| panic!("{label} CPU canvas failed: {err:?}"));
    let pass = canvas
        .begin_session(
            (),
            optics_gfx::CanvasPassOptions {
                clear: Some(0),
                ..Default::default()
            },
        )
        .unwrap_or_else(|err| panic!("{label} begin transparent pass failed: {err:?}"));
    // SAFETY: pass stays open and owns the live CPU canvas until end.
    unsafe { shell.submit(pass.as_raw().cast()) }
        .unwrap_or_else(|err| panic!("{label} replay retained UI scene failed: {err:?}"));
    pass.end()
        .unwrap_or_else(|err| panic!("{label} finish CPU pass failed: {err:?}"));
    let pixels = canvas
        .pixels()
        .unwrap_or_else(|| panic!("{label} missing CPU canvas pixels"));
    for (y, row) in pixels.chunks_exact(width as usize * 4).enumerate() {
        if let Some(x) = row.chunks_exact(4).position(|p| p[3] != 0) {
            panic!(
                "[INV-ARCH-192] {label} relinquished composition with visible pixels at ({x}, {y})"
            );
        }
    }
}

fn idle(shell: &Shell, display: (f32, f32)) -> bool {
    !shell.is_dirty()
        && !shell.anim_pending()
        && !shell.damage_pending()
        && !shell.requires_composition()
        && shell.next_animation_deadline().is_none()
        && shell.input_region(display).is_empty()
}

/// Advance a headless [`Shell`] until it converges to zero animations, zero
/// pending damage, zero composition, zero scheduled wakeups, and an empty input
/// region within `max_frames`.
pub fn assert_converges_to_idle(
    label: &str,
    shell: &mut Shell,
    display: (f32, f32),
    cursor: (f32, f32),
    dt: f32,
    max_frames: usize,
) {
    let mut owned = shell.requires_composition();
    for _ in 0..max_frames {
        let step_dt = if shell.anim_pending() || shell.damage_pending() {
            dt
        } else if let Some(deadline) = shell.next_animation_deadline() {
            shell.mark_dirty();
            deadline.as_secs_f32().max(dt)
        } else if shell.is_dirty() {
            dt
        } else {
            break;
        };
        shell.prepare_frame(&input_at(display, step_dt, cursor));
        present(shell);
        if idle(shell, display) {
            break;
        }
        if owned && !shell.requires_composition() {
            assert_clear_scene(label, shell, display);
        }
        owned = shell.requires_composition();
    }
    if idle(shell, display) {
        assert_clear_scene(label, shell, display);
        return;
    }
    panic!(
        "{label} failed to converge to idle within {max_frames} frames: \
         anim_pending={}, damage_pending={}, requires_composition={}, \
         next_deadline={:?}, input_region={:?}",
        shell.anim_pending(),
        shell.damage_pending(),
        shell.requires_composition(),
        shell.next_animation_deadline(),
        shell.input_region(display),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_shell::component::{ChromeEvents, Localizer};

    struct Stranded;

    impl Chrome for Stranded {
        fn requires_composition(&self) -> bool {
            false
        }

        fn render(
            &mut self,
            frame: &mut portico_ui::Frame,
            _: &Input,
            _: &[tessera_desktop::window::Window],
            _: &WorkspaceSnapshot,
            _: &Localizer,
            _: &mut ChromeEvents,
        ) {
            frame.button("Still painted");
        }
    }

    #[test]
    #[should_panic(expected = "relinquished composition with visible pixels")]
    fn detects_stranded_pixels_after_activation_at_fractional_scale() {
        let mut shell = Shell::headless().unwrap();
        let display = (200.0, 120.0);
        shell.set_scale(1.5);
        shell.add(Box::new(Stranded));
        shell.prepare_frame(&Input::new(display, 0.016));
        present(&mut shell);
        assert_clear_scene("Stranded", &mut shell, display);
    }
}
