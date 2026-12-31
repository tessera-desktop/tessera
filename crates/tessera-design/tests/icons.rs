#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Glyph registration against headless portico-ui contexts.

use portico_ui::sys::portico_ui_icon_id;
use portico_ui::{IconId, Ui};
use tessera_design::icons::{self, Glyph};

#[test]
fn install_assigns_the_same_ids_in_every_fresh_context() {
    let mut first = Ui::headless().expect("headless portico-ui context");
    icons::install(&mut first).expect("glyphs install into a fresh context");
    let wifi = Glyph::Wifi.id();
    assert_ne!(wifi, IconId::NONE);
    assert!(wifi.raw().0 >= portico_ui_icon_id::PORTICO_UI_ICON_BUILTIN_COUNT.0);

    let mut second = Ui::headless().expect("headless portico-ui context");
    icons::install(&mut second).expect("a second fresh context assigns identical ids");
    assert_eq!(Glyph::Wifi.id(), wifi);
}

#[test]
fn install_reports_a_context_that_already_registered_icons() {
    let mut reference = Ui::headless().expect("headless portico-ui context");
    icons::install(&mut reference).expect("reference install");

    let mut dirty = Ui::headless().expect("headless portico-ui context");
    let stray =
        portico_ui::VectorIcon::new().stroke(portico_ui::IconPath::new().circle(12.0, 12.0, 4.0));
    dirty.register_icon(&stray).expect("stray icon");
    assert!(matches!(
        icons::install(&mut dirty),
        Err(icons::InstallError::Diverged { .. })
    ));
}
