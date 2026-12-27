//! Local appearance resources are discovered before entering the event loop.
//! Page rendering, IPC updates and headless hosts do no filesystem I/O.
mod samples;
pub(crate) use samples::Samples;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tessera_i18n::Message;
use tessera_launch_services::{icons, ini::Ini};
use tessera_theme::ColorTheme;

pub(crate) struct Resources {
    pub fonts: Vec<String>,
    pub mono: Vec<String>,
    pub icons: Vec<String>,
    pub cursors: Vec<String>,
}

impl Default for Resources {
    fn default() -> Self {
        Self {
            fonts: vec!["Sans".into(), "Serif".into(), "Monospace".into()],
            mono: vec!["Monospace".into()],
            icons: vec![icons::DEFAULT_ICON_THEME.into()],
            cursors: vec![
                tessera_desktop::settings::DEFAULT_CURSOR_THEME.into(),
                "tessera-user-light".into(),
                "tessera-user-dark".into(),
            ],
        }
    }
}

impl Resources {
    pub fn discover(
        wake: tessera_wl_client::WakeSignal,
    ) -> (Self, tessera_wl_client::WakeReceiver<Samples>) {
        let (fonts, mono, sources) = font_families();
        let (tx, rx) = tessera_wl_client::wake_channel(wake);
        std::thread::spawn(move || {
            let _ = tx.send(sources.load());
        });
        let mut result = Self::default();
        if !fonts.is_empty() {
            result.fonts = fonts;
        }
        if !mono.is_empty() {
            result.mono = mono;
        }
        for name in discover_in(&icons::icon_search_bases(), icon_theme) {
            if !result.icons.contains(&name) {
                result.icons.push(name);
            }
        }
        for name in discover_in(&icons::cursor_search_bases(), cursor_theme) {
            if !result.cursors.contains(&name) {
                result.cursors.push(name);
            }
        }
        (result, rx)
    }
}

/// Fontconfig knows about user fonts, aliases and system font directories.
/// When unavailable the picker offers the generic font families.
fn font_families() -> (Vec<String>, Vec<String>, samples::Sources) {
    let Ok(output) = std::process::Command::new("fc-list")
        .args([
            "--format",
            "%{family[0]}\t%{spacing}\t%{weight}\t%{slant}\t%{index}\t%{file}\n",
        ])
        .output()
    else {
        return Default::default();
    };
    if !output.status.success() {
        return Default::default();
    }
    let mut sources = samples::Sources::default();
    let mut families = BTreeSet::from(["Sans".to_string(), "Serif".to_string()]);
    let mut mono = BTreeSet::from(["Monospace".to_string()]);
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Some((name, spacing)) = line.split_once('\t') else {
            continue;
        };
        if name.is_empty() || name.len() > 220 || name.chars().any(char::is_control) {
            continue;
        }
        let Some((spacing, face)) = spacing.split_once('\t') else {
            continue;
        };
        sources.consider(name, face);
        families.insert(name.to_owned());
        if matches!(spacing, "100" | "110") {
            mono.insert(name.to_owned());
        }
    }
    (
        families.into_iter().collect(),
        mono.into_iter().collect(),
        sources,
    )
}

fn discover_in(roots: &[PathBuf], usable: fn(&Path) -> Option<bool>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut names = Vec::new();
    for root in roots {
        let Ok(entries) = root.read_dir() else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.')
                || name.len() > 256
                || name.trim().is_empty()
                || name.chars().any(char::is_control)
                || !entry.path().is_dir()
                || seen.contains(&name)
            {
                continue;
            }
            if let Some(visible) = usable(&entry.path()) {
                seen.insert(name.clone());
                if visible {
                    names.push(name);
                }
            }
        }
    }
    names.sort_by_cached_key(|s| s.to_lowercase());
    names
}

fn icon_theme(path: &Path) -> Option<bool> {
    let index = path.join("index.theme");
    // An overlay can supply only images. Match the launcher's first
    // index.theme lookup across roots instead of masking the system index.
    if !index.is_file() {
        return None;
    }
    let Ok(ini) = Ini::load_from_file(index) else {
        return Some(false);
    };
    Some(ini.section(Some("Icon Theme")).is_some_and(|section| {
        !section
            .get("Hidden")
            .is_some_and(|s| s.eq_ignore_ascii_case("true"))
            && section.get("Directories").is_some_and(|s| !s.is_empty())
    }))
}

fn cursor_theme(path: &Path) -> Option<bool> {
    // Reserve agent artwork and aliases. The human cursor renderer consumes
    // vector documents and PNGs, not binary Xcursor sprites.
    if matches!(
        path.file_name().and_then(|s| s.to_str()),
        Some("tessera-ai-light" | "tessera-ai-dark" | "Tessera")
    ) {
        return Some(false);
    }
    let dir = path.join("cursors");
    Some(
        tessera_primitives::cursor_shape::xdg_names(1)
            .iter()
            .any(|key| {
                ["svg", "svgz", "png"]
                    .iter()
                    .any(|ext| dir.join(format!("{key}.{ext}")).is_file())
            }),
    )
}

pub(crate) type Palettes = BTreeMap<String, ColorTheme>;

fn palette_dir() -> std::io::Result<PathBuf> {
    super::config_base_dir()
        .map(|base| base.join("themes"))
        .ok_or_else(|| std::io::Error::other("no user configuration directory"))
}

pub(crate) fn palettes() -> Palettes {
    let Ok(entries) = palette_dir().and_then(std::fs::read_dir) else {
        return Palettes::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_stem()?.to_str()?;
            if path.extension()? != "toml"
                || !tessera_theme::valid_name(name)
                || tessera_theme::builtin(name).is_some()
                || !entry.file_type().ok()?.is_file()
                || entry.metadata().ok()?.len() > 1024 * 1024
            {
                return None;
            }
            let palette = tessera_theme::parse(&std::fs::read_to_string(&path).ok()?).ok()?;
            Some((name.to_owned(), palette))
        })
        .collect()
}

fn write_palette(dir: &Path, name: &str, contents: &str) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(contents.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(dir.join(format!("{name}.toml")))
        .map_err(|e| e.error)?;
    Ok(())
}

impl crate::SettingsHost {
    /// Drain a Save click after layout. Preview hosts never write user files.
    pub(crate) fn save_palette(&mut self) -> bool {
        let Some((name, palette)) = self.palette_request.take() else {
            return false;
        };
        self.palette_error = None;
        if !tessera_theme::valid_name(&name)
            || tessera_theme::builtin(&name).is_some()
            || self.palettes.contains_key(&name)
        {
            self.palette_error = Some(Message::PaletteNameError);
            return true;
        }
        let Ok(text) = tessera_theme::encode(palette) else {
            self.palette_error = Some(Message::PaletteInvalid);
            return true;
        };
        if !self.preview_only
            && let Err(err) = palette_dir().and_then(|dir| write_palette(&dir, &name, &text))
        {
            self.palette_error = Some(if err.kind() == std::io::ErrorKind::AlreadyExists {
                Message::PaletteNameError
            } else {
                Message::PaletteSaveError
            });
            log::warn!("saving palette: {err}");
            return true;
        }
        self.palettes.insert(name, palette);
        true
    }
}

#[test]
fn saved_palette_round_trips_and_never_overwrites_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let palette = tessera_theme::builtin("forest").unwrap();
    let text = tessera_theme::encode(palette).unwrap();
    write_palette(dir.path(), "pine", &text).unwrap();
    assert_eq!(
        write_palette(dir.path(), "pine", "invalid")
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(
        tessera_theme::parse(&std::fs::read_to_string(dir.path().join("pine.toml")).unwrap())
            .unwrap(),
        palette
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separates_themes_and_respects_precedence_and_reserved_names() {
        let tmp = tempfile::tempdir().unwrap();
        let roots = [tmp.path().join("home"), tmp.path().join("system")];
        for (i, name, hidden) in [
            (0, "Hidden", true),
            (1, "Hidden", false),
            (1, "Forest", false),
            (0, "Forest", false),
        ] {
            let dir = roots[i].join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("index.theme"),
                format!("[Icon Theme]\nDirectories=scalable/apps\nHidden={hidden}"),
            )
            .unwrap();
        }
        for (name, asset) in [
            ("Linen", "left_ptr.svg"),
            ("Plain", "default.png"),
            ("Binary", "default"),
            ("tessera-ai-dark", "default.svg"),
        ] {
            let dir = roots[0].join(name).join("cursors");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(asset), "").unwrap();
        }
        assert_eq!(discover_in(&roots, icon_theme), ["Forest"]);
        assert_eq!(discover_in(&roots, cursor_theme), ["Linen", "Plain"]);
    }
}
