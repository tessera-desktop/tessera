//! Opaque theme inputs and semantic colors independent of rendering and I/O.
#![forbid(unsafe_code)]

mod definition;
mod model;
mod resolve;
pub use definition::valid_name;
pub use model::{ColorTheme, Rgb, ThemePalette};
pub use resolve::{Accent, Semantic, Variant};

// Only validated, fully typed constants enter the deployed binary.
include!(concat!(env!("OUT_DIR"), "/catalog.rs"));

impl Default for ColorTheme {
    fn default() -> Self {
        DEFAULT
    }
}

/// Validate a standalone file with the same schema as the build-time catalog.
pub fn parse(text: &str) -> Result<ColorTheme, String> {
    definition::decode(text, Some(DEFAULT))
}

pub fn builtin(name: &str) -> Option<ColorTheme> {
    BUILTINS
        .iter()
        .find(|(id, _)| *id == name)
        .map(|(_, palette)| *palette)
}

/// Write both variants, including semantic colors inherited from the source.
/// Use the file reader as the single authority on contrast and luminance.
pub fn encode(theme: ColorTheme) -> Result<String, String> {
    use std::fmt::Write;
    let mut text = String::from("schema_version = 1\n");
    for (variant, p) in [("dark", theme.dark), ("light", theme.light)] {
        writeln!(text, "\n[{variant}]").map_err(|e| e.to_string())?;
        for (key, value) in [
            ("accent", p.accent),
            ("background", p.background),
            ("surface", p.surface),
            ("foreground", p.foreground),
            ("danger", p.danger),
            ("warning", p.warning),
            ("success", p.success),
        ] {
            writeln!(text, "{key} = \"{}\"", value.to_hex()).map_err(|e| e.to_string())?;
        }
    }
    parse(&text)?;
    Ok(text)
}
