//! The built-in module set, in stable sidebar order.

use crate::module::ModuleRegistry;
use crate::modules::{
    AccessibilityModule, AppearanceModule, DisplayModule, DockModule, HotZonesModule, InputModule,
    PowerModule, PrivacyModule, ShortcutsModule, SoundModule, UsersModule,
};

/// Construct the built-in module set in stable navigation order.
pub fn builtin_modules() -> ModuleRegistry {
    with_device(crate::app::device::Device::default())
}

/// Canonical page names for both command-line help screens.
pub fn page_names() -> String {
    builtin_modules()
        .metadata()
        .map(|module| module.id.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn with_device(device: crate::app::device::Device) -> ModuleRegistry {
    with_local_data(device, PrivacyModule::empty(), Default::default())
}

pub(crate) fn with_local_data(
    device: crate::app::device::Device,
    privacy: PrivacyModule,
    resources: crate::app::appearance::Resources,
) -> ModuleRegistry {
    let mut modules = ModuleRegistry::default();
    modules.register(AppearanceModule::with_resources(resources));
    modules.register(DockModule::new());
    modules.register(HotZonesModule::default());
    modules.register(ShortcutsModule::default());
    modules.register(SoundModule::default());
    modules.register(DisplayModule::new());
    modules.register(InputModule::new());
    modules.register(PowerModule::new());
    modules.register(AccessibilityModule::new());
    modules.register(UsersModule::default());
    modules.register(privacy);
    modules.register(crate::modules::AboutModule(device));
    modules
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::module::{ModuleCategory, ModuleId};

    #[test]
    fn built_in_modules_have_stable_routes() {
        let modules = builtin_modules();
        let expected = vec![
            "appearance",
            "dock",
            "hot-zones",
            "shortcuts",
            "sound",
            "display",
            "input",
            "power",
            "accessibility",
            "users",
            "privacy",
            "about",
        ];
        assert_eq!(
            modules
                .metadata()
                .map(|module| module.id.as_str())
                .collect::<Vec<_>>(),
            expected
        );
    }

    #[test]
    fn every_built_in_registration_is_accepted() {
        // `register` refuses duplicates instead of panicking; the built-in set
        // must never trip that refusal.
        let modules = builtin_modules();
        let ids: HashSet<_> = modules.metadata().map(|module| module.id).collect();
        assert_eq!(ids.len(), modules.len());
        assert_eq!(modules.len(), 12);
    }

    #[test]
    fn a_duplicate_registration_is_refused_not_shadowing() {
        let mut modules = builtin_modules();
        let before = modules.len();
        assert!(!modules.register(DisplayModule::new()));
        assert_eq!(modules.len(), before);
    }

    #[test]
    fn deep_links_resolve_case_insensitively() {
        let modules = builtin_modules();
        assert_eq!(modules.resolve("Wallpaper"), modules.resolve("appearance"));
        assert_eq!(modules.resolve("Display"), Some(ModuleId::new("display")));
        assert_eq!(modules.resolve(" window-rules "), None);
        assert_eq!(modules.resolve("nonexistent"), None);
    }

    #[test]
    fn navigation_symbols_are_distinct() {
        let mut symbols = HashSet::new();
        for module in builtin_modules().metadata() {
            assert!(
                symbols.insert(module.icon),
                "duplicate symbol for {:?}",
                module.id
            );
        }
    }

    #[test]
    fn sidebar_groups_follow_the_same_order_as_the_compact_menu() {
        let modules = builtin_modules();
        let mut groups: Vec<_> = modules.metadata().map(|m| m.category).collect();
        groups.dedup();
        assert_eq!(groups, ModuleCategory::ALL);
    }
}
