//! Coalesce signals into invalidations. Re-read authoritative state so
//! invalidated properties and changes arriving during discovery converge.
use crate::{PLAYER, PLAYLISTS, ROOT, TRACK_LIST};
use std::collections::HashSet;
use tessera_dbus::{Connection, MessageStream, Result, Value};

pub struct Monitor {
    names: MessageStream,
    events: MessageStream,
}

#[derive(Default)]
pub struct Changes {
    pub names: bool,
    pub players: HashSet<String>,
    pub collections: HashSet<String>,
}

impl Monitor {
    /// Install both rules before enumerating owners.
    pub fn subscribe(bus: &Connection) -> Result<Self> {
        let names = MessageStream::for_match_rule(
            bus,
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0namespace='org.mpris.MediaPlayer2'",
        )?;
        let events =
            MessageStream::for_match_rule(bus, "type='signal',path='/org/mpris/MediaPlayer2'")?;
        Ok(Self { names, events })
    }

    /// Cap each batch so even a busy player yields to commands.
    pub fn drain(&self) -> Result<Changes> {
        let mut changes = Changes::default();
        for _ in 0..256 {
            let Some(signal) = self.names.try_next()? else {
                break;
            };
            if signal.sender.as_deref() == Some("org.freedesktop.DBus") {
                changes.names = true;
            }
        }
        for _ in 0..256 {
            let Some(signal) = self.events.try_next()? else {
                break;
            };
            let Some(owner) = signal.sender else { continue };
            let interface = match (signal.interface.as_deref(), signal.member.as_deref()) {
                (Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged")) => {
                    signal.body.first().and_then(Value::as_str)
                }
                (Some(PLAYER), Some("Seeked")) => Some(PLAYER),
                (
                    Some(TRACK_LIST),
                    Some(
                        "TrackListReplaced"
                        | "TrackAdded"
                        | "TrackRemoved"
                        | "TrackMetadataChanged",
                    ),
                ) => Some(TRACK_LIST),
                (Some(PLAYLISTS), Some("PlaylistChanged")) => Some(PLAYLISTS),
                _ => None,
            };
            match interface {
                Some(ROOT | PLAYER) => {
                    changes.players.insert(owner);
                }
                Some(TRACK_LIST | PLAYLISTS) => {
                    changes.collections.insert(owner);
                }
                _ => {}
            }
        }
        Ok(changes)
    }
}
