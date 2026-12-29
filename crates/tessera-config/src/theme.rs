//! Resolve theme references only at the configuration I/O boundary.
use super::*;

pub(super) fn path(config: &Path, name: &str) -> PathBuf {
    config.with_file_name("themes").join(format!("{name}.toml"))
}

pub(super) fn resolve(config: &Path, mut cfg: Config) -> Config {
    if let Some(name) = &cfg.appearance.theme {
        if let Some(theme) = tessera_theme::builtin(name) {
            cfg.appearance.resolved_theme = Some(theme);
        } else {
            let file = path(config, name);
            let source = read_config_text(&file);
            // Retired built-ins fall back only when the file is missing.
            // A user can still provide a real custom palette under either ID.
            if matches!(name.as_str(), "forest" | "ocean")
                && matches!(&source, Err(e) if e.kind() == std::io::ErrorKind::NotFound)
            {
                cfg.appearance.theme = None;
                return cfg;
            }
            match source
                .map_err(|e| e.to_string())
                .and_then(|text| tessera_theme::parse(&text))
            {
                Ok(theme) => cfg.appearance.resolved_theme = Some(theme),
                Err(error) => {
                    cfg.appearance.theme_error = Some(format!("{}: {error}", file.display()))
                }
            }
        }
    }
    cfg
}

impl Config {
    /// Preserve the last usable theme on a failed hot reload. The watcher
    /// continues tracking the requested file, including when it is missing.
    pub fn retain_theme_on_error(&mut self, previous: Option<&Self>) {
        if self.appearance.theme_error.is_some() {
            self.appearance.resolved_theme = previous.and_then(|c| c.appearance.resolved_theme);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tessera_theme::parse;
    const IRIS: &str = include_str!("../../tessera-theme/themes/iris.toml");
    const CLAY: &str = include_str!("../../tessera-theme/themes/clay.toml");

    #[test]
    fn reject_invalid_themes_before_publication() {
        for name in ["", "..", "../iris", "/tmp/test", "a/b", "iris.toml"] {
            assert!(
                Config::parse(&format!("schema_version=2\n[appearance]\ntheme={name:?}")).is_err()
            );
        }
        let dark = parse(IRIS).unwrap().dark;
        for invalid in [
            IRIS.replace(&dark.accent.to_hex(), "#a界ab"),
            IRIS.replace(&dark.accent.to_hex(), "#+1+2+3"),
            IRIS.replace(&dark.foreground.to_hex(), &dark.surface.to_hex()),
            IRIS.replace("foreground", "unknown_color"),
            IRIS.replace(&dark.background.to_hex(), "#FFFFFF"),
            IRIS.replace("[light]", "[other]"),
        ] {
            assert!(parse(&invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn retired_presets_use_default_unless_a_custom_file_exists() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        fs::create_dir(dir.path().join("themes")).unwrap();
        let store = ConfigStore::new(&config);
        for id in ["forest", "ocean"] {
            let source =
                format!("schema_version=2\n[appearance]\ntheme='{id}'\naccent_color='#123456'");
            fs::write(&config, &source).unwrap();
            let mut watcher = ReloadWatcher::at(&config);
            let cfg = store.load().unwrap().unwrap();
            assert_eq!(cfg.appearance.theme, None);
            assert_eq!(cfg.appearance.resolved_theme, None);
            assert_eq!(cfg.appearance.theme_error, None);
            assert_eq!(
                cfg.desktop_preferences().accent_color,
                Some(AccentColor::parse_hex("#123456").unwrap())
            );
            assert_eq!(fs::read_to_string(&config).unwrap(), source);

            let file = path(&config, id);
            fs::write(&file, IRIS).unwrap();
            assert!(watcher.changed(&config));
            let custom = store.load().unwrap().unwrap();
            assert_eq!(custom.appearance.theme.as_deref(), Some(id));
            assert_eq!(custom.appearance.resolved_theme, Some(parse(IRIS).unwrap()));
            fs::write(&file, "invalid").unwrap();
            assert!(
                store
                    .load()
                    .unwrap()
                    .unwrap()
                    .appearance
                    .theme_error
                    .is_some()
            );
        }
    }

    #[test]
    fn bundled_names_take_precedence_without_overwriting_custom_files() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        fs::create_dir(dir.path().join("themes")).unwrap();
        for (name, custom) in [("iris", CLAY), ("clay", IRIS)] {
            fs::write(
                &config,
                format!("schema_version=2\n[appearance]\ntheme='{name}'"),
            )
            .unwrap();
            let file = path(&config, name);
            fs::write(&file, custom).unwrap();
            let cfg = ConfigStore::new(&config).load().unwrap().unwrap();
            assert_eq!(cfg.appearance.resolved_theme, tessera_theme::builtin(name));
            assert_eq!(fs::read_to_string(file).unwrap(), custom);
        }
    }

    #[test]
    fn watcher_follows_replacements_and_recovers_from_invalid_edits() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        fs::write(&config, "schema_version=2\n[appearance]\ntheme='iris'").unwrap();
        let mut watcher = ReloadWatcher::at(&config);
        let store = ConfigStore::new(&config);
        assert_eq!(
            store.load().unwrap().unwrap().appearance.resolved_theme,
            Some(parse(IRIS).unwrap())
        );
        fs::write(&config, "schema_version=2\n[appearance]\ntheme='pine'").unwrap();
        assert!(watcher.changed(&config));
        fs::create_dir(dir.path().join("themes")).unwrap();
        let file = path(&config, "pine");
        fs::write(&file, IRIS).unwrap();
        assert!(watcher.changed(&config));
        assert!(!watcher.changed(&config));
        let mut prefs = store.load().unwrap().unwrap().desktop_preferences();
        assert_eq!(prefs.theme.as_deref(), Some("pine"));
        prefs.accent_color = Some(AccentColor::parse_hex("#ABCDEF").unwrap());
        let edit = ConfigEdit::SetDesktopPreferences {
            preferences: prefs.clone(),
        };
        assert_eq!(
            store.preview(edit.clone()).unwrap().desktop_preferences(),
            prefs
        );
        let commit = store.apply_snapshot(edit.clone()).unwrap();
        assert_eq!(commit.config.desktop_preferences(), prefs);
        let mut watcher = commit.watcher;
        assert!(watcher.is_current(&config));
        let original = commit.config;
        fs::write(&file, "invalid").unwrap();
        assert!(!watcher.is_current(&config));
        assert!(watcher.changed(&config));
        let mut broken = store.load().unwrap().unwrap();
        assert!(broken.appearance.theme_error.is_some());
        assert_eq!(broken.desktop_preferences(), prefs);
        broken.retain_theme_on_error(Some(&original));
        assert_eq!(
            broken.appearance.resolved_theme,
            original.appearance.resolved_theme
        );
        assert!(store.preview(edit).is_ok());
        let tmp = dir.path().join("new");
        fs::write(&tmp, CLAY).unwrap();
        fs::rename(tmp, &file).unwrap();
        assert!(watcher.changed(&config));
        assert_eq!(
            store.load().unwrap().unwrap().appearance.resolved_theme,
            Some(parse(CLAY).unwrap())
        );
        fs::write(&config, "schema_version=2\n[appearance]\ntheme='missing'").unwrap();
        assert!(watcher.changed(&config));
        assert!(
            store
                .load()
                .unwrap()
                .unwrap()
                .appearance
                .theme_error
                .is_some()
        );
        fs::write(&config, "schema_version=2").unwrap();
        assert!(watcher.changed(&config));
        fs::remove_file(file).unwrap();
        assert!(!watcher.changed(&config));
        assert_eq!(
            store.load().unwrap().unwrap().appearance.resolved_theme,
            None
        );
    }
}
