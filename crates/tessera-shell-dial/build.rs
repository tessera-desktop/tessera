#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Propagate the Portico and Optics library paths to this crate's test harness.

fn main() {
    optics_build::relay_rpaths(
        &["DEP_PORTICO_UI_RS_RPATHS", "DEP_OPTICS_GFX_RS_RPATHS"],
        false,
    );
}
