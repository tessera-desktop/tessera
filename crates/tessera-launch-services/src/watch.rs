//! Event-driven XDG application catalog watcher (ADR-0354).
//!
//! Uses Linux `inotify` + `eventfd` + `poll(2)` directly over `libc` with zero
//! external watcher dependencies (ADR-0209). Watches:
//!
//! - Every XDG `<data_dir>/applications` tree (including real subdirectories,
//!   without following directory symlinks).
//! - Nearest existing ancestors of currently absent target directories, so a
//!   first-time `~/.local/share/applications` or `~/.local/share/flatpak`
//!   installation is noticed without a restart.
//! - Flatpak installation roots derived from `<root>/exports/share` entries,
//!   reacting to `.changed`, `.removed`, and `exports` mutations so in-place
//!   `flatpak update` symlink flips refresh immediately even when exported
//!   filenames do not change.
//! - Icon base roots, active + `hicolor` theme roots, and a bounded set of
//!   parent directories for currently resolved application icons.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::{CString, OsStr, OsString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::icons::{DEFAULT_ICON_THEME, ICON_EXTENSIONS, icon_search_bases, xdg_data_dirs};

/// Safety bound on subdirectories watched under XDG `applications/` trees.
const MAX_APPLICATIONS_SUBDIRS: usize = 64;
/// Safety bound on unique parent directories watched for resolved app icons.
const MAX_RESOLVED_ICON_DIRS: usize = 64;

/// Outcome of waiting on [`CatalogWatcher::wait`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchSignal {
    /// An explicit wakeup arrived via [`WatchWaker::wake`].
    Woken,
    /// One or more catalog-relevant filesystem events arrived.
    FilesystemChanged,
    /// Both an explicit wakeup and filesystem events arrived together.
    WokenAndChanged,
    /// The caller's timeout expired without either signal.
    Timeout,
}

impl WatchSignal {
    #[must_use]
    pub fn woken(self) -> bool {
        matches!(self, Self::Woken | Self::WokenAndChanged)
    }

    #[must_use]
    pub fn filesystem_changed(self) -> bool {
        matches!(self, Self::FilesystemChanged | Self::WokenAndChanged)
    }
}

/// Thread-safe handle that interrupts [`CatalogWatcher::wait`] immediately.
#[derive(Clone)]
pub struct WatchWaker {
    #[cfg(target_os = "linux")]
    fd: Arc<OwnedFd>,
    #[cfg(not(target_os = "linux"))]
    _phantom: (),
}

impl WatchWaker {
    /// Signal the paired [`CatalogWatcher`] to wake from [`CatalogWatcher::wait`].
    pub fn wake(&self) {
        #[cfg(target_os = "linux")]
        {
            let value = 1u64.to_ne_bytes();
            loop {
                // SAFETY: `self.fd` is a valid non-blocking eventfd and `value`
                // is an 8-byte stack buffer.
                let written =
                    unsafe { libc::write(self.fd.as_raw_fd(), value.as_ptr().cast(), value.len()) };
                if written >= 0 {
                    return;
                }
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                // `WouldBlock` means the eventfd counter is already saturated
                // (pending wakeup already queued).
                return;
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum WatchRule {
    /// Existing ancestor directory waiting for `child_name` to appear so we
    /// can step down toward a currently absent target directory.
    Ancestor { child_name: OsString },
    /// An `applications/` directory or real subdirectory within it.
    ApplicationsDir,
    /// A Flatpak installation root (`<root>` derived from `<root>/exports/share`).
    FlatpakRoot,
    /// Top-level icon base (`~/.icons`, `<data>/icons`, `/usr/share/pixmaps`).
    IconBase { active_theme: OsString },
    /// Theme root (`<base>/<theme>` or `<base>/hicolor`).
    IconThemeRoot,
    /// Parent directory of one or more currently resolved application icons.
    ResolvedIconDir,
}

#[cfg(target_os = "linux")]
impl WatchRule {
    fn inotify_mask(&self) -> u32 {
        match self {
            Self::Ancestor { .. } => {
                libc::IN_CREATE | libc::IN_MOVED_TO | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF
            }
            Self::ApplicationsDir
            | Self::FlatpakRoot
            | Self::IconBase { .. }
            | Self::IconThemeRoot
            | Self::ResolvedIconDir => {
                libc::IN_CREATE
                    | libc::IN_DELETE
                    | libc::IN_MOVED_TO
                    | libc::IN_MOVED_FROM
                    | libc::IN_CLOSE_WRITE
                    | libc::IN_ATTRIB
                    | libc::IN_DELETE_SELF
                    | libc::IN_MOVE_SELF
            }
        }
    }

    fn matches(&self, mask: u32, name: Option<&OsStr>) -> (bool, bool) {
        let self_lifecycle = mask & (libc::IN_DELETE_SELF | libc::IN_MOVE_SELF) != 0;
        if self_lifecycle {
            return (true, true);
        }
        let is_dir = mask & libc::IN_ISDIR != 0;
        match self {
            Self::Ancestor { child_name } => {
                if name.is_some_and(|n| n == child_name.as_os_str()) {
                    (true, true)
                } else {
                    (false, false)
                }
            }
            Self::ApplicationsDir => {
                if is_dir {
                    return (true, true);
                }
                let relevant = name.is_some_and(|n| {
                    n == OsStr::new("mimeinfo.cache") || has_ascii_extension(n, "desktop")
                });
                (relevant, false)
            }
            Self::FlatpakRoot => {
                let relevant = name.is_some_and(|n| {
                    n == OsStr::new(".changed")
                        || n == OsStr::new(".removed")
                        || n == OsStr::new("exports")
                });
                let reconcile = name.is_some_and(|n| n == OsStr::new("exports"));
                (relevant, reconcile)
            }
            Self::IconBase { active_theme } => {
                if is_dir {
                    let relevant = name.is_some_and(|n| {
                        n == active_theme.as_os_str() || n == OsStr::new(DEFAULT_ICON_THEME)
                    });
                    return (relevant, relevant);
                }
                let relevant = name.is_some_and(has_icon_extension);
                (relevant, false)
            }
            Self::IconThemeRoot => {
                if is_dir {
                    return (true, false);
                }
                let relevant = name.is_some_and(|n| {
                    n == OsStr::new("index.theme") || n == OsStr::new("icon-theme.cache")
                });
                (relevant, false)
            }
            Self::ResolvedIconDir => {
                if is_dir {
                    return (false, false);
                }
                let relevant = name.is_some_and(has_icon_extension);
                (relevant, false)
            }
        }
    }
}

#[cfg(target_os = "linux")]
struct WatchState {
    mask: u32,
    rules: Vec<WatchRule>,
}

/// Event-driven filesystem watcher for XDG desktop entries, Flatpak export
/// roots, and icon directories.
pub struct CatalogWatcher {
    #[cfg(target_os = "linux")]
    inotify_fd: Option<OwnedFd>,
    #[cfg(target_os = "linux")]
    wake_fd: Arc<OwnedFd>,
    data_dirs: Vec<PathBuf>,
    icon_bases: Vec<PathBuf>,
    icon_theme: String,
    resolved_icon_dirs: BTreeSet<PathBuf>,
    #[cfg(target_os = "linux")]
    watches_by_wd: HashMap<i32, WatchState>,
}

impl CatalogWatcher {
    /// Create a watcher targeting the host's current XDG data and icon bases.
    ///
    /// If `inotify` cannot be initialized (for example due to exhausted user
    /// watch instances), the watcher still succeeds in degraded mode with
    /// [`Self::is_event_driven`] returning `false` so callers can fall back to
    /// slow periodic polling.
    pub fn for_host() -> io::Result<(Self, WatchWaker)> {
        Self::new(xdg_data_dirs(), icon_search_bases())
    }

    /// Create a watcher targeting explicit XDG data directories and icon bases.
    pub fn new(
        data_dirs: Vec<PathBuf>,
        icon_bases: Vec<PathBuf>,
    ) -> io::Result<(Self, WatchWaker)> {
        #[cfg(target_os = "linux")]
        {
            let wake_raw = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
            if wake_raw < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `wake_raw` is a fresh open eventfd owned exclusively here.
            let wake_fd = Arc::new(unsafe { OwnedFd::from_raw_fd(wake_raw) });

            let inotify_raw = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
            let inotify_fd = if inotify_raw >= 0 {
                // SAFETY: `inotify_raw` is a fresh open inotify fd owned here.
                Some(unsafe { OwnedFd::from_raw_fd(inotify_raw) })
            } else {
                let err = io::Error::last_os_error();
                log::warn!(
                    "catalog watch: inotify unavailable ({err}); falling back to periodic polling"
                );
                None
            };

            let waker = WatchWaker {
                fd: Arc::clone(&wake_fd),
            };
            let mut watcher = Self {
                inotify_fd,
                wake_fd,
                data_dirs,
                icon_bases,
                icon_theme: DEFAULT_ICON_THEME.to_owned(),
                resolved_icon_dirs: BTreeSet::new(),
                watches_by_wd: HashMap::new(),
            };
            watcher.reconcile_watches();
            Ok((watcher, waker))
        }

        #[cfg(not(target_os = "linux"))]
        {
            let watcher = Self {
                data_dirs,
                icon_bases,
                icon_theme: DEFAULT_ICON_THEME.to_owned(),
                resolved_icon_dirs: BTreeSet::new(),
            };
            Ok((watcher, WatchWaker { _phantom: () }))
        }
    }

    /// Whether OS-native event-driven watching is active.
    #[must_use]
    pub fn is_event_driven(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.inotify_fd.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }

    /// Update the active icon theme whose root directories are watched.
    pub fn set_icon_theme(&mut self, theme: &str) {
        let next = if theme.is_empty() {
            DEFAULT_ICON_THEME
        } else {
            theme
        };
        if self.icon_theme != next {
            self.icon_theme = next.to_owned();
            self.reconcile_watches();
        }
    }

    /// Update the bounded set of parent directories for currently resolved
    /// application icons so in-place icon edits trigger a refresh without
    /// recursively watching every icon theme directory.
    pub fn set_resolved_icon_dirs(&mut self, dirs: impl IntoIterator<Item = PathBuf>) {
        let mut next = BTreeSet::new();
        for dir in dirs {
            if next.len() >= MAX_RESOLVED_ICON_DIRS {
                break;
            }
            if dir.is_absolute() {
                next.insert(dir);
            }
        }
        if self.resolved_icon_dirs != next {
            self.resolved_icon_dirs = next;
            self.reconcile_watches();
        }
    }

    /// Block until an explicit wakeup arrives, a catalog-relevant filesystem
    /// change occurs, or `timeout` elapses.
    ///
    /// Irrelevant filesystem noise in watched ancestor directories is filtered
    /// internally without waking the caller early.
    pub fn wait(&mut self, timeout: Option<Duration>) -> io::Result<WatchSignal> {
        #[cfg(target_os = "linux")]
        {
            let deadline = timeout.map(|d| Instant::now() + d);
            loop {
                let timeout_ms = match deadline {
                    None => -1,
                    Some(at) => {
                        let remaining = at.saturating_duration_since(Instant::now());
                        if remaining.is_zero() {
                            0
                        } else {
                            remaining.as_millis().clamp(1, i32::MAX as u128) as i32
                        }
                    }
                };

                let mut fds = [
                    libc::pollfd {
                        fd: self.wake_fd.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    },
                    libc::pollfd {
                        fd: self.inotify_fd.as_ref().map_or(-1, AsRawFd::as_raw_fd),
                        events: libc::POLLIN,
                        revents: 0,
                    },
                ];
                let nfds: libc::nfds_t = if self.inotify_fd.is_some() { 2 } else { 1 };

                // SAFETY: `fds` points to `nfds` valid `pollfd` descriptors.
                let ready = unsafe { libc::poll(fds.as_mut_ptr(), nfds, timeout_ms) };
                if ready < 0 {
                    let err = io::Error::last_os_error();
                    if err.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    return Err(err);
                }
                if ready == 0 {
                    return Ok(WatchSignal::Timeout);
                }

                let woken = if fds[0].revents & libc::POLLIN != 0 {
                    drain_eventfd(self.wake_fd.as_raw_fd());
                    true
                } else {
                    false
                };
                let changed = if nfds == 2 && fds[1].revents & libc::POLLIN != 0 {
                    self.drain_inotify_events()
                } else {
                    false
                };

                match (woken, changed) {
                    (true, true) => return Ok(WatchSignal::WokenAndChanged),
                    (true, false) => return Ok(WatchSignal::Woken),
                    (false, true) => return Ok(WatchSignal::FilesystemChanged),
                    (false, false) => {
                        if deadline.is_some_and(|at| Instant::now() >= at) {
                            return Ok(WatchSignal::Timeout);
                        }
                    }
                }
            }
        }

        #[cfg(not(target_os = "linux"))]
        {
            if let Some(d) = timeout {
                std::thread::sleep(d);
            }
            Ok(WatchSignal::Timeout)
        }
    }

    #[cfg(target_os = "linux")]
    fn reconcile_watches(&mut self) {
        let Some(fd) = self.inotify_fd.as_ref().map(AsRawFd::as_raw_fd) else {
            return;
        };
        let desired = self.desired_watches();
        let mut next_watches: HashMap<i32, WatchState> = HashMap::new();

        for (path, rules) in desired {
            let mut mask = 0u32;
            for rule in &rules {
                mask |= rule.inotify_mask();
            }
            let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
                continue;
            };
            // SAFETY: `fd` is a valid inotify fd and `c_path` is NUL-terminated.
            let wd = unsafe { libc::inotify_add_watch(fd, c_path.as_ptr(), mask) };
            if wd < 0 {
                log::debug!(
                    "catalog watch: failed to watch {}: {}",
                    path.display(),
                    io::Error::last_os_error()
                );
                continue;
            }
            match next_watches.get_mut(&wd) {
                Some(existing) => {
                    let combined = existing.mask | mask;
                    for rule in rules {
                        if !existing.rules.contains(&rule) {
                            existing.rules.push(rule);
                        }
                    }
                    if combined != existing.mask {
                        existing.mask = combined;
                        // Two desired paths resolved to the same inode; ensure
                        // the kernel watch carries the union of both masks.
                        let _ = unsafe { libc::inotify_add_watch(fd, c_path.as_ptr(), combined) };
                    }
                }
                None => {
                    next_watches.insert(wd, WatchState { mask, rules });
                }
            }
        }

        for old_wd in self.watches_by_wd.keys() {
            if !next_watches.contains_key(old_wd) {
                // SAFETY: `fd` is valid and `old_wd` was not reported `IN_IGNORED`.
                let _ = unsafe { libc::inotify_rm_watch(fd, *old_wd) };
            }
        }
        self.watches_by_wd = next_watches;
    }

    #[cfg(not(target_os = "linux"))]
    fn reconcile_watches(&mut self) {}

    #[cfg(target_os = "linux")]
    fn desired_watches(&self) -> BTreeMap<PathBuf, Vec<WatchRule>> {
        let mut desired: BTreeMap<PathBuf, Vec<WatchRule>> = BTreeMap::new();
        let mut app_subdirs = 0usize;

        for root in &self.data_dirs {
            let apps_dir = root.join("applications");
            add_target_or_ancestor(&mut desired, &apps_dir, WatchRule::ApplicationsDir);
            if apps_dir.is_dir() {
                collect_real_subdirs(
                    &apps_dir,
                    &mut desired,
                    &mut app_subdirs,
                    MAX_APPLICATIONS_SUBDIRS,
                );
            }
            if let Some(flatpak_root) = derive_flatpak_root(root) {
                add_target_or_ancestor(&mut desired, &flatpak_root, WatchRule::FlatpakRoot);
            }
        }

        let active_theme = OsString::from(&self.icon_theme);
        for base in &self.icon_bases {
            add_target_or_ancestor(
                &mut desired,
                base,
                WatchRule::IconBase {
                    active_theme: active_theme.clone(),
                },
            );
            if base.is_dir() {
                let active_dir = base.join(&self.icon_theme);
                if active_dir.is_dir() {
                    push_rule(&mut desired, active_dir, WatchRule::IconThemeRoot);
                }
                if self.icon_theme != DEFAULT_ICON_THEME {
                    let hicolor_dir = base.join(DEFAULT_ICON_THEME);
                    if hicolor_dir.is_dir() {
                        push_rule(&mut desired, hicolor_dir, WatchRule::IconThemeRoot);
                    }
                }
            }
        }

        for dir in &self.resolved_icon_dirs {
            if dir.is_dir() {
                push_rule(&mut desired, dir.clone(), WatchRule::ResolvedIconDir);
            }
        }

        desired
    }

    #[cfg(target_os = "linux")]
    fn drain_inotify_events(&mut self) -> bool {
        let Some(fd) = self.inotify_fd.as_ref().map(AsRawFd::as_raw_fd) else {
            return false;
        };

        #[repr(C, align(4))]
        struct AlignedBuf([u8; 8192]);

        let mut buf = AlignedBuf([0u8; 8192]);
        let mut changed = false;
        let mut needs_reconcile = false;
        let header_size = std::mem::size_of::<libc::inotify_event>();

        loop {
            // SAFETY: `fd` is a valid non-blocking inotify descriptor and `buf`
            // is an aligned stack buffer of 8192 bytes.
            let n = unsafe { libc::read(fd, buf.0.as_mut_ptr().cast(), buf.0.len()) };
            if n < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
            if n == 0 {
                break;
            }
            let total = n as usize;
            let mut offset = 0usize;
            while offset.saturating_add(header_size) <= total {
                // SAFETY: `offset + header_size <= total <= buf.0.len()`.
                let event = unsafe {
                    std::ptr::read_unaligned(
                        buf.0.as_ptr().add(offset).cast::<libc::inotify_event>(),
                    )
                };
                let name_len = event.len as usize;
                let Some(next_offset) = offset
                    .checked_add(header_size)
                    .and_then(|o| o.checked_add(name_len))
                else {
                    break;
                };
                if next_offset > total {
                    break;
                }
                let name = if name_len > 0 {
                    let raw = &buf.0[offset + header_size..next_offset];
                    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                    (end > 0).then(|| OsStr::from_bytes(&raw[..end]))
                } else {
                    None
                };
                offset = next_offset;

                if event.mask & libc::IN_Q_OVERFLOW != 0 {
                    log::debug!("catalog watch: inotify queue overflow; forcing rescan");
                    changed = true;
                    needs_reconcile = true;
                    continue;
                }
                if event.mask & libc::IN_IGNORED != 0 {
                    // Removing a watch via `inotify_rm_watch` during
                    // `reconcile_watches` also queues `IN_IGNORED` for the old
                    // descriptor. Only treat `IN_IGNORED` as a live change when
                    // the kernel dropped a descriptor we still believed active.
                    if self.watches_by_wd.remove(&event.wd).is_some() {
                        needs_reconcile = true;
                        changed = true;
                    }
                    continue;
                }
                if let Some(state) = self.watches_by_wd.get(&event.wd) {
                    for rule in &state.rules {
                        let (hit, reconcile) = rule.matches(event.mask, name);
                        changed |= hit;
                        needs_reconcile |= reconcile;
                    }
                }
            }
        }

        if needs_reconcile {
            self.reconcile_watches();
        }
        changed
    }
}

#[cfg(target_os = "linux")]
fn drain_eventfd(fd: i32) {
    let mut buf = [0u8; 8];
    loop {
        // SAFETY: `fd` is a valid non-blocking eventfd and `buf` is 8 bytes.
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n <= 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
    }
}

#[cfg(target_os = "linux")]
fn push_rule(desired: &mut BTreeMap<PathBuf, Vec<WatchRule>>, path: PathBuf, rule: WatchRule) {
    let entry = desired.entry(path).or_default();
    if !entry.contains(&rule) {
        entry.push(rule);
    }
}

#[cfg(target_os = "linux")]
fn add_target_or_ancestor(
    desired: &mut BTreeMap<PathBuf, Vec<WatchRule>>,
    target: &Path,
    rule: WatchRule,
) {
    if target.is_dir() {
        push_rule(desired, target.to_path_buf(), rule);
        return;
    }
    let mut cur = target;
    while let Some(parent) = cur.parent() {
        if parent.is_dir() {
            if let Some(child_name) = cur.file_name() {
                push_rule(
                    desired,
                    parent.to_path_buf(),
                    WatchRule::Ancestor {
                        child_name: child_name.to_os_string(),
                    },
                );
            }
            return;
        }
        cur = parent;
    }
}

#[cfg(target_os = "linux")]
fn collect_real_subdirs(
    dir: &Path,
    desired: &mut BTreeMap<PathBuf, Vec<WatchRule>>,
    count: &mut usize,
    limit: usize,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if *count >= limit {
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        // Never follow directory symlinks (parity with `entries::scan`).
        if ft.is_dir() {
            let path = entry.path();
            *count += 1;
            push_rule(desired, path.clone(), WatchRule::ApplicationsDir);
            collect_real_subdirs(&path, desired, count, limit);
        }
    }
}

/// Derive a Flatpak installation root from an exported XDG data directory
/// ending in `exports/share` (e.g. `/var/lib/flatpak/exports/share` ->
/// `/var/lib/flatpak`, `~/.local/share/flatpak/exports/share` ->
/// `~/.local/share/flatpak`).
pub fn derive_flatpak_root(data_dir: &Path) -> Option<PathBuf> {
    if data_dir.file_name() != Some(OsStr::new("share")) {
        return None;
    }
    let exports = data_dir.parent()?;
    if exports.file_name() != Some(OsStr::new("exports")) {
        return None;
    }
    exports.parent().map(Path::to_path_buf)
}

#[cfg(target_os = "linux")]
fn has_ascii_extension(name: &OsStr, expected: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case(expected))
}

#[cfg(target_os = "linux")]
fn has_icon_extension(name: &OsStr) -> bool {
    Path::new(name)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| {
            ICON_EXTENSIONS
                .iter()
                .any(|cand| ext.eq_ignore_ascii_case(cand))
        })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn derives_flatpak_root_only_from_exports_share() {
        assert_eq!(
            derive_flatpak_root(Path::new("/var/lib/flatpak/exports/share")),
            Some(PathBuf::from("/var/lib/flatpak"))
        );
        assert_eq!(
            derive_flatpak_root(Path::new("/home/u/.local/share/flatpak/exports/share")),
            Some(PathBuf::from("/home/u/.local/share/flatpak"))
        );
        assert_eq!(derive_flatpak_root(Path::new("/usr/share")), None);
        assert_eq!(derive_flatpak_root(Path::new("/home/u/.local/share")), None);
    }

    #[test]
    fn watches_desktop_create_modify_and_delete() {
        let tmp = tempfile::tempdir().unwrap();
        let apps = tmp.path().join("applications");
        fs::create_dir_all(&apps).unwrap();

        let (mut watcher, _waker) =
            CatalogWatcher::new(vec![tmp.path().to_path_buf()], Vec::new()).unwrap();
        assert!(watcher.is_event_driven());

        let file = apps.join("demo.desktop");
        fs::write(
            &file,
            "[Desktop Entry]\nType=Application\nName=Demo\nExec=demo\n",
        )
        .unwrap();
        assert_eq!(
            watcher.wait(Some(Duration::from_secs(1))).unwrap(),
            WatchSignal::FilesystemChanged
        );

        // Unrelated files (e.g. mimeapps.list) are ignored.
        fs::write(apps.join("mimeapps.list"), "[Default Applications]\n").unwrap();
        assert_eq!(
            watcher.wait(Some(Duration::from_millis(50))).unwrap(),
            WatchSignal::Timeout
        );

        // Removing the desktop entry triggers a change immediately.
        fs::remove_file(&file).unwrap();
        assert_eq!(
            watcher.wait(Some(Duration::from_secs(1))).unwrap(),
            WatchSignal::FilesystemChanged
        );
    }

    #[test]
    fn ancestor_watch_steps_down_into_first_time_flatpak_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let flatpak_export = tmp.path().join("flatpak/exports/share");

        // Neither `flatpak` nor `flatpak/exports/share/applications` exist yet.
        let (mut watcher, _waker) =
            CatalogWatcher::new(vec![flatpak_export.clone()], Vec::new()).unwrap();

        // Noise outside `flatpak` must not wake the watcher.
        fs::write(tmp.path().join("unrelated.txt"), "noise").unwrap();
        assert_eq!(
            watcher.wait(Some(Duration::from_millis(50))).unwrap(),
            WatchSignal::Timeout
        );

        // First-ever Flatpak install creates the directory chain and exports an app.
        let apps = flatpak_export.join("applications");
        fs::create_dir_all(&apps).unwrap();
        assert_eq!(
            watcher.wait(Some(Duration::from_secs(1))).unwrap(),
            WatchSignal::FilesystemChanged
        );

        // Subsequent in-place Flatpak update touches `<flatpak_root>/.changed`.
        fs::write(tmp.path().join("flatpak/.changed"), "").unwrap();
        assert_eq!(
            watcher.wait(Some(Duration::from_secs(1))).unwrap(),
            WatchSignal::FilesystemChanged
        );

        // Subsequent export symlink inside `applications/` is now directly watched.
        let target = tmp.path().join("flatpak/app/app.desktop");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "[Desktop Entry]\n").unwrap();
        symlink(&target, apps.join("com.example.App.desktop")).unwrap();
        assert_eq!(
            watcher.wait(Some(Duration::from_secs(1))).unwrap(),
            WatchSignal::FilesystemChanged
        );
    }

    #[test]
    fn waker_interrupts_blocking_wait_immediately() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut watcher, waker) =
            CatalogWatcher::new(vec![tmp.path().to_path_buf()], Vec::new()).unwrap();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            waker.wake();
        });
        let started = Instant::now();
        let signal = watcher.wait(Some(Duration::from_secs(5))).unwrap();
        handle.join().unwrap();
        assert_eq!(signal, WatchSignal::Woken);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn resolved_icon_dir_detects_in_place_icon_replacement() {
        let tmp = tempfile::tempdir().unwrap();
        let icon_dir = tmp.path().join("icons/hicolor/scalable/apps");
        fs::create_dir_all(&icon_dir).unwrap();

        let (mut watcher, _waker) = CatalogWatcher::new(
            vec![tmp.path().to_path_buf()],
            vec![tmp.path().join("icons")],
        )
        .unwrap();
        watcher.set_resolved_icon_dirs([icon_dir.clone()]);

        fs::write(icon_dir.join("com.example.App.svg"), "<svg/>").unwrap();
        assert_eq!(
            watcher.wait(Some(Duration::from_secs(1))).unwrap(),
            WatchSignal::FilesystemChanged
        );
    }

    #[test]
    fn pruning_watch_via_reconcile_does_not_trigger_spurious_wakeup() {
        let tmp = tempfile::tempdir().unwrap();
        let icon_dir = tmp.path().join("icons/hicolor/scalable/apps");
        fs::create_dir_all(&icon_dir).unwrap();

        let (mut watcher, _waker) = CatalogWatcher::new(
            vec![tmp.path().to_path_buf()],
            vec![tmp.path().join("icons")],
        )
        .unwrap();
        watcher.set_resolved_icon_dirs([icon_dir]);
        // Clearing resolved icon dirs calls `inotify_rm_watch`, which queues a
        // kernel `IN_IGNORED` event for the removed descriptor. That must not
        // wake callers with a spurious `FilesystemChanged`.
        watcher.set_resolved_icon_dirs(std::iter::empty());
        assert_eq!(
            watcher.wait(Some(Duration::from_millis(50))).unwrap(),
            WatchSignal::Timeout
        );
    }
}
