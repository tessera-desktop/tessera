//! Desktop application discovery, icon-theme lookup, process launching, and
//! system intent search for Tessera (ADR-0160).

pub mod entries;
pub mod icons;
pub mod ini;
pub mod launcher;
pub mod search;
pub mod watch;

// Top-level re-exports for unified application lifecycle consumption:
pub use entries::{
    AppsError, Entry, enumerate, enumerate_in, enumerate_in_with_icon_bases, enumerate_metadata,
    enumerate_with_theme, enumerate_with_theme_and_scale, expand_exec, expand_exec_tokens,
    parse_str, resolve_entry, resolve_entry_in,
};
pub use icons::{
    DEFAULT_ICON_SIZE, DEFAULT_ICON_THEME, ICON_EXTENSIONS, icon_search_bases, resolve_icon,
    resolve_icon_scaled, xdg_data_dirs,
};
pub use launcher::{
    InteractionDomainResourceLimits, InteractionDomainSandbox, LaunchOpts, LaunchSource,
    ManagedLaunch, launch, launch_managed, prepare_interaction_domain_host,
};
pub use search::{
    DesktopEntrySpec, IntentAction, IntentEngine, IntentItem, IntentKind, QueryMode, SystemCmd,
    eval_math,
};
pub use watch::{CatalogWatcher, WatchSignal, WatchWaker};
