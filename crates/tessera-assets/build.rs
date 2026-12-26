#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Discover system `librsvg-2.0` + `cairo` and generate embedded cursor tables.

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    pkg_config::Config::new()
        .atleast_version("2.48")
        .probe("librsvg-2.0")
        .expect("librsvg-2.0 >= 2.48 development files are required to build tessera-assets");
    pkg_config::Config::new()
        .probe("cairo")
        .expect("cairo development files are required to build tessera-assets");

    generate_embedded_cursors();
}

fn generate_embedded_cursors() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let cursors_root = manifest_dir.join("assets/cursors");
    println!("cargo:rerun-if-changed={}", cursors_root.display());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    let themes = [
        ("USER_LIGHT", "tessera-user-light"),
        ("USER_DARK", "tessera-user-dark"),
        ("AI_LIGHT", "tessera-ai-light"),
        ("AI_DARK", "tessera-ai-dark"),
    ];

    let mut code = String::new();
    for (const_name, dir_name) in themes {
        let theme_root = cursors_root.join(dir_name);
        let mut files = vec![String::from("index.theme")];
        let sprites = theme_root.join("cursors");
        for entry in
            std::fs::read_dir(&sprites).unwrap_or_else(|e| panic!("{}: {e}", sprites.display()))
        {
            let entry = entry.expect("read cursor entry");
            let name = entry.file_name().into_string().expect("UTF-8 cursor name");
            assert!(
                name.ends_with(".svg"),
                "expected SVG in {dir_name}/cursors, found {name}"
            );
            files.push(format!("cursors/{name}"));
        }
        files.sort_unstable();
        assert!(
            files.iter().any(|name| name == "cursors/default.svg"),
            "missing default cursor in {dir_name}"
        );

        writeln!(
            code,
            "pub static {const_name}: EmbeddedDir = EmbeddedDir(&["
        )
        .unwrap();
        for rel in files {
            let path = theme_root.join(&rel);
            writeln!(code, "    ({rel:?}, include_bytes!({path:?})),").unwrap();
        }
        writeln!(code, "]);").unwrap();
    }

    std::fs::write(out_dir.join("embedded_cursors.rs"), code).expect("write embedded_cursors.rs");
}
