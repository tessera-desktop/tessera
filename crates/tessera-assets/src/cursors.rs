//! Bundled cursor themes embedded directly into the binary.

use std::path::Path;

/// A statically embedded directory of `(relative_path, bytes)` sorted by path.
#[derive(Clone, Copy)]
pub struct EmbeddedDir(&'static [(&'static str, &'static [u8])]);

impl EmbeddedDir {
    /// Parse the embedded SVG directly. Only external themes need file
    /// discovery, decompression or bitmap overrides.
    #[must_use]
    pub fn cursor(&self, name: &str) -> Option<crate::VectorDocument> {
        crate::VectorDocument::parse(self.get_file(format!("cursors/{name}.svg"))?).ok()
    }

    /// Look up a file by its relative path inside the embedded directory.
    #[must_use]
    pub fn get_file(&self, path: impl AsRef<Path>) -> Option<&'static [u8]> {
        let needle = path.as_ref().to_str()?;
        self.0
            .binary_search_by_key(&needle, |(k, _)| *k)
            .ok()
            .map(|idx| self.0[idx].1)
    }
}

include!(concat!(env!("OUT_DIR"), "/embedded_cursors.rs"));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VectorDocument;

    fn document(theme: EmbeddedDir, path: &str) -> VectorDocument {
        let data = theme
            .get_file(path)
            .unwrap_or_else(|| panic!("missing {path}"));
        VectorDocument::parse(data).expect("valid bundled SVG")
    }

    fn coverage(doc: &VectorDocument, size: u32) -> Vec<u8> {
        let raster = doc.rasterize(size).expect("cursor rasterizes");
        raster
            .as_bgra()
            .chunks_exact(4)
            .map(|pixel| pixel[3])
            .collect()
    }

    #[test]
    fn bundled_art_is_vector_only_and_polarity_preserves_geometry() {
        for (light, dark, agent) in [(USER_LIGHT, USER_DARK, false), (AI_LIGHT, AI_DARK, true)] {
            assert_eq!(light.0.len(), dark.0.len());
            for &(path, _) in light.0 {
                if path == "index.theme" {
                    continue;
                }
                // A baked PNG would take precedence over the SVG in the Human loader.
                assert!(path.ends_with(".svg"), "{path}");
                let a = document(light, path);
                let b = document(dark, path);
                assert_eq!(a.hotspot(256), b.hotspot(256), "{path}");
                if agent {
                    assert_eq!(a.hotspot(256), (128, 128), "{path}");
                }
                let alpha = coverage(&a, 24);
                assert!(alpha.iter().any(|&v| v != 0), "{path}");
                assert_eq!(alpha, coverage(&b, 24), "{path}");
                if !agent {
                    // The same role can use either polarity. Distinguish seats
                    // by checking alpha alone, without relying on the accent.
                    assert_ne!(alpha, coverage(&document(AI_LIGHT, path), 24), "{path}");
                }
            }
        }
    }

    #[test]
    fn default_has_a_human_tip_and_an_open_agent_target() {
        for theme in [USER_DARK, USER_LIGHT, AI_DARK, AI_LIGHT] {
            let default = theme.get_file("cursors/default.svg").unwrap();
            for alias in ["left_ptr", "arrow", "top_left_arrow"] {
                assert_eq!(
                    theme.get_file(format!("cursors/{alias}.svg")),
                    Some(default)
                );
            }
        }
        let human = document(USER_LIGHT, "cursors/default.svg");
        let agent = document(AI_LIGHT, "cursors/default.svg");
        assert_eq!(human.hotspot(256), (64, 28));
        for size in [24, 32, 48] {
            let center = ((size / 2) * (size + 1)) as usize;
            assert_eq!(coverage(&agent, size)[center], 0);
            assert_ne!(coverage(&human, size)[center], 0);
        }
    }
}
