//! MPRIS 2.2 session-bus client. All calls are synchronous. Bind a player
//! to its unique owner so a replacement never receives pending commands.

mod monitor;
pub use monitor::{Changes, Monitor};

use std::collections::HashMap;
use tessera_dbus::{Connection, FromValue, OwnedObjectPath, Proxy, Result, Value, fdo};

pub const PREFIX: &str = "org.mpris.MediaPlayer2.";
pub const PATH: &str = "/org/mpris/MediaPlayer2";
pub const ROOT: &str = "org.mpris.MediaPlayer2";
pub const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
pub const TRACK_LIST: &str = "org.mpris.MediaPlayer2.TrackList";
pub const PLAYLISTS: &str = "org.mpris.MediaPlayer2.Playlists";
pub const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

pub type Properties = HashMap<String, Value>;
/// Playlist ID, display name and icon URI.
pub type Playlist = (OwnedObjectPath, String, String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Playback {
    Playing,
    Paused,
    #[default]
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loop {
    None,
    Track,
    Playlist,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Raise,
    Quit,
    Fullscreen(bool),
    Previous,
    PlayPause,
    Next,
    Pause,
    Play,
    Stop,
    Seek(i64),
    SetPosition(OwnedObjectPath, i64),
    OpenUri(String),
    Volume(f64),
    Rate(f64),
    Shuffle(bool),
    Loop(Loop),
    AddTrack {
        uri: String,
        after: Option<OwnedObjectPath>,
        play: bool,
    },
    RemoveTrack(OwnedObjectPath),
    GoTo(OwnedObjectPath),
    ActivatePlaylist(OwnedObjectPath),
}

/// Keep the extensible dictionaries, including unknown metadata, intact.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub root: Properties,
    pub player: Properties,
    pub metadata: Properties,
}

pub fn property<T: FromValue>(properties: &Properties, key: &str) -> Option<T> {
    T::from_value(properties.get(key)?.clone()).ok()
}

impl State {
    pub fn playback(&self) -> Playback {
        match self.player.get("PlaybackStatus").and_then(Value::as_str) {
            Some("Playing") => Playback::Playing,
            Some("Paused") => Playback::Paused,
            _ => Playback::Stopped,
        }
    }

    pub fn loop_status(&self) -> Option<Loop> {
        match self.player.get("LoopStatus")?.as_str()? {
            "None" => Some(Loop::None),
            "Track" => Some(Loop::Track),
            "Playlist" => Some(Loop::Playlist),
            _ => None,
        }
    }

    pub fn track(&self) -> Option<OwnedObjectPath> {
        property::<OwnedObjectPath>(&self.metadata, "mpris:trackid")
            .filter(|id| id.as_str() != NO_TRACK)
    }

    /// Check permissions and ranges before offering a control. Optional
    /// collection operations also require the corresponding interface.
    pub fn allows(&self, command: &Command) -> bool {
        let root = |key| property(&self.root, key).unwrap_or(false);
        let can = |key| property(&self.player, key).unwrap_or(false);
        let number = |key| property::<f64>(&self.player, key);
        match command {
            Command::Raise => root("CanRaise"),
            Command::Quit => root("CanQuit"),
            Command::Fullscreen(_) => {
                root("CanSetFullscreen") && self.root.contains_key("Fullscreen")
            }
            _ if !can("CanControl") => false,
            Command::Previous => can("CanGoPrevious"),
            Command::Next => can("CanGoNext"),
            Command::Play => can("CanPlay"),
            Command::Pause => can("CanPause"),
            Command::PlayPause => {
                can("CanPause") && (self.playback() == Playback::Playing || can("CanPlay"))
            }
            Command::Seek(_) => can("CanSeek"),
            Command::SetPosition(id, pos) => {
                can("CanSeek")
                    && self.track().as_ref() == Some(id)
                    && *pos >= 0
                    && property::<i64>(&self.metadata, "mpris:length")
                        .is_none_or(|length| *pos < length)
            }
            Command::Volume(v) => v.is_finite() && *v >= 0. && number("Volume").is_some(),
            Command::Rate(v) => {
                v.is_finite()
                    && *v != 0.
                    && number("MinimumRate").is_some_and(|min| min <= *v)
                    && number("MaximumRate").is_some_and(|max| *v <= max)
            }
            Command::Shuffle(_) => self.player.contains_key("Shuffle"),
            Command::Loop(_) => self.player.contains_key("LoopStatus"),
            Command::OpenUri(uri) => uri.split_once(':').is_some_and(|(scheme, _)| {
                property::<Vec<String>>(&self.root, "SupportedUriSchemes")
                    .is_some_and(|schemes| schemes.iter().any(|s| s.eq_ignore_ascii_case(scheme)))
            }),
            Command::GoTo(_) | Command::AddTrack { .. } | Command::RemoveTrack(_) => {
                root("HasTrackList")
            }
            Command::Stop | Command::ActivatePlaylist(_) => true,
        }
    }
}

pub struct Player<'a> {
    connection: &'a Connection,
    owner: String,
}

impl<'a> Player<'a> {
    pub fn resolve(connection: &'a Connection, name: &str) -> Result<Self> {
        Ok(Self {
            connection,
            owner: fdo::get_name_owner(connection, name)?,
        })
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    fn proxy(&self, interface: &str) -> Proxy<'_> {
        Proxy::new(self.connection, &self.owner, PATH, interface)
    }

    pub fn state(&self) -> Result<State> {
        let mut player = self.proxy(PLAYER).get_all_properties()?;
        let root = self.proxy(ROOT).get_all_properties()?;
        let metadata = player
            .remove("Metadata")
            .and_then(|v| Properties::from_value(v).ok())
            .unwrap_or_default();
        Ok(State {
            root,
            player,
            metadata,
        })
    }

    pub fn track_list(&self) -> Result<Properties> {
        self.proxy(TRACK_LIST).get_all_properties()
    }
    pub fn playlists(&self) -> Result<Properties> {
        self.proxy(PLAYLISTS).get_all_properties()
    }
    pub fn tracks_metadata(&self, ids: &[OwnedObjectPath]) -> Result<Vec<Properties>> {
        self.proxy(TRACK_LIST).call("GetTracksMetadata", &(ids,))
    }
    pub fn get_playlists(
        &self,
        index: u32,
        count: u32,
        order: &str,
        reverse: bool,
    ) -> Result<Vec<Playlist>> {
        self.proxy(PLAYLISTS)
            .call("GetPlaylists", &(index, count, order, reverse))
    }

    /// Low-level dispatch. The caller owns capability checks against its latest state.
    pub fn send(&self, command: &Command) -> Result<()> {
        let player = self.proxy(PLAYER);
        match command {
            Command::Raise => self.proxy(ROOT).call("Raise", &()),
            Command::Quit => self.proxy(ROOT).call("Quit", &()),
            Command::Fullscreen(v) => self.proxy(ROOT).set_property("Fullscreen", *v),
            Command::Previous => player.call("Previous", &()),
            Command::Next => player.call("Next", &()),
            Command::PlayPause => player.call("PlayPause", &()),
            Command::Play => player.call("Play", &()),
            Command::Pause => player.call("Pause", &()),
            Command::Stop => player.call("Stop", &()),
            Command::Seek(offset) => player.call("Seek", &(*offset,)),
            Command::SetPosition(id, pos) => player.call("SetPosition", &(id.clone(), *pos)),
            Command::OpenUri(uri) => player.call("OpenUri", &(uri.as_str(),)),
            Command::Volume(v) => player.set_property("Volume", *v),
            Command::Rate(v) => player.set_property("Rate", *v),
            Command::Shuffle(v) => player.set_property("Shuffle", *v),
            Command::Loop(mode) => player.set_property(
                "LoopStatus",
                match mode {
                    Loop::None => "None",
                    Loop::Track => "Track",
                    Loop::Playlist => "Playlist",
                },
            ),
            Command::AddTrack { uri, after, play } => {
                let id = match after {
                    Some(id) => id.clone(),
                    None => OwnedObjectPath::new(NO_TRACK)?,
                };
                self.proxy(TRACK_LIST)
                    .call("AddTrack", &(uri.as_str(), id, *play))
            }
            Command::RemoveTrack(id) => self.proxy(TRACK_LIST).call("RemoveTrack", &(id.clone(),)),
            Command::GoTo(id) => self.proxy(TRACK_LIST).call("GoTo", &(id.clone(),)),
            Command::ActivatePlaylist(id) => self
                .proxy(PLAYLISTS)
                .call("ActivatePlaylist", &(id.clone(),)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_are_conservative_and_track_scoped() {
        let mut state = State::default();
        let track = OwnedObjectPath::new("/current").unwrap();
        state
            .metadata
            .insert("mpris:trackid".into(), Value::ObjectPath(track.clone()));
        state
            .metadata
            .insert("mpris:length".into(), Value::Int64(10));
        state.player.insert("CanSeek".into(), Value::Bool(true));
        assert!(!state.allows(&Command::SetPosition(track.clone(), 1)));
        state.player.insert("CanControl".into(), Value::Bool(true));
        assert!(state.allows(&Command::SetPosition(track.clone(), 9)));
        for value in [-1, 10, i64::MAX] {
            assert!(!state.allows(&Command::SetPosition(track.clone(), value)));
        }
        assert!(!state.allows(&Command::SetPosition(
            OwnedObjectPath::new("/old").unwrap(),
            1
        )));
        state.metadata.insert(
            "mpris:trackid".into(),
            Value::ObjectPath(OwnedObjectPath::new(NO_TRACK).unwrap()),
        );
        assert_eq!(state.track(), None);
        state.player.insert("CanPlay".into(), Value::Bool(true));
        assert!(state.allows(&Command::Play));
        assert!(!state.allows(&Command::PlayPause));
        assert!(!state.allows(&Command::Shuffle(true)));
        assert!(!state.allows(&Command::Fullscreen(true)));
    }

    #[test]
    fn numeric_controls_respect_finite_ranges_and_amplification() {
        let state = State {
            player: Properties::from([
                ("CanControl".into(), Value::Bool(true)),
                ("Volume".into(), Value::Double(1.)),
                ("MinimumRate".into(), Value::Double(-1.)),
                ("MaximumRate".into(), Value::Double(2.)),
            ]),
            ..Default::default()
        };
        assert!(state.allows(&Command::Volume(1.25)));
        assert!(state.allows(&Command::Rate(-1.)));
        assert!(state.allows(&Command::Rate(2.)));
        for rate in [0., 2.1, f64::NAN, f64::INFINITY] {
            assert!(!state.allows(&Command::Rate(rate)));
        }
        for volume in [-1., f64::INFINITY, f64::NAN] {
            assert!(!state.allows(&Command::Volume(volume)));
        }
    }
}
