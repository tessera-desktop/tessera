//! The kit's controls: portico-ui widgets and patterns, themed from the
//! Settings tokens, with three guarantees.
//!
//! - **A real disabled state.** A control that cannot act right now stays
//!   visible and dimmed instead of disappearing, so a page's shape never
//!   depends on the hardware behind it.
//! - **An accessible name.** Controls carry no visible label of their own
//!   (the row they sit in does), so each one is named after its row through
//!   `portico_ui_a11y`, with the row's subtitle as its description.
//! - **Text-scale geometry.** Heights and widths that hold text grow with the
//!   accessibility text scale ([`Kit::scaled`]); portico-ui scales the text but
//!   deliberately not explicit geometry.

use std::ffi::CString;

use portico_ui::patterns::SegmentedControl;
use portico_ui::patterns::combobox::{ComboBox, ComboBoxItem};
use portico_ui::sys;
use portico_ui::{Frame, TextBuf};

use super::Kit;

/// A NUL-free C string. The kit's ids and localized labels never contain
/// interior NULs; one that did is truncated there rather than panicking in
/// the frame build.
fn c_string(text: &str) -> CString {
    let end = text.find('\0').unwrap_or(text.len());
    CString::new(&text[..end]).unwrap_or_default()
}

/// Name (and describe) the widget that was just built for assistive
/// technology. `value` is the current reading, when it is not already the
/// widget's own value.
pub(crate) fn describe(f: &mut Frame, name: &str, description: Option<&str>, value: Option<&str>) {
    let name = c_string(name);
    let description = description.filter(|text| !text.is_empty()).map(c_string);
    let value = value.map(c_string);
    let desc = sys::portico_ui_a11y_desc {
        role: sys::portico_ui_role::PORTICO_UI_ROLE_NONE,
        name: name.as_ptr(),
        value: value
            .as_ref()
            .map_or(std::ptr::null(), |value| value.as_ptr()),
        flags: 0,
        description: description
            .as_ref()
            .map_or(std::ptr::null(), |description| description.as_ptr()),
    };
    // SAFETY: the frame's ui is live for the build; portico-ui copies every
    // string into its frame arena before returning.
    unsafe { sys::portico_ui_a11y(f.as_raw(), &desc) };
}

/// The accessible identity of a control: its row's title and subtitle.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Name<'a> {
    pub title: &'a str,
    pub description: Option<&'a str>,
}

/// A switch with no visible label.
///
/// Portico owns the knob, focus and toggle animation.
pub(crate) fn switch(
    f: &mut Frame,
    kit: &Kit,
    id: &str,
    name: Name<'_>,
    value: &mut bool,
    disabled: bool,
) -> bool {
    let p = kit.palette;
    f.push_style(p.switch_style());
    let label = format!("##{id}");
    let before = *value;
    let (_, changed) = f.row().disabled(disabled).show(|f| {
        let changed = f.switch(&label, value);
        describe(f, name.title, name.description, None);
        changed
    });
    f.pop_style();
    if disabled {
        *value = before;
        return false;
    }
    changed
}

/// A horizontal slider over `range`, read out as `value_text`.
pub(crate) fn slider(
    f: &mut Frame,
    id: &str,
    name: Name<'_>,
    value_text: &str,
    value: &mut f32,
    range: (f32, f32),
    disabled: bool,
) -> bool {
    let label = format!("##{id}");
    let before = *value;
    let mut track = f.row().flex(1.0).disabled(disabled);
    if let Some(hint) = name.description {
        track = track.tooltip(hint);
    }
    let (_, changed) = track.show(|f| {
        f.flex(1.0);
        let changed = f.slider(&label, value, range.0, range.1);
        describe(f, name.title, name.description, Some(value_text));
        changed
    });
    if disabled {
        *value = before;
        return false;
    }
    changed
}

/// Theme and size an anchored search popup. Portico owns editing,
/// dismissal, list virtualization and the mapping to the source index.
pub(crate) fn search_choice(
    f: &mut Frame,
    kit: &Kit,
    combo: ComboBox,
    items: &[ComboBoxItem],
    selected: Option<usize>,
) -> Option<usize> {
    let mut index = selected.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1);
    let old = f.theme();
    let p = kit.palette();
    f.set_theme(
        old.with_surface_sunken(p.control)
            .with_surface_elevated(p.elevated)
            .with_fg(p.text),
    );
    let result = combo
        .height(kit.control_height())
        .item_height(kit.scaled(36.))
        .show(f, items, &mut index);
    f.set_theme(old);
    usize::try_from(index)
        .ok()
        .filter(|&i| result.changed && i < items.len())
}

/// A pop-up choice: portico-ui's combobox pattern, which owns the disclosure
/// semantics, the keyboard (arrows, Return/Space, Escape), click-outside
/// dismissal, and placement below the trigger. The kit only themes it.
///
/// The pattern names its disclosure after the current value and offers no
/// hook to name it after the setting; `portico_ui_a11y` cannot reach it
/// either, because the pattern's last node is internal (and while the menu is
/// open it is the last menu item, which an override would misname). Assistive
/// technology reads the row's title label immediately before the trigger.
pub(crate) fn choice(
    f: &mut Frame,
    kit: &Kit,
    id: &str,
    selected: &mut usize,
    items: &[&str],
    width: f32,
    disabled: bool,
) -> bool {
    if items.is_empty() {
        return false;
    }
    let p = kit.palette;
    let combo_items: Vec<ComboBoxItem> =
        items.iter().map(|&item| ComboBoxItem::new(item)).collect();
    let mut index = i32::try_from((*selected).min(items.len() - 1)).unwrap_or(0);
    let combo = ComboBox::new(id)
        .width(width)
        .height(kit.control_height())
        .item_height(kit.scaled(28.0))
        .popup_width(width);
    let original = f.theme();
    f.set_theme(
        original
            .with_surface_sunken(p.control)
            .with_surface_elevated(p.elevated)
            .with_fg(if disabled { p.text_tertiary } else { p.text }),
    );
    let (_, result) = f
        .row()
        .disabled(disabled)
        .show(|f| combo.show(f, &combo_items, &mut index));
    f.set_theme(original);
    if disabled || !result.changed {
        return false;
    }
    match usize::try_from(index) {
        Ok(index) if index < items.len() && index != *selected => {
            *selected = index;
            true
        }
        _ => false,
    }
}

/// The width a segmented control needs to show every label whole: equal
/// segments as wide as the widest label, at the current text scale.
pub(crate) fn segmented_width(f: &Frame, kit: &Kit, items: &[&str]) -> f32 {
    let m = super::metrics();
    let track_pad = 2.0;
    let widest = items
        .iter()
        .map(|item| kit.measure(f, item, kit.design.typography.body))
        .fold(0.0_f32, f32::max);
    let segment = (widest + 2.0 * m.space_sm + m.space_md)
        .max(kit.scaled(64.0))
        .ceil();
    let count = items.len().max(1) as f32;
    segment * count + track_pad * (count - 1.0) + 2.0 * track_pad
}

/// A segmented control `width` px wide: a neutral raised thumb on a sunken
/// track. Keep the outline for high contrast.
/// Each segment is a button named by its own label.
pub(crate) fn segmented(
    f: &mut Frame,
    kit: &Kit,
    id: &str,
    selected: &mut usize,
    items: &[&str],
    width: f32,
) -> bool {
    let p = kit.palette;
    let before = *selected;
    let original = f.theme();
    f.set_theme(p.segment_theme(original));
    f.push_style(p.interaction.segment_style());
    let height = kit.control_height();
    f.size_next(width, height);
    SegmentedControl::new(id)
        .height(height)
        .show_labels(f, items, selected);
    f.pop_style();
    f.set_theme(original);
    *selected != before
}

/// A single-line text field `width` px wide. Reports a change only when the
/// text changed: pressing Return in an untouched field is not an edit.
pub(crate) fn field(
    f: &mut Frame,
    kit: &Kit,
    id: &str,
    name: Name<'_>,
    buffer: &mut TextBuf,
    placeholder: Option<&str>,
    width: f32,
) -> bool {
    let mut builder = f
        .field(id, buffer)
        .style(kit.palette.interaction.field_style())
        .size(width, kit.control_height())
        .accept_tab(true)
        .select_all_on_focus(true);
    if let Some(placeholder) = placeholder {
        builder = builder.placeholder(placeholder);
    }
    let response = builder.show();
    describe(f, name.title, name.description, None);
    response.changed
}

/// A labelled push button, `primary` for the one affirmative action on a
/// surface.
pub(crate) fn button(f: &mut Frame, kit: &Kit, label: &str, primary: bool, disabled: bool) -> bool {
    f.action(label)
        .style(kit.palette.button_style(primary))
        .height(kit.control_height())
        .disabled(disabled)
        .show()
        .clicked
        && !disabled
}
