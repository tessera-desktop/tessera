//! Client and supervisor for the out-of-process network service (ADR-0242, ADR-0364).
//!
//! The compositor never opens Kestrel or NetworkManager. It owns one supervised
//! `tessera-networkd` process, speaks its control protocol over a per-user Unix
//! socket, and publishes the service's backend-neutral [`NetworkSnapshot`].
//! Chrome therefore renders the service's facts, not a local guess.
//!
//! Both the reader thread (blocking `read(2)`) and the command/supervision loop
//! (blocking `Condvar` mailbox) perform zero idle polling wakeups
//! (`[INV-RADIO-ZERO-IDLE-WAKEUP]`). This module deliberately has no D-Bus
//! dependency: the only system service connection in the tree is in
//! `tessera-network-system`, which is a sibling process and never a library of
//! the compositor.

use std::collections::VecDeque;
use std::net::Shutdown;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use tessera_network::protocol::{self, Event, Request};
use tessera_network::{BackendChoice, BackendKind, NetworkSnapshot};

/// How long the client waits before trying a missing service again.
const RECONNECT_DELAY: Duration = Duration::from_secs(1);
/// Backoff after the daemon exits on its own.
const RESTART_BACKOFF: Duration = Duration::from_secs(2);
/// Bounded wait for a freshly spawned daemon to bind its socket.
const SPAWN_CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const SPAWN_CONNECT_POLL: Duration = Duration::from_millis(25);
/// Grace period for `tessera-networkd` to handle `Request::Shutdown` and
/// unlink its socket before falling back to `SIGKILL`.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);

/// The backend the compositor asks the service to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkServiceBackend {
    /// The persistent `[network] backend` choice.
    Config(BackendChoice),
    /// The deterministic preview/test backend. Never reachable from TOML.
    Mock,
}

impl NetworkServiceBackend {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Config(choice) => choice.as_str(),
            Self::Mock => "mock",
        }
    }
}

impl Default for NetworkServiceBackend {
    fn default() -> Self {
        Self::Config(BackendChoice::Auto)
    }
}

/// The `[network]` configuration handed to the service on spawn.
#[derive(Debug, Clone, Default)]
pub struct NetworkServiceOptions {
    pub backend: NetworkServiceBackend,
}

const NETWORK_COMMAND_QUEUE_CAPACITY: usize = 64;

struct MailboxState {
    queue: VecDeque<Request>,
    closed: bool,
    disconnect_reason: Option<String>,
}

struct ClientMailbox {
    state: Mutex<MailboxState>,
    wake: Condvar,
    capacity: usize,
}

enum NextInput {
    Command(Request),
    Disconnected(String),
    Closed,
}

impl ClientMailbox {
    fn new(capacity: usize) -> Self {
        Self {
            state: Mutex::new(MailboxState {
                queue: VecDeque::new(),
                closed: false,
                disconnect_reason: None,
            }),
            wake: Condvar::new(),
            capacity,
        }
    }

    fn try_send(&self, request: Request) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.closed && state.queue.len() < self.capacity {
            state.queue.push_back(request);
            self.wake.notify_one();
        }
    }

    fn clear_disconnect(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.disconnect_reason = None;
    }

    fn notify_disconnect(&self, reason: String) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.disconnect_reason.get_or_insert(reason);
        self.wake.notify_one();
    }

    fn close(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.closed = true;
        self.wake.notify_all();
    }

    fn wait_next(&self) -> NextInput {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(reason) = state.disconnect_reason.take() {
                return NextInput::Disconnected(reason);
            }
            if let Some(command) = state.queue.pop_front() {
                return NextInput::Command(command);
            }
            if state.closed {
                return NextInput::Closed;
            }
            state = self.wake.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn drain_queued(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        // Dropping each queued Request runs `Request::Drop`, zeroizing any
        // staged Wi-Fi passphrase.
        state.queue.clear();
    }

    fn sleep_or_closed(&self, delay: Duration) -> bool {
        let deadline = Instant::now() + delay;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if state.closed {
                return true;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            let (next, _) = self
                .wake
                .wait_timeout(state, remaining)
                .unwrap_or_else(|e| e.into_inner());
            state = next;
        }
    }
}

struct MailboxSender(Arc<ClientMailbox>);

impl Drop for MailboxSender {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// Non-blocking handle to the network service.
pub struct NetworkHandle {
    sender: Arc<MailboxSender>,
    snapshot: Arc<Mutex<NetworkSnapshot>>,
    revision: Arc<std::sync::atomic::AtomicU64>,
}

impl NetworkHandle {
    /// Start the service and its client from the `[network]` configuration.
    pub fn spawn_auto(options: NetworkServiceOptions) -> Self {
        let socket = protocol::default_socket_path();
        let snapshot = Arc::new(Mutex::new(NetworkSnapshot::unavailable(
            BackendKind::Unavailable,
            "the network service is not reachable",
        )));
        let revision = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let mailbox = Arc::new(ClientMailbox::new(NETWORK_COMMAND_QUEUE_CAPACITY));
        let thread_snapshot = snapshot.clone();
        let thread_revision = revision.clone();
        let thread_mailbox = mailbox.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("tessera-network".into())
            .spawn(move || {
                // Background network client: de-prioritized off the frame CPU.
                crate::runtime::sched::mark_background();
                run_client(
                    socket,
                    options,
                    thread_snapshot,
                    thread_revision,
                    thread_mailbox,
                );
            })
        {
            log::error!("failed to spawn the network service client: {error}");
        }
        Self {
            sender: Arc::new(MailboxSender(mailbox)),
            snapshot,
            revision,
        }
    }

    /// Monotonic revision bumped whenever the background client publishes a
    /// new snapshot. Lock-free so the frame thread avoids mutex contention and
    /// cloning when nothing changed.
    pub fn revision(&self) -> u64 {
        self.revision.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Try reading the latest service snapshot without blocking the frame
    /// thread on the `nice +10` background worker (avoids priority inversion).
    pub fn try_snapshot(&self) -> Option<NetworkSnapshot> {
        self.snapshot
            .try_lock()
            .ok()
            .map(|snapshot| snapshot.clone())
    }

    /// The latest service snapshot, without blocking.
    pub fn snapshot(&self) -> NetworkSnapshot {
        self.snapshot
            .lock()
            .map(|snapshot| snapshot.clone())
            .unwrap_or_default()
    }

    pub fn request_scan(&self) {
        self.sender.0.try_send(Request::ScanWifi);
    }

    pub fn connect(&self, ssid: String, passphrase: Option<String>) {
        self.sender
            .0
            .try_send(Request::ConnectWifi { ssid, passphrase });
    }

    pub fn disconnect(&self) {
        self.sender.0.try_send(Request::DisconnectWifi);
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.sender.0.try_send(Request::SetWifiEnabled { enabled });
    }

    pub fn forget(&self, ssid: String) {
        self.sender.0.try_send(Request::ForgetWifi { ssid });
    }

    pub fn set_auto_connect(&self, ssid: String, auto_connect: bool) {
        self.sender
            .0
            .try_send(Request::SetWifiAutoConnect { ssid, auto_connect });
    }

    pub fn request_refresh(&self) {
        self.sender.0.try_send(Request::Refresh);
    }
}

fn run_client(
    socket: PathBuf,
    options: NetworkServiceOptions,
    snapshot: Arc<Mutex<NetworkSnapshot>>,
    revision: Arc<std::sync::atomic::AtomicU64>,
    mailbox: Arc<ClientMailbox>,
) {
    let mut child: Option<Child> = None;
    let mut next_spawn = Instant::now();
    loop {
        if child
            .as_mut()
            .and_then(|child| child.try_wait().ok())
            .flatten()
            .is_some()
        {
            child = None;
            next_spawn = Instant::now() + RESTART_BACKOFF;
        }

        // Never send a Wi-Fi passphrase to a socket in a directory another
        // user can write. The daemon refuses such a directory too, but a
        // pre-bound socket could exist before it starts.
        if !socket_parent_is_private(&socket) {
            discard_commands(&mailbox);
            set_unavailable(
                &snapshot,
                &revision,
                "the network service socket directory is not private",
            );
            if mailbox.sleep_or_closed(RECONNECT_DELAY) {
                break;
            }
            continue;
        }

        // Connect before spawning: if another VT's compositor for the same
        // user already owns a live `tessera-networkd`, reuse it instead of
        // spawning a redundant daemon that fails on AddrInUse.
        let stream = match UnixStream::connect(&socket) {
            Ok(stream) => stream,
            Err(_) => {
                let mut just_spawned = false;
                if child.is_none() && Instant::now() >= next_spawn {
                    child = spawn_daemon(&socket, &options);
                    if child.is_some() {
                        just_spawned = true;
                    } else {
                        next_spawn = Instant::now() + RESTART_BACKOFF;
                    }
                }
                let connected = if just_spawned {
                    connect_after_spawn(&socket, &mut child)
                } else {
                    UnixStream::connect(&socket).ok()
                };
                match connected {
                    Some(stream) => stream,
                    None => {
                        discard_commands(&mailbox);
                        set_unavailable(
                            &snapshot,
                            &revision,
                            "the network service is not reachable",
                        );
                        if mailbox.sleep_or_closed(RECONNECT_DELAY) {
                            break;
                        }
                        continue;
                    }
                }
            }
        };

        let Ok(mut writer) = stream.try_clone() else {
            discard_commands(&mailbox);
            if mailbox.sleep_or_closed(RECONNECT_DELAY) {
                break;
            }
            continue;
        };
        let Ok(shutdown_handle) = stream.try_clone() else {
            discard_commands(&mailbox);
            if mailbox.sleep_or_closed(RECONNECT_DELAY) {
                break;
            }
            continue;
        };
        mailbox.clear_disconnect();
        let mut reader = stream;
        let reader_snapshot = snapshot.clone();
        let reader_revision = revision.clone();
        let reader_mailbox = mailbox.clone();
        let reader_thread = match std::thread::Builder::new()
            .name("tessera-network-reader".into())
            .spawn(move || {
                crate::runtime::sched::mark_background();
                while let Ok(Some(event)) = protocol::read_frame::<_, Event>(&mut reader) {
                    if let Event::HelloAck { version, .. } = &event
                        && *version != protocol::PROTOCOL_VERSION
                    {
                        reader_mailbox.notify_disconnect(format!(
                            "the network service speaks protocol version {version}; \
                             this client speaks {}",
                            protocol::PROTOCOL_VERSION
                        ));
                        return;
                    }
                    apply_event(&reader_snapshot, &reader_revision, event);
                }
                reader_mailbox
                    .notify_disconnect("the network service is not reachable".to_string());
            }) {
            Ok(handle) => handle,
            Err(error) => {
                log::warn!("network service: could not start the event reader: {error}");
                discard_commands(&mailbox);
                let _ = shutdown_handle.shutdown(Shutdown::Both);
                if mailbox.sleep_or_closed(RECONNECT_DELAY) {
                    break;
                }
                continue;
            }
        };

        let handshake_ok = protocol::write_frame(
            &mut writer,
            &Request::Hello {
                version: protocol::PROTOCOL_VERSION,
            },
        )
        .is_ok()
            && protocol::write_frame(&mut writer, &Request::Subscribe).is_ok();

        let mut connection_error = "the network service is not reachable".to_string();
        if handshake_ok {
            loop {
                match mailbox.wait_next() {
                    NextInput::Command(request) => {
                        if protocol::write_frame(&mut writer, &request).is_err() {
                            break;
                        }
                    }
                    NextInput::Disconnected(reason) => {
                        connection_error = reason;
                        break;
                    }
                    NextInput::Closed => {
                        let _ = protocol::write_frame(&mut writer, &Request::Shutdown);
                        let _ = shutdown_handle.shutdown(Shutdown::Both);
                        let _ = reader_thread.join();
                        if let Some(child) = child.take() {
                            stop_child_gracefully(child);
                        }
                        return;
                    }
                }
            }
        }

        let _ = shutdown_handle.shutdown(Shutdown::Both);
        let _ = reader_thread.join();
        // A command queued while the service was down must not be replayed
        // later: reconnecting with a stale passphrase would connect to a
        // network the user has since moved away from.
        discard_commands(&mailbox);
        set_unavailable(&snapshot, &revision, &connection_error);
        if mailbox.sleep_or_closed(RECONNECT_DELAY) {
            break;
        }
    }

    if let Some(child) = child.take() {
        stop_child_gracefully(child);
    }
}

fn connect_after_spawn(socket: &Path, child: &mut Option<Child>) -> Option<UnixStream> {
    let deadline = Instant::now() + SPAWN_CONNECT_TIMEOUT;
    loop {
        if let Ok(stream) = UnixStream::connect(socket) {
            return Some(stream);
        }
        if child
            .as_mut()
            .and_then(|c| c.try_wait().ok())
            .flatten()
            .is_some()
        {
            *child = None;
            return None;
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(SPAWN_CONNECT_POLL);
    }
}

fn stop_child_gracefully(mut child: Child) {
    let deadline = Instant::now() + SHUTDOWN_GRACE;
    loop {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        std::thread::sleep(SPAWN_CONNECT_POLL);
    }
}

/// Drop commands that were queued while no service was connected.
///
/// `Request`'s `Drop` zeroizes a staged passphrase; keeping the request in the
/// queue would either replay it on reconnect or grow without bound.
fn discard_commands(mailbox: &ClientMailbox) {
    mailbox.drain_queued();
}

/// Whether the socket's parent directory is an owner-only directory.
///
/// The daemon applies the same rule before binding. The client checks it too
/// because a compositor must never send a passphrase through a path an
/// attacker could have prepared first.
fn socket_parent_is_private(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let Ok(metadata) = std::fs::symlink_metadata(parent) else {
        return false;
    };
    // SAFETY: `getuid` has no preconditions and cannot fail.
    let own_uid = unsafe { libc::getuid() };
    metadata.file_type().is_dir()
        && metadata.uid() == own_uid
        && metadata.permissions().mode() & 0o022 == 0
}

fn set_unavailable(
    snapshot: &Arc<Mutex<NetworkSnapshot>>,
    revision: &std::sync::atomic::AtomicU64,
    reason: &str,
) {
    let mut snapshot = snapshot.lock().unwrap_or_else(|error| error.into_inner());
    let next = NetworkSnapshot::unavailable(BackendKind::Unavailable, reason);
    if *snapshot != next {
        *snapshot = next;
        revision.fetch_add(1, std::sync::atomic::Ordering::Release);
    }
}

fn spawn_daemon(socket: &Path, options: &NetworkServiceOptions) -> Option<Child> {
    let program = crate::runtime::trusted_sibling_program("tessera-networkd").ok()?;
    Command::new(program)
        .arg("--socket")
        .arg(socket)
        .arg("--backend")
        .arg(options.backend.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        // Keep the service's tracing output on the compositor's stderr: under
        // systemd that is the journal, and losing it would make an unavailable
        // backend indistinguishable from a broken one.
        .stderr(Stdio::inherit())
        .spawn()
        .ok()
}

fn apply_event(
    snapshot: &Arc<Mutex<NetworkSnapshot>>,
    revision: &std::sync::atomic::AtomicU64,
    event: Event,
) {
    let mut snapshot = snapshot.lock().unwrap_or_else(|error| error.into_inner());
    let mut changed = false;
    match event {
        Event::Status { status } => {
            if *snapshot != status {
                *snapshot = status;
                changed = true;
            }
        }
        Event::HelloAck { .. } => {}
        Event::Error { message } => {
            log::warn!("network service: {message}");
            snapshot.last_error = Some(message);
            changed = true;
        }
    }
    if changed {
        revision.fetch_add(1, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_desktop::system::{NetworkState, WifiLinkState};

    #[test]
    fn a_status_event_replaces_the_whole_snapshot() {
        let snapshot = Arc::new(Mutex::new(NetworkSnapshot::unavailable(
            BackendKind::Unavailable,
            "not reachable",
        )));
        let revision = std::sync::atomic::AtomicU64::new(1);
        apply_event(
            &snapshot,
            &revision,
            Event::Status {
                status: NetworkSnapshot {
                    available: true,
                    backend: BackendKind::NetworkManager,
                    network: NetworkState::Wifi,
                    network_interface: "wlan0".to_owned(),
                    wifi_enabled: Some(true),
                    wifi_state: WifiLinkState::Connected,
                    wifi_scanning: false,
                    wifi_ssid: Some("Home-WiFi-5G".to_owned()),
                    ..NetworkSnapshot::default()
                },
            },
        );
        assert_eq!(revision.load(std::sync::atomic::Ordering::Acquire), 2);
        let snapshot = snapshot.lock().expect("snapshot").clone();
        assert!(snapshot.available);
        assert_eq!(snapshot.backend, BackendKind::NetworkManager);
        assert_eq!(snapshot.wifi_ssid.as_deref(), Some("Home-WiFi-5G"));
        assert_eq!(snapshot.last_error, None);
    }

    #[test]
    fn an_error_event_is_named_without_fabricating_availability() {
        let snapshot = Arc::new(Mutex::new(NetworkSnapshot::unavailable(
            BackendKind::Unavailable,
            "not reachable",
        )));
        let revision = std::sync::atomic::AtomicU64::new(1);
        apply_event(
            &snapshot,
            &revision,
            Event::Error {
                message: "access denied".to_owned(),
            },
        );
        assert_eq!(revision.load(std::sync::atomic::Ordering::Acquire), 2);
        let snapshot = snapshot.lock().expect("snapshot").clone();
        assert!(!snapshot.available);
        assert_eq!(snapshot.last_error.as_deref(), Some("access denied"));
    }

    #[test]
    fn a_shared_socket_directory_is_not_trusted() {
        let directory = tempfile::tempdir().expect("tempdir");
        assert!(socket_parent_is_private(
            &directory.path().join("tessera-networkd.sock")
        ));
        std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o777))
            .expect("chmod");
        assert!(!socket_parent_is_private(
            &directory.path().join("tessera-networkd.sock")
        ));
    }

    #[test]
    fn commands_queued_while_disconnected_are_discarded() {
        let mailbox = ClientMailbox::new(8);
        mailbox.try_send(Request::ScanWifi);
        mailbox.try_send(Request::ConnectWifi {
            ssid: "Home-WiFi-5G".to_owned(),
            passphrase: Some("stale secret".to_owned()),
        });
        discard_commands(&mailbox);
        assert!(mailbox.state.lock().expect("state").queue.is_empty());
    }

    #[test]
    fn the_service_backend_name_is_the_protocol_name() {
        assert_eq!(
            NetworkServiceBackend::Config(BackendChoice::Kestrel).as_str(),
            "kestrel"
        );
        assert_eq!(
            NetworkServiceBackend::Config(BackendChoice::NetworkManager).as_str(),
            "networkmanager"
        );
        assert_eq!(NetworkServiceBackend::Mock.as_str(), "mock");
    }
}
