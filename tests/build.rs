//! Native test binaries use the same Optics search paths as the UI.

fn main() {
    #[cfg(feature = "native")]
    optics_build::relay_rpaths(&["DEP_OPTICS_UI_RS_RPATHS"], false);
}
