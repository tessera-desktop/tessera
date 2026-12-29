//! The Dock's persistent state and the catalog projection it reads
//! (ADR-0297, ADR-0362). Pins and the standalone edge are local. An explicit
//! Dock binding owns its edge until the user removes that binding.

use std::path::PathBuf;

use tessera_desktop::app::Entry;
use tessera_desktop::dock::DockPosition;
use tessera_desktop::hot_zone::{HotZoneBinding, HotZoneSettings};
use tessera_shell::component::{AppCatalog, PinAction};
use tessera_shell_catalog::{
    IconCache, apply_pin_actions, materialize_pins_for_manual_edit, resolve_pinned,
};

use crate::dock_state::DockStateStore;

pub struct DockHost {
    store: DockStateStore,
    path: PathBuf,
    zones: HotZoneSettings,
    preview: bool,
    revision: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DockMove {
    Local,
    Request {
        revision: u64,
        bindings: Vec<HotZoneBinding>,
    },
    Restore,
}

impl DockHost {
    /// Load the dock state, seeding a first run from the configuration.
    /// A preview session (`TESSERA_PREVIEW`) keeps its state in a scratch
    /// directory so design review never touches the user's pins.
    pub fn load() -> DockHost {
        let config =
            tessera_config::default_path().and_then(|path| match tessera_config::load(&path) {
                Ok(config) => config,
                Err(error) => {
                    log::warn!("shell: configuration unreadable, using dock defaults: {error}");
                    None
                }
            });
        let zones = config
            .as_ref()
            .map(|config| HotZoneSettings {
                dock_position: config.dock.position,
                bindings: config
                    .hot_zones
                    .bindings
                    .as_ref()
                    .map(|_| config.hot_zones.resolve(config.dock.position).bindings),
            })
            .unwrap_or_default();
        let config = config.map(|config| config.dock).unwrap_or_default();
        let preview = std::env::var_os("TESSERA_PREVIEW").is_some();
        let path = if preview {
            std::env::temp_dir()
                .join(format!("tessera-shell-preview-{}", std::process::id()))
                .join("dock_state.json")
        } else {
            DockStateStore::default_path()
        };
        let store = DockStateStore::load_or_init(
            &path,
            &config.pinned,
            config.autopopulate,
            config.position,
        );
        DockHost {
            store,
            path,
            zones,
            preview,
            revision: None,
        }
    }

    pub fn position(&self) -> DockPosition {
        self.zones
            .explicit_dock_edge()
            .unwrap_or(self.store.position)
    }

    /// A revision crossing during a bound gesture invalidates that gesture,
    /// even if only the trigger or offset changed.
    pub fn sync_binding(&mut self, zones: &HotZoneSettings, revision: u64) -> bool {
        let bound = zones.explicit_dock_edge();
        let invalidate = self.zones.explicit_dock_edge() != bound
            || (bound.is_some() && self.revision != Some(revision));
        self.zones.clone_from(zones);
        self.revision = Some(revision);
        invalidate
    }

    /// The initial catalog pushed before the first asynchronous XDG scan
    /// completes: carries the preloaded built-in textures and the saved dock
    /// edge without resolving configured pins against an empty app list.
    pub fn builtin_catalog(&self, icons: &IconCache) -> AppCatalog {
        AppCatalog {
            apps: Vec::new(),
            pinned: Vec::new(),
            icons: icons.as_icon_set(),
            position: self.position(),
        }
    }

    /// The catalog the components read, with the dock's pins resolved
    /// against the discovered applications.
    pub fn catalog(&self, apps: &[Entry], icons: &IconCache) -> AppCatalog {
        AppCatalog {
            apps: apps.to_vec(),
            pinned: resolve_pinned(
                apps,
                &icons.map,
                &self.store.pinned,
                self.store.autopopulate,
            ),
            icons: icons.as_icon_set(),
            position: self.position(),
        }
    }

    /// Apply pin edits from the dock's menus. Returns whether anything
    /// changed.
    pub fn pin(&mut self, apps: &[Entry], icons: &IconCache, actions: &[PinAction]) -> bool {
        if actions.is_empty() {
            return false;
        }
        let materialized = materialize_pins_for_manual_edit(
            apps,
            &icons.map,
            &self.store.pinned,
            self.store.autopopulate,
        );
        let pinned = apply_pin_actions(apps, &materialized, actions);
        self.commit(pinned)
    }

    /// Install the order the user dragged the pins into.
    pub fn reorder(&mut self, pinned: Vec<String>) -> bool {
        self.commit(pinned)
    }

    /// Move the dock to the edge the user dragged it to.
    pub fn move_to(&mut self, position: DockPosition) -> DockMove {
        if self.position() == position {
            return DockMove::Restore;
        }
        if self.zones.explicit_dock_edge().is_some() {
            if !self.preview
                && let Some(revision) = self.revision
                && let Some(bindings) = self.zones.clone().into_dock_move(position)
            {
                return DockMove::Request { revision, bindings };
            }
            return DockMove::Restore;
        }
        self.store.position = position;
        self.save();
        DockMove::Local
    }

    /// Replace the pins with an explicit list; the user's edit ends any
    /// automatic population.
    fn commit(&mut self, pinned: Vec<String>) -> bool {
        let changed = self.store.pinned != pinned || self.store.autopopulate;
        self.store.pinned = pinned;
        self.store.autopopulate = false;
        if changed {
            self.save();
        }
        changed
    }

    fn save(&self) {
        if let Err(error) = self.store.save_to_path(&self.path) {
            log::warn!(
                "shell: dock state not saved to {}: {error}",
                self.path.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(dir: &std::path::Path) -> DockHost {
        DockHost {
            store: DockStateStore::default(),
            path: dir.join("dock_state.json"),
            zones: HotZoneSettings::default(),
            preview: false,
            revision: None,
        }
    }

    fn app(id: &str) -> Entry {
        Entry {
            id: id.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn pin_edits_persist_and_report_changes() {
        let dir = tempfile::tempdir().unwrap();
        let mut dock = host(dir.path());
        let apps = vec![app("org.example.Editor.desktop")];
        let icons = IconCache::empty();
        assert!(dock.pin(
            &apps,
            &icons,
            &[PinAction::Pin("org.example.Editor.desktop".into())]
        ));
        assert!(!dock.pin(
            &apps,
            &icons,
            &[PinAction::Pin("org.example.Editor.desktop".into())]
        ));
        let saved = DockStateStore::load_from_path(&dir.path().join("dock_state.json")).unwrap();
        assert_eq!(saved.pinned, vec!["org.example.Editor.desktop"]);
    }

    #[test]
    fn bound_edge_changes_only_on_snapshot_and_never_overwrites_the_local_fallback() {
        use DockPosition::*;
        let dir = tempfile::tempdir().unwrap();
        let mut dock = host(dir.path());
        use tessera_desktop::hot_zone::{HotZonePlace, HotZoneTarget};
        let bound = |edge| HotZoneSettings {
            dock_position: edge,
            bindings: Some(vec![HotZoneBinding::new(
                HotZonePlace::edge_center(edge),
                HotZoneTarget::Dock,
            )]),
        };
        dock.zones = bound(Left);
        assert_eq!(dock.move_to(Top), DockMove::Restore);
        assert!(dock.sync_binding(&bound(Left), 8));
        assert!(!dock.sync_binding(&bound(Left), 8));
        assert!(dock.sync_binding(&bound(Left), 9));
        dock.preview = true;
        assert_eq!(dock.move_to(Right), DockMove::Restore);
        dock.preview = false;
        assert_eq!(
            dock.move_to(Right),
            DockMove::Request {
                revision: 9,
                bindings: bound(Right).bindings.unwrap()
            }
        );
        assert_eq!(dock.position(), Left);
        assert_eq!(dock.builtin_catalog(&IconCache::empty()).position, Left);
        assert!(dock.sync_binding(&bound(Right), 10));
        assert_eq!(dock.catalog(&[], &IconCache::empty()).position, Right);
        assert!(!dock.path.exists());
        assert!(dock.sync_binding(&HotZoneSettings::default(), 11));
        assert_eq!(dock.position(), Bottom);
        assert!(!dock.sync_binding(&HotZoneSettings::default(), 12));
        assert_eq!(dock.move_to(Top), DockMove::Local);
        assert_eq!(
            DockStateStore::load_from_path(&dock.path).unwrap().position,
            Top
        );
    }

    #[test]
    fn moving_the_dock_keeps_its_pins() {
        let dir = tempfile::tempdir().unwrap();
        let mut dock = host(dir.path());
        assert!(dock.reorder(vec!["a.desktop".into(), "b.desktop".into()]));
        assert_eq!(dock.move_to(DockPosition::Left), DockMove::Local);
        assert_eq!(dock.move_to(DockPosition::Left), DockMove::Restore);
        let saved = DockStateStore::load_from_path(&dir.path().join("dock_state.json")).unwrap();
        assert_eq!(saved.position, DockPosition::Left);
        assert_eq!(saved.pinned, vec!["a.desktop", "b.desktop"]);
    }

    #[test]
    fn builtin_catalog_carries_position_without_apps_or_pins() {
        let dir = tempfile::tempdir().unwrap();
        let mut dock = host(dir.path());
        assert_eq!(dock.move_to(DockPosition::Right), DockMove::Local);
        let icons = IconCache::empty();
        let catalog = dock.builtin_catalog(&icons);
        assert!(catalog.apps.is_empty());
        assert!(catalog.pinned.is_empty());
        assert_eq!(catalog.position, DockPosition::Right);
    }
}
