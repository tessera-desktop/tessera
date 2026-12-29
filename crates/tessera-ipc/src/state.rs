//! Per-instance agent state: the recovery lock, the managed Interaction
//! Domain record, and owner-only capture files (ADR-0125).
//!
//! One directory holds every artifact for one agent instance and
//! authenticated subject. Holding the lock file's `flock` while managing a domain
//! prevents two processes sharing an instance and subject from
//! driving the same Interaction Domain; a crash releases the lock and the
//! recovery record lets the successor adopt the still-live Interaction
//! Domain.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tessera_authority::interaction_domain::InteractionDomainId;

const STATE_SCHEMA: u32 = 2;

/// Errors from state recovery and the managed Interaction Domain lifecycle.
#[derive(Debug)]
pub enum SessionError {
    AlreadyRunning(String),
    Ambiguous {
        label: String,
        interaction_domains: Vec<u64>,
    },
    InvalidState,
    UnexpectedResponse,
    Io(io::Error),
    Json(serde_json::Error),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRunning(scope) => {
                write!(f, "another agent process already owns scope {scope:?}")
            }
            Self::Ambiguous {
                label,
                interaction_domains,
            } => write!(
                f,
                "multiple live Agent Interaction Domains use label {label:?}: {interaction_domains:?}; choose a unique Interaction Domain label or revoke the stale Interaction Domains"
            ),
            Self::InvalidState => f.write_str(
                "Interaction Domain recovery record is invalid or from an unsupported schema",
            ),
            Self::UnexpectedResponse => {
                f.write_str("Tessera returned an unexpected Interaction Domain action response")
            }
            Self::Io(err) => write!(f, "Interaction Domain recovery I/O failed: {err}"),
            Self::Json(err) => {
                write!(
                    f,
                    "Interaction Domain recovery record could not be decoded: {err}"
                )
            }
        }
    }
}

impl std::error::Error for SessionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Json(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for SessionError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<serde_json::Error> for SessionError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

/// A filesystem-safe key for one agent instance scope: readable, short, and
/// collision-resistant so two scopes never share a lock or record file.
pub fn scope_key(scope: &str) -> String {
    let readable = scope
        .chars()
        .take(48)
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    // FNV-1a keeps lossy readable-name collisions from sharing a lock file.
    let hash = scope
        .as_bytes()
        .iter()
        .fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
    format!("{readable}-{hash:016x}")
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecoveryRecord {
    schema: u32,
    pub(crate) interaction_domain: u64,
    pub(crate) label: String,
    #[serde(default)]
    pub(crate) subject: String,
}

pub(crate) struct StateStore {
    /// Holding this descriptor holds the non-blocking advisory lock while this
    /// store is alive. It also prevents two processes sharing an instance
    /// and authenticated subject from driving the same Interaction Domain.
    _lock: File,
    state_path: PathBuf,
    temp_path: PathBuf,
    capture_path: PathBuf,
    capture_temp_path: PathBuf,
}

impl StateStore {
    pub(crate) fn acquire(dir: &Path, scope: &str) -> Result<Self, SessionError> {
        prepare_directory(dir)?;
        let key = scope_key(scope);
        let lock_path = dir.join(format!("{key}.lock"));
        let state_path = dir.join(format!("{key}.interaction_domain.json"));
        let temp_path = dir.join(format!(
            "{key}.interaction_domain.json.tmp-{}",
            std::process::id()
        ));
        let capture_path = dir.join(format!("{key}.capture.png"));
        let capture_temp_path = dir.join(format!("{key}.capture.png.tmp-{}", std::process::id()));
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&lock_path)?;
        match lock.try_lock() {
            Ok(()) => lock.set_permissions(fs::Permissions::from_mode(0o600))?,
            Err(fs::TryLockError::WouldBlock) => {
                return Err(SessionError::AlreadyRunning(scope.to_string()));
            }
            Err(fs::TryLockError::Error(error)) => return Err(error.into()),
        }
        let store = Self {
            _lock: lock,
            state_path,
            temp_path,
            capture_path,
            capture_temp_path,
        };
        // Older connectors used a scope-wide desktop image. The recovery
        // lock ensures none of them is still using that legacy file.
        store.clear_desktop_capture()?;
        Ok(store)
    }

    /// Atomic replacement makes the record safe to inspect without taking
    /// the writer's lock. It is only a hint until checked against live IPC.
    pub(crate) fn read(dir: &Path, scope: &str) -> Result<Option<RecoveryRecord>, SessionError> {
        let path = dir.join(format!("{}.interaction_domain.json", scope_key(scope)));
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let record: RecoveryRecord = serde_json::from_slice(&bytes)?;
        // Schema 1 keyed recovery only by a cosmetic label. It cannot prove
        // ownership and is deliberately ignored; the live snapshot may still
        // recover the Interaction Domain by its authenticated subject binding.
        if record.schema == 1 {
            return Ok(None);
        }
        if record.schema != STATE_SCHEMA
            || record.interaction_domain == 0
            || record.subject.is_empty()
        {
            return Err(SessionError::InvalidState);
        }
        Ok(Some(record))
    }

    pub(crate) fn write(
        &self,
        interaction_domain: InteractionDomainId,
        label: &str,
        subject: &str,
    ) -> Result<(), SessionError> {
        let bytes = serde_json::to_vec(&RecoveryRecord {
            schema: STATE_SCHEMA,
            interaction_domain: interaction_domain.0,
            label: label.to_string(),
            subject: subject.to_string(),
        })?;
        match fs::remove_file(&self.temp_path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&self.temp_path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&self.temp_path, &self.state_path)?;
        if let Some(parent) = self.state_path.parent() {
            File::open(parent)?.sync_all()?;
        }
        Ok(())
    }

    pub(crate) fn clear(&self) -> Result<(), SessionError> {
        remove_if_exists(&self.state_path)?;
        remove_if_exists(&self.capture_path)?;
        let (window, temp) = self.named_capture_paths("window");
        remove_if_exists(&window)?;
        remove_if_exists(&temp)?;
        self.clear_desktop_capture()?;
        if let Some(parent) = self.state_path.parent() {
            File::open(parent)?.sync_all()?;
        }
        Ok(())
    }

    pub(crate) fn clear_desktop_capture(&self) -> Result<(), SessionError> {
        let (path, temp) = self.named_capture_paths("desktop");
        remove_if_exists(&path)?;
        remove_if_exists(&temp)?;
        Ok(())
    }

    /// The sibling paths of one named capture kind. `name` is a fixed
    /// lowercase token ("window"): the legacy directed capture keeps
    /// `{key}.capture.png`, a named kind lands at `{key}.{name}-capture.png`.
    fn named_capture_paths(&self, name: &str) -> (PathBuf, PathBuf) {
        let base = self
            .capture_path
            .file_name()
            .and_then(|file| file.to_str())
            .and_then(|file| file.strip_suffix("capture.png"))
            .unwrap_or("tessera.");
        let path = self
            .capture_path
            .with_file_name(format!("{base}{name}-capture.png"));
        let temp = self.capture_temp_path.with_file_name(format!(
            "{base}{name}-capture.png.tmp-{}",
            std::process::id()
        ));
        (path, temp)
    }

    pub(crate) fn write_capture(&self, png: &[u8]) -> Result<PathBuf, SessionError> {
        Self::write_capture_at(&self.capture_path, &self.capture_temp_path, png)
    }

    #[cfg(test)]
    fn write_capture_named(&self, name: &str, png: &[u8]) -> Result<PathBuf, SessionError> {
        let (path, temp) = self.named_capture_paths(name);
        Self::write_capture_at(&path, &temp, png)
    }

    fn write_capture_at(
        path: &Path,
        temp_path: &Path,
        png: &[u8],
    ) -> Result<PathBuf, SessionError> {
        remove_if_exists(temp_path)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(temp_path)?;
        file.write_all(png)?;
        file.sync_all()?;
        fs::rename(temp_path, path)?;
        if let Some(parent) = path.parent() {
            File::open(parent)?.sync_all()?;
        }
        Ok(path.to_path_buf())
    }
}

fn prepare_directory(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

/// Physical captures are connection-local, independent of domain recovery.
/// Reserve a private directory only on first capture. Skip occupied slots
/// and clean leftovers from a crashed bridge when reusing its slot.
pub(crate) struct CaptureSlot {
    directory: PathBuf,
    _reservation: File,
}

impl CaptureSlot {
    pub(crate) fn reserve(dir: &Path, scope: &str) -> Result<Self, SessionError> {
        prepare_directory(dir)?;
        let key = scope_key(scope);
        let mut slot = 0_u64;
        loop {
            let directory = dir.join(format!("{key}.captures-{slot}"));
            match fs::DirBuilder::new().mode(0o700).create(&directory) {
                Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                    return Err(error.into());
                }
                _ => {}
            }
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(&directory)?;
            match file.try_lock() {
                Ok(()) => {
                    file.set_permissions(fs::Permissions::from_mode(0o700))?;
                    let captures = Self {
                        directory,
                        _reservation: file,
                    };
                    captures.clear()?;
                    return Ok(captures);
                }
                Err(fs::TryLockError::WouldBlock) => slot += 1,
                Err(fs::TryLockError::Error(error)) => return Err(error.into()),
            }
        }
    }

    pub(crate) fn write(&self, kind: &str, png: &[u8]) -> Result<PathBuf, SessionError> {
        StateStore::write_capture_at(
            &self.directory.join(format!("{kind}-capture.png")),
            &self.directory.join(format!("{kind}-capture.png.tmp")),
            png,
        )
    }

    pub(crate) fn clear_desktop(&self) -> Result<(), SessionError> {
        remove_if_exists(&self.directory.join("desktop-capture.png"))?;
        remove_if_exists(&self.directory.join("desktop-capture.png.tmp"))?;
        Ok(())
    }

    pub(crate) fn clear(&self) -> Result<(), SessionError> {
        self.clear_desktop()?;
        remove_if_exists(&self.directory.join("window-capture.png"))?;
        remove_if_exists(&self.directory.join("window-capture.png.tmp"))?;
        Ok(())
    }
}

impl Drop for CaptureSlot {
    fn drop(&mut self) {
        let _ = self.clear();
    }
}

fn remove_if_exists(path: &Path) -> Result<(), io::Error> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    #[test]
    fn scope_key_is_readable_but_collision_resistant() {
        assert_ne!(scope_key("a/b"), scope_key("a_b"));
        assert!(scope_key("fuji").starts_with("fuji-"));
    }

    #[test]
    fn compatibility_capture_is_owner_only_atomic_and_clearable() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let serial = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "tessera-ipc-client-state-{}-{serial}",
            std::process::id()
        ));
        let store = StateStore::acquire(&dir, "capture-test").expect("store");
        let path = store.write_capture(b"png").expect("capture");
        assert_eq!(fs::read(&path).expect("read"), b"png");
        assert_eq!(
            fs::metadata(&path).expect("metadata").permissions().mode() & 0o777,
            0o600
        );
        let window = store.write_capture_named("window", b"window").unwrap();
        let desktop = store.write_capture_named("desktop", b"desktop").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"png");
        assert_eq!(fs::read(&window).unwrap(), b"window");
        assert_eq!(fs::read(&desktop).unwrap(), b"desktop");
        assert!(StateStore::acquire(&dir, "capture-test").is_err());
        assert!(desktop.exists());
        drop(store);
        let store = StateStore::acquire(&dir, "capture-test").unwrap();
        assert!(!desktop.exists());
        assert!(path.exists() && window.exists());
        store
            .write_capture_named("desktop", b"new desktop")
            .unwrap();
        store.clear().expect("clear");
        assert!(!window.exists() && !desktop.exists());
        assert!(!path.exists());
        drop(store);
        fs::remove_dir_all(dir).expect("remove temp state");
    }
}
