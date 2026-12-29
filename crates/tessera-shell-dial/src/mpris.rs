//! Dial policy and projection. Only the worker owns bus objects and artwork decoding.
use super::artwork::Artwork;
use std::collections::BTreeMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::{Duration, Instant};
use tessera_dbus::{Connection, OwnedObjectPath, Result, fdo};
pub(super) use tessera_mpris::Command as MediaCommand;
use tessera_mpris::{self as api, Playback, Player, State, property};

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct MediaSnapshot {
    pub available: bool,
    pub playing: bool,
    pub identity: String,
    pub desktop_entry: String,
    pub player: String,
    pub art: Option<Arc<tessera_assets::RasterImage>>,
    pub can_play_pause: bool,
    pub title: String,
    pub artist: String,
    pub can_previous: bool,
    pub can_next: bool,
    pub owner: String,
    pub track: Option<OwnedObjectPath>,
    pub can_seek: bool,
    pub can_control: bool,
    pub can_raise: bool,
    pub fullscreen: Option<bool>,
    pub shuffle: Option<bool>,
    pub repeat: Option<api::Loop>,
    pub speed: Option<(f64, f64)>,
    pub volume: Option<f64>,
    pub position: Option<i64>,
    pub length: Option<i64>,
    pub multiple: bool,
    pub pinned: bool,
    pub expanded: bool,
    pub tracks: Page,
    pub playlists: Page,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Page {
    pub index: u32,
    pub total: u32,
    pub items: Vec<(OwnedObjectPath, String)>,
}

const PAGE_SIZE: u32 = 4;

pub(super) enum Request {
    Control(MediaCommand),
    Cycle,
    Expand,
    Tracks(u32),
    Playlists(u32),
}

pub(super) struct MediaHandle {
    snapshot: Arc<Mutex<MediaSnapshot>>,
    commands: mpsc::SyncSender<(String, Request)>,
    pub visible: Arc<AtomicBool>,
}

impl MediaHandle {
    pub fn snapshot(&self) -> MediaSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    pub fn request(&self, owner: &str, request: Request) {
        if self.commands.try_send((owner.to_owned(), request)).is_err() {
            log::debug!("MPRIS command queue unavailable");
        }
    }
}

struct Worker<F> {
    snapshot: Arc<Mutex<MediaSnapshot>>,
    commands: mpsc::Receiver<(String, Request)>,
    visible: Arc<AtomicBool>,
    wake: F,
}

pub(super) fn spawn(wake: impl Fn() + Send + 'static) -> Option<MediaHandle> {
    let (commands, receiver) = mpsc::sync_channel(32);
    let handle = MediaHandle {
        snapshot: Arc::default(),
        commands,
        visible: Arc::default(),
    };
    let worker = Worker {
        snapshot: handle.snapshot.clone(),
        commands: receiver,
        visible: handle.visible.clone(),
        wake,
    };
    thread::Builder::new()
        .name("mpris-dial".into())
        .spawn(move || {
            loop {
                let result = Connection::session()
                    .and_then(|bus| worker.run(&bus.with_reply_timeout(Duration::from_secs(2))));
                let Err(err) = result else { break };
                log::debug!("MPRIS session unavailable: {err}");
                worker.publish(MediaSnapshot::default());
                if let Err(mpsc::RecvTimeoutError::Disconnected) =
                    worker.commands.recv_timeout(Duration::from_secs(5))
                {
                    break;
                }
            }
        })
        .map_err(|e| log::warn!("MPRIS worker failed: {e}"))
        .ok()?;
    Some(handle)
}

struct Entry<'a> {
    player: Player<'a>,
    state: State,
    sampled: Instant,
}

impl Entry<'_> {
    fn position(&self, now: Instant) -> Option<i64> {
        let mut pos = property::<i64>(&self.state.player, "Position")?.max(0);
        if self.state.playback() == Playback::Playing {
            let rate = property::<f64>(&self.state.player, "Rate")
                .filter(|r| r.is_finite())
                .unwrap_or(1.);
            pos = pos.saturating_add(
                (now.duration_since(self.sampled).as_secs_f64() * rate * 1e6) as i64,
            );
        }
        let length = property::<i64>(&self.state.metadata, "mpris:length").unwrap_or(i64::MAX);
        Some(pos.clamp(0, length.max(0)))
    }

    fn project(&self, name: &str, art: &mut Artwork) -> MediaSnapshot {
        let state = &self.state;
        let player = name.trim_start_matches(api::PREFIX);
        let playing = state.playback() == Playback::Playing;
        let uri = property::<String>(&state.metadata, "mpris:artUrl").unwrap_or_default();
        MediaSnapshot {
            owner: self.player.owner().into(),
            track: state.track(),
            can_seek: state.allows(&MediaCommand::Seek(0)),
            can_control: state.allows(&MediaCommand::Stop),
            can_raise: state.allows(&MediaCommand::Raise),
            fullscreen: property(&state.root, "Fullscreen")
                .filter(|_| state.allows(&MediaCommand::Fullscreen(true))),
            shuffle: property(&state.player, "Shuffle")
                .filter(|_| state.allows(&MediaCommand::Shuffle(true))),
            repeat: state
                .loop_status()
                .filter(|v| state.allows(&MediaCommand::Loop(*v))),
            speed: property::<f64>(&state.player, "Rate")
                .filter(|r| r.is_finite())
                .and_then(|rate| {
                    [0.5, 0.75, 1., 1.25, 1.5, 2.]
                        .into_iter()
                        .filter(|v| *v != rate && state.allows(&MediaCommand::Rate(*v)))
                        .min_by_key(|v| *v < rate)
                        .map(|next| (rate, next))
                }),
            volume: property(&state.player, "Volume")
                .filter(|v| state.allows(&MediaCommand::Volume(*v))),
            available: true,
            playing,
            identity: property::<String>(&state.root, "Identity")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| player.into()),
            desktop_entry: property(&state.root, "DesktopEntry").unwrap_or_default(),
            player: player.split('.').next().unwrap_or_default().into(),
            title: property(&state.metadata, "xesam:title").unwrap_or_default(),
            artist: property::<Vec<String>>(&state.metadata, "xesam:artist")
                .unwrap_or_default()
                .join(", "),
            can_previous: state.allows(&MediaCommand::Previous),
            can_next: state.allows(&MediaCommand::Next),
            can_play_pause: state.allows(if playing {
                &MediaCommand::Pause
            } else {
                &MediaCommand::Play
            }),
            art: art.resolve(&uri),
            position: self.position(Instant::now()),
            length: property::<i64>(&state.metadata, "mpris:length").filter(|n| *n > 0),
            ..Default::default()
        }
    }

    fn tracks(&self, index: u32) -> Option<Page> {
        if !property(&self.state.root, "HasTrackList").unwrap_or(false) {
            return None;
        }
        let props = self.player.track_list().ok()?;
        let ids = property::<Vec<OwnedObjectPath>>(&props, "Tracks")?;
        let total = ids.len() as u32;
        let index = page_index(index, total);
        let slice = &ids[index as usize..ids.len().min((index + PAGE_SIZE) as usize)];
        let metadata = self.player.tracks_metadata(slice).ok()?;
        let items = slice
            .iter()
            .cloned()
            .zip(metadata)
            .map(|(id, meta)| {
                let title = property(&meta, "xesam:title").unwrap_or_else(|| id.to_string());
                (id, title)
            })
            .collect();
        Some(Page {
            index,
            total,
            items,
        })
    }

    fn playlists(&self, index: u32) -> Option<Page> {
        let props = self.player.playlists().ok()?;
        let total = property(&props, "PlaylistCount")?;
        let index = page_index(index, total);
        let orders = property::<Vec<String>>(&props, "Orderings")?;
        let items = self
            .player
            .get_playlists(index, PAGE_SIZE, orders.first()?, false)
            .ok()?
            .into_iter()
            .take(PAGE_SIZE as usize)
            .map(|(id, name, _)| (id, name))
            .collect();
        Some(Page {
            index,
            total,
            items,
        })
    }
}

fn page_index(index: u32, total: u32) -> u32 {
    if index >= total { 0 } else { index }
}

#[derive(Default)]
struct Selection {
    owner: String,
    pin: Option<String>,
    expanded: bool,
    tracks: u32,
    playlists: u32,
    pages: Option<(Page, Page)>,
}

type Players<'a> = BTreeMap<String, Entry<'a>>;

impl Selection {
    fn choose<'a, 'b>(&mut self, players: &'a Players<'b>) -> Option<(&'a String, &'a Entry<'b>)> {
        let pinned = players
            .iter()
            .find(|(_, e)| Some(e.player.owner()) == self.pin.as_deref());
        if pinned.is_none() || players.len() < 2 {
            self.pin = None;
        }
        let chosen = pinned.or_else(|| {
            players
                .iter()
                .min_by_key(|(_, e)| match e.state.playback() {
                    Playback::Playing => 0,
                    Playback::Paused => 1,
                    Playback::Stopped => 2,
                })
        });
        let owner = chosen.map_or("", |(_, e)| e.player.owner());
        if self.owner != owner {
            *self = Self {
                owner: owner.into(),
                pin: self.pin.take(),
                ..Default::default()
            };
        }
        chosen
    }

    fn request(&mut self, players: &Players<'_>, owner: &str, request: Request) -> bool {
        if self.owner != owner {
            return false;
        }
        let Some(entry) = players.values().find(|e| e.player.owner() == owner) else {
            return false;
        };
        if !matches!(request, Request::Control(_)) {
            self.pages = None;
        }
        match request {
            Request::Cycle => {
                let mut owners = players.values().map(|e| e.player.owner());
                if self.pin.is_some() {
                    owners.find(|id| *id == owner);
                }
                self.pin = owners.next().map(str::to_owned);
            }
            Request::Expand => self.expanded = !self.expanded,
            Request::Tracks(index) => self.tracks = index,
            Request::Playlists(index) => self.playlists = index,
            Request::Control(cmd) => {
                if !entry.state.allows(&cmd) {
                    return false;
                }
                if let Err(e) = entry.player.send(&cmd) {
                    log::debug!("MPRIS request failed: {e}");
                }
                return true;
            }
        }
        false
    }
}

fn discover<'a>(bus: &'a Connection) -> Result<Players<'a>> {
    let mut entries = Players::new();
    let mut seen = std::collections::HashSet::new();
    for name in fdo::list_names(bus)?
        .into_iter()
        .filter(|n| n.starts_with(api::PREFIX))
    {
        if let Ok(player) = Player::resolve(bus, &name)
            && seen.insert(player.owner().to_owned())
            && let Ok(state) = player.state()
        {
            entries.insert(
                name,
                Entry {
                    player,
                    state,
                    sampled: Instant::now(),
                },
            );
        }
    }
    Ok(entries)
}

impl<F: Fn()> Worker<F> {
    fn publish(&self, next: MediaSnapshot) {
        let mut current = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if *current != next {
            *current = next;
            drop(current);
            (self.wake)();
        }
    }

    fn run(&self, bus: &Connection) -> Result<()> {
        let monitor = api::Monitor::subscribe(bus)?;
        let mut players = discover(bus)?;
        let mut selection = Selection::default();
        let mut art = Artwork::default();
        let mut dirty = true;
        let mut reconcile = Instant::now();
        let mut tick = Instant::now();
        loop {
            let changes = monitor.drain()?;
            if changes.collections.contains(&selection.owner) && selection.expanded {
                selection.pages = None;
                dirty = true;
            }
            if changes.names || reconcile.elapsed() >= Duration::from_secs(60) {
                selection.pages = None;
                players = discover(bus)?;
                reconcile = Instant::now();
                dirty = true;
            } else {
                for entry in players
                    .values_mut()
                    .filter(|e| changes.players.contains(e.player.owner()))
                {
                    if let Ok(state) = entry.player.state() {
                        entry.state = state;
                        entry.sampled = Instant::now();
                        dirty = true;
                    }
                }
            }
            let selected = selection.choose(&players);
            if dirty {
                let mut next = MediaSnapshot::default();
                if let Some((name, entry)) = selected {
                    next = entry.project(name, &mut art);
                    next.multiple = players.len() > 1;
                    next.pinned = selection.pin.is_some();
                    next.expanded = selection.expanded;
                    if selection.expanded {
                        let (tracks, playlists) = selection.pages.get_or_insert_with(|| {
                            (
                                entry.tracks(selection.tracks).unwrap_or_default(),
                                entry.playlists(selection.playlists).unwrap_or_default(),
                            )
                        });
                        next.tracks = tracks.clone();
                        next.playlists = playlists.clone();
                    }
                }
                self.publish(next);
                dirty = false;
                tick = Instant::now();
            } else if self.visible.load(Ordering::Relaxed)
                && tick.elapsed() >= Duration::from_secs(1)
                && let Some((_, entry)) = selected
                && entry.state.playback() == Playback::Playing
            {
                tick = Instant::now();
                if let Some(pos) = entry.position(tick) {
                    let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if snapshot.length.is_some() && snapshot.position != Some(pos) {
                        snapshot.position = Some(pos);
                        drop(snapshot);
                        (self.wake)();
                    }
                }
            }
            match self.commands.recv_timeout(Duration::from_millis(80)) {
                Ok((owner, request)) => {
                    if selection.request(&players, &owner, request)
                        && let Some(entry) =
                            players.values_mut().find(|e| e.player.owner() == owner)
                        && let Ok(state) = entry.player.state()
                    {
                        entry.state = state;
                        entry.sampled = Instant::now();
                    }
                    dirty = true;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests;
