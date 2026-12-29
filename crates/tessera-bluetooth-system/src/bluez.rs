//! Native BlueZ (`org.bluez`) backend over the system D-Bus (ADR-0175, ADR-0339, ADR-0364).
//!
//! Runs inside `tessera-bluetoothd` on its worker thread, owning the blocking
//! `tessera-dbus` connection, an event-driven signal subscription, and a cached
//! projection of the daemon's managed objects. No BlueZ object path or
//! interface name escapes the cache (`[INV-BT-DAEMON-NEUTRAL]`).
//!
//! Updates are driven strictly by D-Bus signals and explicit commands — there
//! is no periodic idle polling (`[INV-RADIO-ZERO-IDLE-WAKEUP]`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tessera_bluetooth::{BackendKind, BluetoothBackend};
use tessera_dbus::{Connection, FromArgs, Message, MessageStream, OwnedObjectPath, Value};
use tessera_desktop::system::{BluetoothDevice, BluetoothKind, BluetoothLinkState};

const BLUEZ_SERVICE: &str = "org.bluez";
const DBUS_IFACE: &str = "org.freedesktop.DBus";
const OBJECT_MANAGER_IFACE: &str = "org.freedesktop.DBus.ObjectManager";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";
const ADAPTER_IFACE: &str = "org.bluez.Adapter1";
const DEVICE_IFACE: &str = "org.bluez.Device1";

/// Discovery auto-stop window. BlueZ keeps `Discovering` latched until asked
/// to stop, so the service bounds a scan rather than leaving the adapter
/// broadcasting indefinitely (`[INV-BT-BOUNDED-DISCOVERY]`).
const DISCOVERY_WINDOW: Duration = Duration::from_secs(20);

/// Burst coalescing window for rapid BlueZ signal streams (for example,
/// multiple newly discovered devices arriving back-to-back during a scan).
const SIGNAL_COALESCE: Duration = Duration::from_millis(150);

/// Backoff before retrying a refused `StopDiscovery` on the worker thread.
const STOP_RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// Backoff before retrying after a transient `GetManagedObjects` failure.
const REFRESH_RETRY_INTERVAL: Duration = Duration::from_secs(2);

const BLUEZ_MATCH_RULES: &[&str] = &[
    "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager'",
    "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='org.bluez.Adapter1'",
    "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='org.bluez.Device1'",
    "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.bluez'",
];

const ADAPTER_PROJECTED_PROPS: &[&str] = &["Powered", "Discovering"];
const DEVICE_PROJECTED_PROPS: &[&str] = &[
    "Address",
    "Alias",
    "Name",
    "Icon",
    "Class",
    "Connected",
    "Paired",
    "Trusted",
];

type WakerSlot = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

fn get_str<'a>(props: &'a HashMap<String, Value>, key: &str) -> Option<&'a str> {
    props.get(key).and_then(Value::as_str)
}

fn get_bool(props: &HashMap<String, Value>, key: &str) -> Option<bool> {
    props.get(key).and_then(Value::as_bool)
}

fn get_u32(props: &HashMap<String, Value>, key: &str) -> Option<u32> {
    props.get(key).and_then(Value::as_u32)
}

/// Map a BlueZ `Icon` name to the daemon-neutral device class.
fn kind_from_icon(icon: &str) -> Option<BluetoothKind> {
    let icon = icon.to_ascii_lowercase();
    if icon.starts_with("audio-") {
        Some(BluetoothKind::Audio)
    } else if icon.starts_with("input-") {
        Some(BluetoothKind::Input)
    } else if icon.starts_with("phone") {
        Some(BluetoothKind::Phone)
    } else if icon.starts_with("computer") {
        Some(BluetoothKind::Computer)
    } else if icon.starts_with("printer")
        || icon.starts_with("scanner")
        || icon.starts_with("camera")
    {
        Some(BluetoothKind::Imaging)
    } else if icon.starts_with("watch") {
        Some(BluetoothKind::Wearable)
    } else {
        None
    }
}

/// Map the Bluetooth "major device class" bits of a Class of Device value.
fn kind_from_class(class: u32) -> BluetoothKind {
    match (class >> 8) & 0x1f {
        0x01 => BluetoothKind::Computer,
        0x02 => BluetoothKind::Phone,
        0x04 => BluetoothKind::Audio,
        0x05 => BluetoothKind::Input,
        0x06 => BluetoothKind::Imaging,
        0x07 => BluetoothKind::Wearable,
        _ => BluetoothKind::Other,
    }
}

fn device_kind(props: &HashMap<String, Value>) -> BluetoothKind {
    get_str(props, "Icon")
        .and_then(kind_from_icon)
        .or_else(|| get_u32(props, "Class").map(kind_from_class))
        .unwrap_or_default()
}

pub struct BluezBackend {
    conn: Connection,
    cache: Arc<Mutex<BluezCache>>,
    dirty: Arc<AtomicBool>,
    service_lost: Arc<AtomicBool>,
    waker: WakerSlot,
}

#[derive(Default)]
struct BluezCache {
    adapter_path: Option<String>,
    powered: bool,
    discovering: bool,
    /// Instant the bounded discovery window closes; `None` when Tessera does
    /// not currently hold an active discovery session.
    discovery_deadline: Option<Instant>,
    /// Worker backoff after a refused `StopDiscovery` so retries never spin.
    stop_retry_at: Option<Instant>,
    /// Earliest instant a coalesced signal refresh should run.
    debounce_until: Option<Instant>,
    /// Backoff before retrying a transient `GetManagedObjects` error.
    retry_at: Option<Instant>,
    /// Instant of the last completed refresh, for signal burst coalescing.
    last_refresh: Option<Instant>,
    devices: Vec<BluetoothDevice>,
    paths: HashMap<String, String>,
    failed_refreshes: u8,
}

impl BluezBackend {
    /// Connect to the system bus, verify BlueZ already owns `org.bluez`, probe
    /// for an adapter, and start the signal listener.
    ///
    /// Never D-Bus-activates a stopped `bluetoothd` (`[INV-BT-NO-ACTIVATION]`):
    /// a stopped service is reported as unavailable rather than started behind
    /// the operator's back.
    pub fn open() -> Result<Self, String> {
        let conn = Connection::system().map_err(|e| format!("system bus unavailable: {e}"))?;
        if !conn
            .name_has_owner(BLUEZ_SERVICE)
            .map_err(|e| format!("NameHasOwner failed: {e}"))?
        {
            return Err("org.bluez is not running".into());
        }
        Self::from_connection(conn)
    }

    fn from_connection(conn: Connection) -> Result<Self, String> {
        let backend = Self {
            conn,
            cache: Arc::new(Mutex::new(BluezCache::default())),
            dirty: Arc::new(AtomicBool::new(false)),
            service_lost: Arc::new(AtomicBool::new(false)),
            waker: Arc::new(Mutex::new(None)),
        };
        backend.refresh()?;
        if start_signal_thread(
            backend.conn.clone(),
            backend.dirty.clone(),
            backend.service_lost.clone(),
            backend.waker.clone(),
        ) {
            log::debug!("bluetooth service: BlueZ signal subscription active");
        } else {
            log::warn!(
                "bluetooth service: BlueZ signal subscription did not start; \
                 state will update on command only"
            );
        }
        Ok(backend)
    }

    /// Refresh the cached adapter and device projection from BlueZ.
    pub fn refresh(&self) -> Result<(), String> {
        let reply = self
            .conn
            .call_method(
                Some(BLUEZ_SERVICE),
                "/",
                Some(OBJECT_MANAGER_IFACE),
                "GetManagedObjects",
                &(),
            )
            .map_err(|e| format!("bluez ObjectManager call failed: {e}"))?;

        type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, Value>>>;
        let objects: ManagedObjects = FromArgs::from_args(reply.body)
            .map_err(|e| format!("failed to parse bluez managed objects: {e}"))?;

        // Stay on the same adapter while it exists. ObjectManager returns
        // unordered maps and each radio has its own device namespace.
        let previous = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .adapter_path
            .clone();
        let Some((adapter, props)) = objects
            .iter()
            .filter_map(|(path, interfaces)| Some((path.as_str(), interfaces.get(ADAPTER_IFACE)?)))
            .min_by_key(|(path, _)| (Some(*path) != previous.as_deref(), *path))
        else {
            *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = BluezCache::default();
            return Err("no bluetooth adapter found".into());
        };
        let powered = get_bool(props, "Powered").unwrap_or(false);
        let discovering = get_bool(props, "Discovering").unwrap_or(false);
        let mut devices = Vec::new();
        let mut paths = HashMap::new();
        let prefix = format!("{adapter}/");
        for (path, ifaces) in &objects {
            if !path.as_str().starts_with(&prefix) {
                continue;
            }
            if let Some(props) = ifaces.get(DEVICE_IFACE) {
                let address = get_str(props, "Address").unwrap_or("").to_string();
                if address.is_empty() {
                    continue;
                }
                let name = get_str(props, "Alias")
                    .or_else(|| get_str(props, "Name"))
                    .unwrap_or("")
                    .to_string();
                paths.insert(address.to_ascii_uppercase(), path.as_str().to_owned());
                devices.push(BluetoothDevice {
                    address,
                    name,
                    kind: device_kind(props),
                    connected: get_bool(props, "Connected").unwrap_or(false),
                    paired: get_bool(props, "Paired").unwrap_or(false),
                    trusted: get_bool(props, "Trusted").unwrap_or(false),
                });
            }
        }

        sort_devices(&mut devices);

        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if !powered || !discovering || previous.as_deref() != Some(adapter) {
            cache.discovery_deadline = None;
            cache.stop_retry_at = None;
        }
        cache.paths = paths;
        cache.failed_refreshes = 0;
        cache.retry_at = None;
        cache.debounce_until = None;
        cache.adapter_path = Some(adapter.to_owned());
        cache.powered = powered;
        cache.discovering = discovering;
        cache.devices = devices;
        cache.last_refresh = Some(Instant::now());
        Ok(())
    }

    fn adapter_path(&self) -> Result<String, String> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .adapter_path
            .clone()
            .ok_or_else(|| "no bluetooth adapter found".to_string())
    }

    fn device_path(&self, address: &str) -> Result<String, String> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .paths
            .get(&address.to_ascii_uppercase())
            .cloned()
            .ok_or_else(|| "unknown Bluetooth device".into())
    }

    fn set_property(
        &self,
        path: &str,
        iface: &str,
        name: &str,
        value: Value,
    ) -> Result<(), String> {
        self.conn
            .call_method(
                Some(BLUEZ_SERVICE),
                path,
                Some(PROPERTIES_IFACE),
                "Set",
                &(iface, name, Value::Variant(Box::new(value))),
            )
            .map_err(|e| format!("bluez set {iface}.{name} failed: {e}"))?;
        Ok(())
    }

    /// Release Tessera's own active discovery session if one is held.
    ///
    /// Returns `Ok(true)` when `StopDiscovery` succeeded, `Ok(false)` when
    /// Tessera did not hold a session, or `Err` if BlueZ refused the stop.
    fn stop_own_discovery(&self) -> Result<bool, String> {
        let adapter = {
            let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.discovery_deadline.is_none() {
                return Ok(false);
            }
            cache.adapter_path.clone()
        };
        let Some(adapter) = adapter else {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.discovery_deadline = None;
            cache.stop_retry_at = None;
            return Ok(false);
        };
        match self.conn.call_method(
            Some(BLUEZ_SERVICE),
            adapter.as_str(),
            Some(ADAPTER_IFACE),
            "StopDiscovery",
            &(),
        ) {
            Ok(_) => {
                let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                cache.discovery_deadline = None;
                cache.stop_retry_at = None;
                Ok(true)
            }
            Err(error) => Err(format!("bluez StopDiscovery failed: {error}")),
        }
    }
}

/// Presentation order: connected first, then paired, then in-range only;
/// stable within a group so the panel does not reshuffle between frames.
fn sort_devices(devices: &mut [BluetoothDevice]) {
    devices.sort_by_key(|device| {
        let rank = if device.connected {
            0
        } else if device.paired {
            1
        } else {
            2
        };
        (
            rank,
            device.name.to_ascii_lowercase(),
            device.address.clone(),
        )
    });
}

impl BluetoothBackend for BluezBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Bluez
    }

    fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let adapter = self.adapter_path()?;
        self.set_property(&adapter, ADAPTER_IFACE, "Powered", Value::Bool(enabled))?;
        if !enabled {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.discovery_deadline = None;
            cache.stop_retry_at = None;
        }
        self.refresh()?;
        if self.enabled() != Some(enabled) {
            return Err("adapter did not confirm power change".into());
        }
        Ok(())
    }

    fn scan(&self) -> Result<(), String> {
        let adapter = self.adapter_path()?;
        let (powered, own_session) = {
            let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            (cache.powered, cache.discovery_deadline.is_some())
        };
        if !powered {
            return Err("bluetooth adapter is powered off".to_string());
        }
        // Discovery is shared. Acquire our own session even when another
        // client has already started one, and release only our session.
        if !own_session {
            self.conn
                .call_method(
                    Some(BLUEZ_SERVICE),
                    adapter.as_str(),
                    Some(ADAPTER_IFACE),
                    "StartDiscovery",
                    &(),
                )
                .map_err(|e| format!("bluez StartDiscovery failed: {e}"))?;
        }
        // Extend (or arm) the bounded window; a repeated request never leaves
        // discovery running forever.
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.discovery_deadline = Some(Instant::now() + DISCOVERY_WINDOW);
            cache.stop_retry_at = None;
        }
        self.refresh()
    }

    fn stop_scan(&self) -> Result<(), String> {
        if self.stop_own_discovery()? {
            self.refresh()?;
        }
        Ok(())
    }

    fn pair(&self, address: &str) -> Result<(), String> {
        let path = self.device_path(address)?;
        // Release our own discovery session before pairing to eliminate 2.4 GHz
        // inquiry/paging contention and stop active radio scanning immediately
        // (`[INV-BT-RELEASE-ON-EXIT]`).
        if let Err(error) = self.stop_own_discovery() {
            log::debug!("bluetooth service: ignoring stop before Pair: {error}");
        }
        self.conn
            .call_method(
                Some(BLUEZ_SERVICE),
                path.as_str(),
                Some(DEVICE_IFACE),
                "Pair",
                &(),
            )
            .map_err(|e| format!("bluez Pair failed: {e}"))?;
        // Pair alone leaves the peer untrusted; trusting it lets BlueZ
        // reconnect on proximity, which is what "connected" means to a user
        // who just paired a headset or keyboard.
        self.set_property(&path, DEVICE_IFACE, "Trusted", Value::Bool(true))?;
        self.refresh()
    }

    fn connect(&self, address: &str) -> Result<(), String> {
        let path = self.device_path(address)?;
        // Release our own discovery session before connecting to avoid paging
        // contention (`[INV-BT-RELEASE-ON-EXIT]`).
        if let Err(error) = self.stop_own_discovery() {
            log::debug!("bluetooth service: ignoring stop before Connect: {error}");
        }
        self.conn
            .call_method(
                Some(BLUEZ_SERVICE),
                path.as_str(),
                Some(DEVICE_IFACE),
                "Connect",
                &(),
            )
            .map_err(|e| format!("bluez Connect failed: {e}"))?;
        self.refresh()
    }

    fn disconnect(&self, address: &str) -> Result<(), String> {
        let path = self.device_path(address)?;
        self.conn
            .call_method(
                Some(BLUEZ_SERVICE),
                path.as_str(),
                Some(DEVICE_IFACE),
                "Disconnect",
                &(),
            )
            .map_err(|e| format!("bluez Disconnect failed: {e}"))?;
        self.refresh()
    }

    fn forget(&self, address: &str) -> Result<(), String> {
        let adapter = self.adapter_path()?;
        self.conn
            .call_method(
                Some(BLUEZ_SERVICE),
                adapter.as_str(),
                Some(ADAPTER_IFACE),
                "RemoveDevice",
                &(OwnedObjectPath::try_from(self.device_path(address)?)
                    .map_err(|e| format!("invalid device path: {e}"))?,),
            )
            .map_err(|e| format!("bluez RemoveDevice failed: {e}"))?;
        self.refresh()
    }

    fn poll(&self) {
        if self.service_lost.swap(false, Ordering::AcqRel) {
            self.dirty.store(false, Ordering::Relaxed);
            *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = BluezCache::default();
            return;
        }

        let now = Instant::now();
        let mut should_refresh = false;

        // 1. Close an expired discovery window before refreshing, so the read
        // below observes `Discovering = false` again. Keep the expired deadline
        // on failure so a transient refusal cannot orphan our discovery session.
        let expired_discovery = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .discovery_deadline
            .is_some_and(|deadline| now >= deadline);
        if expired_discovery {
            match self.stop_own_discovery() {
                Ok(true) => should_refresh = true,
                Ok(false) => {}
                Err(_) => {
                    let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                    cache.stop_retry_at = Some(now + STOP_RETRY_INTERVAL);
                    should_refresh = true;
                }
            }
        }

        // 2. Coalesce rapid BlueZ signal bursts while reacting immediately from idle.
        let dirty = self.dirty.swap(false, Ordering::AcqRel);
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if dirty {
                let throttle_until = cache
                    .last_refresh
                    .map(|last| last + SIGNAL_COALESCE)
                    .filter(|until| *until > now);
                if let Some(until) = throttle_until {
                    cache.debounce_until.get_or_insert(until);
                } else {
                    cache.debounce_until = None;
                    should_refresh = true;
                }
            }
            if cache.debounce_until.is_some_and(|deadline| now >= deadline) {
                cache.debounce_until = None;
                should_refresh = true;
            }
            if cache.retry_at.is_some_and(|deadline| now >= deadline) {
                cache.retry_at = None;
                should_refresh = true;
            }
        }

        if should_refresh && let Err(error) = self.refresh() {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.failed_refreshes += 1;
            cache.last_refresh = Some(Instant::now());
            if cache.failed_refreshes >= 3 {
                log::warn!("Bluetooth provider lost: {error}");
                *cache = BluezCache::default();
            } else {
                cache.retry_at = Some(Instant::now() + REFRESH_RETRY_INTERVAL);
            }
        }
    }

    fn set_waker(&self, waker: Arc<dyn Fn() + Send + Sync>) {
        *self.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
    }

    fn next_deadline(&self) -> Option<Instant> {
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let discovery = match (cache.discovery_deadline, cache.stop_retry_at) {
            (Some(_), Some(retry)) => Some(retry),
            (deadline, _) => deadline,
        };
        [discovery, cache.debounce_until, cache.retry_at]
            .into_iter()
            .flatten()
            .min()
    }

    fn enabled(&self) -> Option<bool> {
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.adapter_path.as_ref().map(|_| cache.powered)
    }

    fn state(&self) -> BluetoothLinkState {
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.adapter_path.is_none() {
            return BluetoothLinkState::Unavailable;
        }
        if !cache.powered {
            return BluetoothLinkState::Disabled;
        }
        if cache.devices.iter().any(|device| device.connected) {
            return BluetoothLinkState::Connected;
        }
        BluetoothLinkState::Idle
    }

    fn scanning(&self) -> bool {
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.adapter_path.is_some()
            && cache.powered
            && (cache.discovery_deadline.is_some() || cache.discovering)
    }

    fn devices(&self) -> Vec<BluetoothDevice> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .devices
            .clone()
    }
}

impl Drop for BluezBackend {
    fn drop(&mut self) {
        let _ = self.stop_own_discovery();
        // Close the connection so the signal-listener thread exits promptly
        // without leaking threads or file descriptors (ADR-0364).
        self.conn.close();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SignalAction {
    Ignore,
    Refresh,
    ServiceLost,
}

fn classify_bluez_signal(msg: &Message) -> SignalAction {
    match (msg.interface.as_deref(), msg.member.as_deref()) {
        (Some(DBUS_IFACE), Some("NameOwnerChanged")) => {
            if msg.body.first().and_then(Value::as_str) != Some(BLUEZ_SERVICE) {
                return SignalAction::Ignore;
            }
            let new_owner = msg.body.get(2).and_then(Value::as_str).unwrap_or("");
            if new_owner.is_empty() {
                SignalAction::ServiceLost
            } else {
                SignalAction::Refresh
            }
        }
        (Some(OBJECT_MANAGER_IFACE), Some("InterfacesAdded")) => {
            if let Some(Value::Array(_, entries)) = msg.body.get(1)
                && entries.iter().any(|entry| {
                    matches!(
                        entry,
                        Value::DictEntry(key, _)
                            if matches!(key.as_str(), Some(ADAPTER_IFACE | DEVICE_IFACE))
                    )
                })
            {
                SignalAction::Refresh
            } else {
                SignalAction::Ignore
            }
        }
        (Some(OBJECT_MANAGER_IFACE), Some("InterfacesRemoved")) => {
            if let Some(Value::Array(_, items)) = msg.body.get(1)
                && items
                    .iter()
                    .any(|item| matches!(item.as_str(), Some(ADAPTER_IFACE | DEVICE_IFACE)))
            {
                SignalAction::Refresh
            } else {
                SignalAction::Ignore
            }
        }
        (Some(PROPERTIES_IFACE), Some("PropertiesChanged")) => {
            let Some(iface) = msg.body.first().and_then(Value::as_str) else {
                return SignalAction::Ignore;
            };
            let relevant = match iface {
                ADAPTER_IFACE => ADAPTER_PROJECTED_PROPS,
                DEVICE_IFACE => DEVICE_PROJECTED_PROPS,
                _ => return SignalAction::Ignore,
            };
            let changed_matches = matches!(
                msg.body.get(1),
                Some(Value::Array(_, entries))
                    if entries.iter().any(|entry| {
                        matches!(
                            entry,
                            Value::DictEntry(key, _)
                                if key.as_str().is_some_and(|name| relevant.contains(&name))
                        )
                    })
            );
            let invalidated_matches = matches!(
                msg.body.get(2),
                Some(Value::Array(_, items))
                    if items.iter().any(|item| {
                        item.as_str().is_some_and(|name| relevant.contains(&name))
                    })
            );
            if changed_matches || invalidated_matches {
                SignalAction::Refresh
            } else {
                SignalAction::Ignore
            }
        }
        _ => SignalAction::Ignore,
    }
}

fn wake(slot: &WakerSlot) {
    let waker = slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(waker) = waker {
        waker();
    }
}

fn start_signal_thread(
    connection: Connection,
    dirty: Arc<AtomicBool>,
    service_lost: Arc<AtomicBool>,
    waker: WakerSlot,
) -> bool {
    std::thread::Builder::new()
        .name("tessera-bluez-signals".into())
        .spawn(move || {
            let stream = match MessageStream::for_match_rules(&connection, BLUEZ_MATCH_RULES) {
                Ok(stream) => stream,
                Err(error) => {
                    log::warn!("bluetooth service: could not subscribe to BlueZ signals: {error}");
                    return;
                }
            };
            while let Some(msg) = stream.next() {
                match classify_bluez_signal(&msg) {
                    SignalAction::Ignore => {}
                    SignalAction::Refresh => {
                        dirty.store(true, Ordering::Release);
                        wake(&waker);
                    }
                    SignalAction::ServiceLost => {
                        service_lost.store(true, Ordering::Release);
                        dirty.store(true, Ordering::Release);
                        wake(&waker);
                    }
                }
            }
            // Bus closed unexpectedly: tell the worker so it drops to
            // Unavailable immediately instead of waiting silently.
            service_lost.store(true, Ordering::Release);
            dirty.store(true, Ordering::Release);
            wake(&waker);
        })
        .is_ok()
}

#[cfg(test)]
mod tests;
