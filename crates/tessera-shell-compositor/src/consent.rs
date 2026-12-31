//! Consent prompts have two keyboard actions. Reverse Tab also toggles them.
//! Shortcut modifiers must never silently move focus to an approval action.
use portico_ui::Rect;
use tessera_primitives::input::{KeyAction, KeyChar, Mods, XKB_KEY_ISO_Left_Tab, key_action};
use tessera_shell::component::Reserved;

pub(super) fn action(key: &KeyChar, presented: bool) -> KeyAction {
    let action = key_action(key.keysym, key.ch);
    if action == KeyAction::Escape {
        return action;
    }
    if !presented
        || key.mods.has(Mods::CTRL)
        || key.mods.has(Mods::SUPER)
        || key.mods.has(Mods::ALT)
    {
        return KeyAction::Ignore;
    }
    if key.keysym == XKB_KEY_ISO_Left_Tab {
        KeyAction::Tab
    } else {
        action
    }
}

// A dialog with clipped actions must not grant through an invisible keyboard target.
pub(super) fn fits(panel: Rect, display: (f32, f32), reserved: Reserved) -> bool {
    panel.x >= reserved.left.max(0) as f32
        && panel.y >= reserved.top.max(0) as f32
        && panel.x + panel.w <= display.0 - reserved.right.max(0) as f32
        && panel.y + panel.h <= display.1 - reserved.bottom.max(0) as f32
}

/// Keep at most the latest gesture across a redraw. A new press supersedes
/// any earlier pair. A duplicate release cannot retarget an existing one.
#[derive(Default)]
pub(super) struct PrimaryEdges {
    pub press: Option<(f32, f32)>,
    pub release: Option<(f32, f32)>,
}

impl PrimaryEdges {
    pub fn record(&mut self, at: (f32, f32), pressed: bool) {
        if pressed {
            self.press = Some(at);
            self.release = None;
        } else {
            self.release.get_or_insert(at);
        }
    }
}
