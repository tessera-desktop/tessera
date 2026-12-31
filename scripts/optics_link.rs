//! Give the selected Portico and Optics libraries precedence over system search paths
//! from unrelated native dependencies in the final session executables.

pub fn link_session() {
    let mut seen = std::collections::HashSet::new();
    for key in ["DEP_PORTICO_UI_LINK_PATHS", "DEP_OPTICS_GFX_LINK_PATHS"] {
        let paths = std::env::var(key).unwrap_or_else(|_| panic!("missing {key}"));
        for dir in paths.split(';').filter(|dir| !dir.is_empty()) {
            if seen.insert(dir.to_owned()) {
                println!("cargo::rustc-link-search=native={dir}");
            }
        }
    }
    optics_build::relay_rpaths(&["DEP_PORTICO_UI_RPATHS", "DEP_OPTICS_GFX_RPATHS"], false);
}
