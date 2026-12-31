//! Native test binaries use the same graphics library search paths as the UI.

fn main() {
    #[cfg(feature = "native")]
    optics_build::relay_rpaths(&["DEP_PORTICO_UI_RS_RPATHS"], false);
}
