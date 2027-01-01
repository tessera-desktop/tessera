//! Desktop session composition and application use cases.

use tessera_platform::Backend;
use tessera_platform::drm::DrmError;
use tessera_platform::host::{BackendKind, HardwareCursor, Host, HostError};

mod cursor;
mod runtime;

pub use runtime::run;

/// Persistent (level) input state carried across frames. Per-frame edges
/// (mouse pressed/released, scroll, text, key events) are *not* held here;
/// they are built fresh each frame from backend events and live only for the
/// iteration. This matches portico-ui's contract that the host owns edge derivation
/// (see the `portico_ui::Input` docstring) and mirrors window's wayland host
/// `drain_input` pattern. Keeping level state separate from per-frame edges
/// guarantees a press/release edge can never leak into the next frame and
/// trigger phantom clicks in immediate-mode widgets.
struct InputAccumulator {
    cursor: (f32, f32),
    mouse_down: [bool; 5],
    display_size: (f32, f32),
}

impl InputAccumulator {
    fn new(display_size: (f32, f32)) -> Self {
        // The first frame already evaluates hot zones before any pointer motion.
        Self {
            cursor: (display_size.0 * 0.5, display_size.1 * 0.5),
            mouse_down: [false; 5],
            display_size,
        }
    }

    // Linux BTN_LEFT..=BTN_EXTRA, in the same order as mouse_down.
    const BUTTONS: [portico_ui::MouseButton; 5] = [
        portico_ui::MouseButton::Left,
        portico_ui::MouseButton::Right,
        portico_ui::MouseButton::Middle,
        portico_ui::MouseButton::Back,
        portico_ui::MouseButton::Forward,
    ];

    fn update_button(&mut self, code: u32, down: bool) -> Option<portico_ui::MouseButton> {
        let index = code.checked_sub(0x110)? as usize;
        let button = *Self::BUTTONS.get(index)?;
        self.mouse_down[index] = down;
        Some(button)
    }
}

mod engine;
mod registry;

pub mod audio;
pub mod bluetooth;
mod host_command;
mod host_system;
pub mod network;

#[test]
fn startup_cursor_is_centered_in_logical_space() {
    let input = InputAccumulator::new((1280.0, 720.0));
    assert_eq!(input.cursor, (640.0, 360.0));
}

#[test]
fn chrome_button_levels_only_track_supported_linux_buttons() {
    let mut input = InputAccumulator::new((800.0, 600.0));
    for (index, button) in InputAccumulator::BUTTONS.into_iter().enumerate() {
        let code = 0x110 + index as u32;
        assert_eq!(input.update_button(code, true), Some(button));
        assert!(input.mouse_down[index]);
        assert_eq!(input.update_button(code, false), Some(button));
    }
    assert_eq!(input.update_button(0x10f, true), None);
    assert_eq!(input.update_button(0x115, true), None);
    assert_eq!(input.mouse_down, [false; 5]);
}
