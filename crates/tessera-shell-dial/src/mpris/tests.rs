use super::*;
use tessera_dbus::{Message, ObjectHandler, ToValue, Value};
use tessera_test_support::dbus::PrivateBus;

fn dict(items: &[(&str, Value)]) -> Value {
    items
        .iter()
        .map(|(key, value)| (key.to_string(), Value::Variant(Box::new(value.clone()))))
        .collect::<api::Properties>()
        .to_value()
}

struct Service {
    playing: AtomicBool,
    position: std::sync::atomic::AtomicI64,
    calls: mpsc::Sender<Message>,
}

fn track() -> OwnedObjectPath {
    OwnedObjectPath::new("/track/7").unwrap()
}

impl ObjectHandler for Service {
    fn handle_method_call(
        &self,
        _: &Connection,
        msg: &Message,
    ) -> std::result::Result<Vec<Value>, (String, String)> {
        let metadata = dict(&[
            ("mpris:trackid", track().to_value()),
            ("mpris:length", 60_000_000i64.to_value()),
            ("xesam:title", "Moon".to_value()),
            ("xesam:artist", vec!["A", "B"].to_value()),
        ]);
        let ret = match msg.member.as_deref() {
            Some("GetAll") => match msg.body[0].as_str().unwrap() {
                api::PLAYER => dict(&[
                    (
                        "PlaybackStatus",
                        if self.playing.load(Ordering::Relaxed) {
                            "Playing"
                        } else {
                            "Paused"
                        }
                        .to_value(),
                    ),
                    ("Metadata", metadata),
                    ("Position", self.position.load(Ordering::Relaxed).to_value()),
                    ("CanControl", true.to_value()),
                    ("CanSeek", true.to_value()),
                    ("CanPlay", true.to_value()),
                    ("CanPause", true.to_value()),
                    ("Volume", 0.5f64.to_value()),
                ]),
                api::ROOT => dict(&[
                    ("Identity", "Demo".to_value()),
                    ("HasTrackList", true.to_value()),
                ]),
                api::TRACK_LIST => dict(&[("Tracks", vec![track()].to_value())]),
                api::PLAYLISTS => dict(&[
                    ("PlaylistCount", 1u32.to_value()),
                    ("Orderings", vec!["Alphabetical"].to_value()),
                ]),
                _ => {
                    return Err((
                        "org.freedesktop.DBus.Error.UnknownInterface".into(),
                        String::new(),
                    ));
                }
            },
            Some("GetTracksMetadata") => Value::Array("a{sv}".into(), vec![metadata]),
            Some("GetPlaylists") => vec![(track(), "Favorites", "")].to_value(),
            _ => {
                let _ = self.calls.send(msg.clone());
                return Ok(vec![]);
            }
        };
        Ok(vec![ret])
    }
}

fn wait(handle: &MediaHandle, condition: impl Fn(&MediaSnapshot) -> bool) -> MediaSnapshot {
    let start = Instant::now();
    loop {
        let snapshot = handle.snapshot();
        if condition(&snapshot) {
            return snapshot;
        }
        assert!(
            start.elapsed() < Duration::from_secs(4),
            "last snapshot: {snapshot:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn private_bus_lifecycle_controls_and_optional_collections() {
    let bus = PrivateBus::start().expect("dbus-daemon required");
    let connect = || {
        Connection::address(bus.address())
            .unwrap()
            .with_reply_timeout(Duration::from_secs(1))
    };
    let client = connect();
    let (calls, received) = mpsc::channel();
    let service = Arc::new(Service {
        playing: false.into(),
        position: 0.into(),
        calls,
    });
    let server = connect();
    server.register_object(api::PATH, service.clone());
    let name = "org.mpris.MediaPlayer2.demo.instance1";
    server.request_name(name).unwrap();
    let owner = server.unique_name().unwrap();
    let (commands, rx) = mpsc::sync_channel(32);
    let handle = MediaHandle {
        commands,
        snapshot: Arc::default(),
        visible: Arc::default(),
    };
    let worker = Worker {
        snapshot: handle.snapshot.clone(),
        commands: rx,
        visible: handle.visible.clone(),
        wake: || {},
    };
    let join = thread::spawn(move || worker.run(&client));
    let first = wait(&handle, |s| s.available);
    assert_eq!(first.owner, owner);
    assert_eq!(first.artist, "A, B");
    assert_eq!(first.length, Some(60_000_000));
    service.position.store(31_000_000, Ordering::Relaxed);
    server
        .emit_signal(None, api::PATH, api::PLAYER, "Seeked", &(31_000_000i64,))
        .unwrap();
    wait(&handle, |s| s.position == Some(31_000_000));
    service.playing.store(true, Ordering::Relaxed);
    server
        .emit_signal(
            None,
            api::PATH,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(
                api::PLAYER,
                dict(&[("PlaybackStatus", "Playing".to_value())]),
                Vec::<String>::new(),
            ),
        )
        .unwrap();
    wait(&handle, |s| s.playing);
    handle.request(&owner, Request::Expand);
    let expanded = wait(&handle, |s| s.expanded);
    assert_eq!(expanded.tracks.items, vec![(track(), "Moon".into())]);
    assert_eq!(
        expanded.playlists.items,
        vec![(track(), "Favorites".into())]
    );
    handle.request(
        &owner,
        Request::Control(MediaCommand::SetPosition(track(), 12)),
    );
    let msg = received.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(msg.member.as_deref(), Some("SetPosition"));
    assert_eq!(msg.body, vec![track().to_value(), Value::Int64(12)]);
    let other = connect();
    other.register_object(api::PATH, service);
    other
        .request_name("org.mpris.MediaPlayer2.demo.instance2")
        .unwrap();
    wait(&handle, |s| s.multiple);
    handle.request(&owner, Request::Cycle);
    wait(&handle, |s| s.pinned);
    handle.request(&owner, Request::Cycle);
    let second = wait(&handle, |s| s.owner != owner);
    assert_eq!(Some(second.owner.clone()), other.unique_name());
    handle.request(&owner, Request::Control(MediaCommand::Pause));
    handle.request(&second.owner, Request::Control(MediaCommand::Volume(0.3)));
    let msg = received.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(msg.member.as_deref(), Some("Set"));
    assert_eq!(msg.body[2], Value::Variant(Box::new(Value::Double(0.3))));
    drop(other);
    wait(&handle, |s| s.owner == owner && !s.pinned && !s.multiple);
    drop(server);
    wait(&handle, |s| !s.available);
    drop(handle);
    join.join().unwrap().unwrap();
}

#[test]
fn wire_methods_and_writable_properties_use_their_declared_interfaces() {
    use MediaCommand::*;
    let bus = PrivateBus::start().expect("dbus-daemon required");
    let server = Connection::address(bus.address()).unwrap();
    let client = Connection::address(bus.address())
        .unwrap()
        .with_reply_timeout(Duration::from_secs(1));
    let (calls, rx) = mpsc::channel();
    server.register_object(
        api::PATH,
        Arc::new(Service {
            playing: false.into(),
            position: 0.into(),
            calls,
        }),
    );
    let name = "org.mpris.MediaPlayer2.fixture";
    server.request_name(name).unwrap();
    let player = Player::resolve(&client, name).unwrap();
    let uri = "file:///example.ogg";
    for (cmd, interface, method, args) in [
        (Raise, api::ROOT, "Raise", vec![]),
        (Quit, api::ROOT, "Quit", vec![]),
        (Next, api::PLAYER, "Next", vec![]),
        (Previous, api::PLAYER, "Previous", vec![]),
        (Play, api::PLAYER, "Play", vec![]),
        (Pause, api::PLAYER, "Pause", vec![]),
        (PlayPause, api::PLAYER, "PlayPause", vec![]),
        (Stop, api::PLAYER, "Stop", vec![]),
        (Seek(-12), api::PLAYER, "Seek", vec![Value::Int64(-12)]),
        (
            OpenUri(uri.into()),
            api::PLAYER,
            "OpenUri",
            vec![uri.to_value()],
        ),
        (
            GoTo(track()),
            api::TRACK_LIST,
            "GoTo",
            vec![track().to_value()],
        ),
        (
            RemoveTrack(track()),
            api::TRACK_LIST,
            "RemoveTrack",
            vec![track().to_value()],
        ),
        (
            AddTrack {
                uri: uri.into(),
                after: None,
                play: true,
            },
            api::TRACK_LIST,
            "AddTrack",
            vec![
                uri.to_value(),
                OwnedObjectPath::new(api::NO_TRACK).unwrap().to_value(),
                Value::Bool(true),
            ],
        ),
        (
            ActivatePlaylist(track()),
            api::PLAYLISTS,
            "ActivatePlaylist",
            vec![track().to_value()],
        ),
    ] {
        player.send(&cmd).unwrap();
        let msg = rx.try_recv().unwrap();
        assert_eq!(msg.interface.as_deref(), Some(interface));
        assert_eq!(msg.member.as_deref(), Some(method));
        assert_eq!(msg.body, args);
    }
    for (cmd, interface, key, value) in [
        (Fullscreen(true), api::ROOT, "Fullscreen", Value::Bool(true)),
        (
            Loop(api::Loop::Playlist),
            api::PLAYER,
            "LoopStatus",
            "Playlist".to_value(),
        ),
        (Rate(1.5), api::PLAYER, "Rate", Value::Double(1.5)),
        (Shuffle(true), api::PLAYER, "Shuffle", Value::Bool(true)),
    ] {
        player.send(&cmd).unwrap();
        let msg = rx.try_recv().unwrap();
        assert_eq!(
            msg.interface.as_deref(),
            Some("org.freedesktop.DBus.Properties")
        );
        assert_eq!(msg.member.as_deref(), Some("Set"));
        assert_eq!(
            msg.body,
            vec![
                interface.to_value(),
                key.to_value(),
                Value::Variant(Box::new(value))
            ]
        );
    }
}
