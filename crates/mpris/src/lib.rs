//! The system's media controls: MPRIS (`org.mpris.MediaPlayer2`) on the session bus (zbus), served on one
//! thread with async-io's poller beside it, its position read on request. Nothing ticks.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

/// Client callbacks, called on the bus thread.
pub trait Controls: Send + Sync + 'static {
    fn play(&self);
    fn pause(&self);
    fn toggle(&self);
    fn next(&self);
    fn previous(&self);
    /// Seeks the current song to `ms`.
    fn seek(&self, ms: i64);
    /// Hearts the song playing, or takes its heart away; controls that cannot star leave it.
    fn like(&self) {}
    fn now(&self) -> Now;
}

/// Playback state and current song.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Now {
    pub playing: bool,
    /// A song is loaded: paused rather than stopped.
    pub loaded: bool,
    /// Queue index; with `queue`, the track id.
    pub index: Option<usize>,
    /// The queue's revision: changes when the songs `index` counts in do.
    pub queue: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub length_ms: i64,
    pub position_ms: i64,
    pub starred: bool,
    /// Where the cover's file lies on disk, once read; MPRIS hands it out as `mpris:artUrl`.
    pub art_file: Option<PathBuf>,
}

/// What the system's controls show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Playing,
    Paused,
    Stopped,
}

impl Now {
    /// By the state alone: a song whose details are still on their way (another device's queue) plays.
    fn status(&self) -> Status {
        match (self.playing, self.loaded) {
            (true, _) => Status::Playing,
            (false, true) => Status::Paused,
            _ => Status::Stopped,
        }
    }
}

pub use bus::{Commands, Run};

mod bus {
    use std::collections::HashMap;
    use std::fmt::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::{mpsc, Arc};

    use futures_lite::future::block_on;
    use zbus::connection::Builder;
    use zbus::interface;
    use zbus::names::BusName;
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, Value};
    use zbus::Connection;

    use super::{Controls, Now, Status};

    const OBJECT: &str = "/org/mpris/MediaPlayer2";
    const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

    fn status(n: &Now) -> &'static str {
        match n.status() {
            Status::Playing => "Playing",
            Status::Paused => "Paused",
            Status::Stopped => "Stopped",
        }
    }

    fn track_path(n: &Now) -> OwnedObjectPath {
        let path = match n.index {
            Some(i) => format!("/org/nori/track/{}_{i}", n.queue),
            None => "/org/mpris/MediaPlayer2/TrackList/NoTrack".into(),
        };
        OwnedObjectPath::try_from(path).expect("a valid path")
    }

    fn metadata(n: &Now) -> HashMap<&'static str, Value<'static>> {
        let mut m = HashMap::from([("mpris:trackid", Value::from(track_path(n).into_inner()))]);
        if n.index.is_some() {
            m.insert("mpris:length", Value::from(n.length_ms * 1000));
            m.insert("xesam:title", Value::from(n.title.clone()));
            m.insert("xesam:artist", Value::from(vec![n.artist.clone()]));
            m.insert("xesam:album", Value::from(n.album.clone()));
            if let Some(file) = &n.art_file {
                m.insert("mpris:artUrl", Value::from(file_url(file)));
            }
        }
        m
    }

    /// `path` as a `file://` URL, its bytes outside the unreserved set percent-encoded.
    fn file_url(path: &Path) -> String {
        let mut url = String::from("file://");
        for &b in path.as_os_str().as_bytes() {
            if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
                url.push(b as char);
            } else {
                let _ = write!(url, "%{b:02X}");
            }
        }
        url
    }

    /// The bus name: one per process, `.instance<pid>` as the spec names a second instance, which is how
    /// Plasma ties a player to its window. Using the app id lets Flatpak grant the name without an
    /// explicit `--own-name` permission.
    fn bus_name_for(desktop_entry: &str, flatpak_id: Option<&str>, pid: u32) -> String {
        let name = Some(desktop_entry)
            .filter(|s| !s.is_empty())
            .or_else(|| flatpak_id.filter(|id| !id.is_empty()))
            .unwrap_or("nori");
        format!("org.mpris.MediaPlayer2.{name}.instance{pid}")
    }

    fn bus_name(desktop_entry: &str) -> String {
        let flatpak_id = std::env::var("FLATPAK_ID").ok();
        bus_name_for(desktop_entry, flatpak_id.as_deref(), std::process::id())
    }

    struct Root {
        /// The app's .desktop file, without `.desktop`: its name and icon in the desktop's controls.
        desktop_entry: String,
    }

    #[interface(name = "org.mpris.MediaPlayer2")]
    impl Root {
        fn raise(&self) {}
        fn quit(&self) {}
        #[zbus(property)]
        fn identity(&self) -> String {
            "nori".into()
        }
        #[zbus(property)]
        fn desktop_entry(&self) -> String {
            self.desktop_entry.clone()
        }
        #[zbus(property)]
        fn can_quit(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn can_raise(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn has_track_list(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn supported_uri_schemes(&self) -> Vec<String> {
            Vec::new()
        }
        #[zbus(property)]
        fn supported_mime_types(&self) -> Vec<String> {
            Vec::new()
        }
    }

    struct Player(Arc<dyn Controls>);

    #[interface(name = "org.mpris.MediaPlayer2.Player")]
    impl Player {
        fn play(&self) {
            self.0.play();
        }
        fn pause(&self) {
            self.0.pause();
        }
        fn play_pause(&self) {
            self.0.toggle();
        }
        fn stop(&self) {
            self.0.pause();
        }
        fn next(&self) {
            self.0.next();
        }
        fn previous(&self) {
            self.0.previous();
        }
        fn seek(&self, offset: i64) {
            let at = self.0.now().position_ms + offset / 1000;
            self.0.seek(at.max(0));
        }
        fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
            // Ignored for a stale track id.
            if track_id == *track_path(&self.0.now()) {
                self.0.seek(position / 1000);
            }
        }
        #[zbus(property)]
        fn playback_status(&self) -> String {
            status(&self.0.now()).into()
        }
        #[zbus(property)]
        fn metadata(&self) -> HashMap<&'static str, Value<'static>> {
            metadata(&self.0.now())
        }
        #[zbus(property(emits_changed_signal = "false"))]
        fn position(&self) -> i64 {
            self.0.now().position_ms * 1000
        }
        #[zbus(property)]
        fn rate(&self) -> f64 {
            1.0
        }
        #[zbus(property)]
        fn minimum_rate(&self) -> f64 {
            1.0
        }
        #[zbus(property)]
        fn maximum_rate(&self) -> f64 {
            1.0
        }
        #[zbus(property)]
        fn volume(&self) -> f64 {
            1.0
        }
        #[zbus(property)]
        fn can_go_next(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_go_previous(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_play(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_pause(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_seek(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_control(&self) -> bool {
            true
        }
    }

    /// The session bus. Its Unix socket is connected here: zbus would connect it on the `blocking` crate's
    /// pool, whose thread then stays and wakes twice a second.
    fn session() -> zbus::Result<Builder<'static>> {
        use std::os::linux::net::SocketAddrExt;
        use std::os::unix::net::{SocketAddr, UnixStream};
        use zbus::address::transport::{Transport, UnixSocket};

        let address = zbus::Address::session()?;
        let Transport::Unix(unix) = address.transport() else { return Builder::address(address) };
        let stream = match unix.path() {
            UnixSocket::File(path) => UnixStream::connect(path)?,
            UnixSocket::Abstract(name) => UnixStream::connect_addr(&SocketAddr::from_abstract_name(name.as_encoded_bytes())?)?,
            _ => return Builder::address(address),
        };
        Ok(Builder::async_io_unix_stream(stream))
    }

    /// `builder`'s connection, its executor run on a thread of its own named `name`, where its objects
    /// are called.
    fn running(builder: Builder<'static>, name: &str) -> Result<Connection, String> {
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                // futures-lite's block_on leaves the socket to async-io's thread, which sleeps in the
                // poller between messages; async-io's own block_on would have it nap in a backoff loop.
                block_on(async move {
                    let conn = match builder.build().await {
                        Ok(conn) => conn,
                        Err(e) => return drop(tx.send(Err(e.to_string()))),
                    };
                    let executor = conn.executor().clone();
                    let _ = tx.send(Ok(conn));
                    while !executor.is_empty() {
                        executor.tick().await;
                    }
                })
            })
            .map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?
    }

    /// What another app's `Run(plugin, command)` reaches.
    pub type Run = Box<dyn Fn(String, String) + Send + Sync>;

    struct Runner(Run);

    #[interface(name = "fm.nori.Commands")]
    impl Runner {
        fn run(&self, plugin: String, command: String) {
            (self.0)(plugin, command);
        }
    }

    const COMMANDS: &str = "/fm/nori/Commands";

    /// The session bus name for plugin commands: `<FLATPAK_ID>.Commands` inside Flatpak (owned
    /// automatically by the sandbox), else `fm.nori.Commands`.
    fn commands_bus_name_for(flatpak_id: Option<&str>) -> String {
        match flatpak_id.filter(|id| !id.is_empty()) {
            Some(id) => format!("{id}.Commands"),
            None => "fm.nori.Commands".into(),
        }
    }

    /// Plugins' commands other apps run: `fm.nori.Commands` (or `<FLATPAK_ID>.Commands` in Flatpak) on
    /// the session bus, `Run(plugin, command)` at `/fm/nori/Commands`. The name is let go when dropped.
    pub struct Commands {
        conn: Connection,
        name: String,
    }

    impl Commands {
        pub fn start(run: Run) -> Result<Commands, String> {
            Commands::on(session().map_err(|e| e.to_string())?, run, true)
        }

        fn on(builder: Builder<'static>, run: Run, named: bool) -> Result<Commands, String> {
            let builder = builder.internal_executor(false).serve_at(COMMANDS, Runner(run)).map_err(|e| e.to_string())?;
            let conn = running(builder, "nori-commands")?;
            let name = commands_bus_name_for(std::env::var("FLATPAK_ID").ok().as_deref());
            if named {
                block_on(conn.request_name(name.as_str())).map_err(|e| e.to_string())?;
            }
            Ok(Commands { conn, name })
        }
    }

    impl Drop for Commands {
        fn drop(&mut self) {
            let _ = block_on(self.conn.object_server().remove::<Runner, _>(COMMANDS));
            let _ = block_on(self.conn.release_name(self.name.as_str()));
        }
    }

    /// The objects on a connection whose executor runs on the "nori-mpris" thread, where the controls are called.
    pub struct Served {
        conn: Connection,
        controls: Arc<dyn Controls>,
    }

    impl Served {
        pub fn start(desktop_entry: &str, controls: Arc<dyn Controls>) -> Result<Served, String> {
            let served = Served::on(session().map_err(|e| e.to_string())?, desktop_entry, controls)?;
            block_on(served.conn.request_name(bus_name(desktop_entry))).map_err(|e| e.to_string())?;
            Ok(served)
        }

        fn on(builder: Builder<'static>, desktop_entry: &str, controls: Arc<dyn Controls>) -> Result<Served, String> {
            let builder = builder
                .internal_executor(false)
                .serve_at(OBJECT, Root { desktop_entry: desktop_entry.to_string() })
                .and_then(|b| b.serve_at(OBJECT, Player(controls.clone())))
                .map_err(|e| e.to_string())?;
            Ok(Served { conn: running(builder, "nori-mpris")?, controls })
        }

        pub fn changed(&self) {
            let n = self.controls.now();
            let changed = HashMap::from([("PlaybackStatus", Value::from(status(&n))), ("Metadata", Value::from(metadata(&n)))]);
            let body = (PLAYER, changed, Vec::<&str>::new());
            let _ = block_on(self.conn.emit_signal(None::<BusName>, OBJECT, "org.freedesktop.DBus.Properties", "PropertiesChanged", &body));
        }

        /// Emits Seeked with the position now, µs.
        pub fn seeked(&self) {
            let us = self.controls.now().position_ms * 1000;
            let _ = block_on(self.conn.emit_signal(None::<BusName>, OBJECT, PLAYER, "Seeked", &us));
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::unix::net::UnixStream;
        use std::sync::Mutex;

        use futures_lite::StreamExt;
        use zbus::message::Type;
        use zbus::zvariant::OwnedValue;
        use zbus::{Guid, Message, MessageStream};

        #[derive(Default)]
        struct Asked {
            now: Mutex<Now>,
            asked: Mutex<Vec<String>>,
        }

        impl Asked {
            fn ask(&self, what: String) {
                self.asked.lock().unwrap_or_else(|e| e.into_inner()).push(what);
            }
        }

        impl Controls for Asked {
            fn play(&self) {
                self.ask("play".into());
            }
            fn pause(&self) {
                self.ask("pause".into());
            }
            fn toggle(&self) {
                self.ask("toggle".into());
            }
            fn next(&self) {
                self.ask("next".into());
            }
            fn previous(&self) {
                self.ask("previous".into());
            }
            fn seek(&self, ms: i64) {
                self.ask(format!("seek {ms}"));
            }
            fn now(&self) -> Now {
                self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
            }
        }

        fn song() -> Now {
            Now { playing: true, loaded: true, index: Some(2), title: "T".into(), artist: "A".into(), album: "B".into(), length_ms: 200_000, position_ms: 30_000, ..Now::default() }
        }

        /// `controls` served over a socket pair, and the client on its other end.
        fn served(controls: Arc<Asked>) -> (Served, Connection) {
            let (server, client) = UnixStream::pair().unwrap();
            let guid = Guid::generate();
            let served = std::thread::spawn(move || Served::on(Builder::async_io_unix_stream(server).server(guid).unwrap().p2p(), "dev.nori.test", controls));
            let client = block_on(Builder::async_io_unix_stream(client).p2p().build()).unwrap();
            (served.join().unwrap().unwrap(), client)
        }

        fn call<B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType>(client: &Connection, interface: &str, method: &str, body: &B) -> zbus::Result<Message> {
            block_on(client.call_method(None::<BusName>, OBJECT, Some(interface), method, body))
        }

        fn get(client: &Connection, interface: &str, property: &str) -> OwnedValue {
            call(client, "org.freedesktop.DBus.Properties", "Get", &(interface, property)).unwrap().body().deserialize().unwrap()
        }

        fn metadata_of(value: OwnedValue) -> HashMap<String, OwnedValue> {
            value.try_into().unwrap()
        }

        fn path(p: &str) -> ObjectPath<'_> {
            ObjectPath::try_from(p).unwrap()
        }

        #[test]
        fn another_apps_command_reaches_its_plugin() {
            let (server, client) = UnixStream::pair().unwrap();
            let guid = Guid::generate();
            let ran = Arc::new(Mutex::new(Vec::new()));
            let into = ran.clone();
            let run: Run = Box::new(move |plugin, command| into.lock().unwrap_or_else(|e| e.into_inner()).push(format!("{plugin} {command}")));
            let served = std::thread::spawn(move || Commands::on(Builder::async_io_unix_stream(server).server(guid).unwrap().p2p(), run, false));
            let client = block_on(Builder::async_io_unix_stream(client).p2p().build()).unwrap();
            let _commands = served.join().unwrap().unwrap();
            block_on(client.call_method(None::<BusName>, COMMANDS, Some("fm.nori.Commands"), "Run", &("fm.nori.test", "ping"))).unwrap();
            assert_eq!(*ran.lock().unwrap_or_else(|e| e.into_inner()), ["fm.nori.test ping"]);
        }

        #[test]
        fn calls_reach_the_controls() {
            let asked = Arc::new(Asked { now: Mutex::new(song()), ..Asked::default() });
            let (_served, client) = served(asked.clone());
            for method in ["Play", "Pause", "PlayPause", "Stop", "Next", "Previous"] {
                call(&client, PLAYER, method, &()).unwrap();
            }
            call(&client, PLAYER, "Seek", &5_000_000i64).unwrap();
            call(&client, PLAYER, "Seek", &-60_000_000i64).unwrap();
            call(&client, PLAYER, "SetPosition", &(path("/org/nori/track/0_2"), 90_000_000i64)).unwrap();
            call(&client, PLAYER, "SetPosition", &(path("/org/nori/track/0_1"), 10_000_000i64)).unwrap();
            call(&client, "org.mpris.MediaPlayer2", "Raise", &()).unwrap();
            call(&client, "org.mpris.MediaPlayer2", "Quit", &()).unwrap();
            let asked = asked.asked.lock().unwrap_or_else(|e| e.into_inner()).clone();
            assert_eq!(asked, ["play", "pause", "toggle", "pause", "next", "previous", "seek 35000", "seek 0", "seek 90000"]);
        }

        #[test]
        fn a_replaced_queues_position_is_ignored() {
            let asked = Arc::new(Asked { now: Mutex::new(Now { queue: 5, ..song() }), ..Asked::default() });
            let (_served, client) = served(asked.clone());
            let track = || {
                let mut m = metadata_of(get(&client, PLAYER, "Metadata"));
                OwnedObjectPath::try_from(m.remove("mpris:trackid").unwrap()).unwrap()
            };
            let old = track();
            asked.now.lock().unwrap_or_else(|e| e.into_inner()).queue = 6;
            let new = track();
            call(&client, PLAYER, "SetPosition", &(old, 10_000_000i64)).unwrap();
            call(&client, PLAYER, "SetPosition", &(new, 90_000_000i64)).unwrap();
            assert_eq!(*asked.asked.lock().unwrap_or_else(|e| e.into_inner()), ["seek 90000"]);
        }

        #[test]
        fn properties_read_the_song_now() {
            let asked = Arc::new(Asked { now: Mutex::new(song()), ..Asked::default() });
            let (_served, client) = served(asked.clone());
            assert_eq!(String::try_from(get(&client, "org.mpris.MediaPlayer2", "Identity")).unwrap(), "nori");
            assert_eq!(String::try_from(get(&client, "org.mpris.MediaPlayer2", "DesktopEntry")).unwrap(), "dev.nori.test", "the desktop finds the app's name and icon by it");
            assert_eq!(i64::try_from(get(&client, PLAYER, "Position")).unwrap(), 30_000_000, "µs");
            let m = metadata_of(get(&client, PLAYER, "Metadata"));
            assert_eq!(ObjectPath::try_from(m["mpris:trackid"].clone()).unwrap().as_str(), "/org/nori/track/0_2");
            assert_eq!(i64::try_from(m["mpris:length"].clone()).unwrap(), 200_000_000);
            assert_eq!(String::try_from(m["xesam:title"].clone()).unwrap(), "T");
            assert_eq!(Vec::<String>::try_from(m["xesam:artist"].clone()).unwrap(), ["A"]);
            assert_eq!(String::try_from(m["xesam:album"].clone()).unwrap(), "B");
            for (playing, loaded, index, status) in [(true, true, Some(2), "Playing"), (false, true, Some(2), "Paused"), (false, false, None, "Stopped")] {
                *asked.now.lock().unwrap_or_else(|e| e.into_inner()) = Now { playing, loaded, index, ..song() };
                assert_eq!(String::try_from(get(&client, PLAYER, "PlaybackStatus")).unwrap(), status);
            }
            let m = metadata_of(get(&client, PLAYER, "Metadata"));
            assert_eq!(m.keys().collect::<Vec<_>>(), ["mpris:trackid"], "no song, no tags");
            assert_eq!(ObjectPath::try_from(m["mpris:trackid"].clone()).unwrap().as_str(), "/org/mpris/MediaPlayer2/TrackList/NoTrack");
        }

        #[test]
        fn changed_signals_status_and_metadata() {
            let asked = Arc::new(Asked { now: Mutex::new(Now { playing: false, ..song() }), ..Asked::default() });
            let (served, client) = served(asked);
            let mut stream = MessageStream::from(&client);
            served.changed();
            let signal = block_on(stream.find(|m| m.as_ref().is_ok_and(|m| m.message_type() == Type::Signal))).unwrap().unwrap();
            let header = signal.header();
            assert_eq!((header.path().unwrap().as_str(), header.member().unwrap().as_str()), (OBJECT, "PropertiesChanged"));
            let (interface, changed, invalidated): (String, HashMap<String, OwnedValue>, Vec<String>) = signal.body().deserialize().unwrap();
            assert_eq!((interface.as_str(), invalidated.len()), (PLAYER, 0));
            assert_eq!(String::try_from(changed["PlaybackStatus"].clone()).unwrap(), "Paused");
            let m = metadata_of(changed["Metadata"].clone());
            assert_eq!(String::try_from(m["xesam:title"].clone()).unwrap(), "T");
            assert_eq!(changed.len(), 2);
        }

        fn next_signal(stream: &mut MessageStream) -> Message {
            block_on(stream.find(|m| m.as_ref().is_ok_and(|m| m.message_type() == Type::Signal))).unwrap().unwrap()
        }

        /// `url`'s path with its percent escapes decoded.
        fn path_of(url: &str) -> std::path::PathBuf {
            let bytes = url.strip_prefix("file://").expect("a file URL").as_bytes();
            let (mut out, mut i) = (Vec::new(), 0);
            while i < bytes.len() {
                if bytes[i] == b'%' {
                    out.push(u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap(), 16).unwrap());
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            std::path::PathBuf::from(String::from_utf8(out).unwrap())
        }

        #[test]
        fn art_url_is_the_cover_file_and_follows_the_song() {
            let dir = nori_testdir::TempDir::new("mpris-art");
            let (first, second) = (dir.path().join("cover one%.jpg"), dir.path().join("two.png"));
            std::fs::write(&first, b"jpeg").unwrap();
            std::fs::write(&second, b"png").unwrap();
            let asked = Arc::new(Asked { now: Mutex::new(Now { art_file: Some(first.clone()), ..song() }), ..Asked::default() });
            let (served, client) = served(asked.clone());
            let url = String::try_from(metadata_of(get(&client, PLAYER, "Metadata"))["mpris:artUrl"].clone()).unwrap();
            assert!(!url.contains(' '), "{url}");
            assert_eq!(std::fs::read(path_of(&url)).unwrap(), b"jpeg");

            let mut stream = MessageStream::from(&client);
            *asked.now.lock().unwrap_or_else(|e| e.into_inner()) = Now { index: Some(3), art_file: Some(second), ..song() };
            served.changed();
            let (_, changed, _): (String, HashMap<String, OwnedValue>, Vec<String>) = next_signal(&mut stream).body().deserialize().unwrap();
            let url = String::try_from(metadata_of(changed["Metadata"].clone())["mpris:artUrl"].clone()).unwrap();
            assert_eq!(std::fs::read(path_of(&url)).unwrap(), b"png");

            *asked.now.lock().unwrap_or_else(|e| e.into_inner()) = Now { index: Some(4), ..song() };
            assert!(!metadata_of(get(&client, PLAYER, "Metadata")).contains_key("mpris:artUrl"), "a song whose cover is not read yet");
        }

        #[test]
        fn seeked_signals_each_jump_in_microseconds() {
            let asked = Arc::new(Asked { now: Mutex::new(song()), ..Asked::default() });
            let (served, client) = served(asked.clone());
            let mut stream = MessageStream::from(&client);
            served.seeked();
            asked.now.lock().unwrap_or_else(|e| e.into_inner()).position_ms = 0;
            served.changed();
            served.seeked();
            let mut seen = Vec::new();
            for _ in 0..3 {
                let signal = next_signal(&mut stream);
                let header = signal.header();
                let member = header.member().unwrap().to_string();
                let us = (member == "Seeked").then(|| signal.body().deserialize::<i64>().unwrap());
                assert_eq!(header.interface().unwrap().as_str(), if us.is_some() { PLAYER } else { "org.freedesktop.DBus.Properties" });
                seen.push((member, us));
            }
            let seeked = |us| ("Seeked".to_string(), Some(us));
            assert_eq!(seen, [seeked(30_000_000), ("PropertiesChanged".into(), None), seeked(0)]);
        }

        #[test]
        fn bus_name_uses_app_id_for_flatpak_and_desktop() {
            let cases = [
                ("com.norifm.nori", None, "org.mpris.MediaPlayer2.com.norifm.nori.instance42"),
                ("com.norifm.nori", Some("com.example.other"), "org.mpris.MediaPlayer2.com.norifm.nori.instance42"),
                ("", Some("com.norifm.nori"), "org.mpris.MediaPlayer2.com.norifm.nori.instance42"),
                ("", Some(""), "org.mpris.MediaPlayer2.nori.instance42"),
                ("", None, "org.mpris.MediaPlayer2.nori.instance42"),
            ];
            for (entry, flatpak, expected) in cases {
                let got = bus_name_for(entry, flatpak, 42);
                assert_eq!(got, expected);
                assert!(BusName::try_from(got.as_str()).is_ok(), "valid D-Bus name: {got}");
            }
            for (flatpak, expected) in [
                (None, "fm.nori.Commands"),
                (Some(""), "fm.nori.Commands"),
                (Some("com.norifm.nori"), "com.norifm.nori.Commands"),
            ] {
                let got = commands_bus_name_for(flatpak);
                assert_eq!(got, expected);
                assert!(BusName::try_from(got.as_str()).is_ok(), "valid D-Bus name: {got}");
            }
        }
    }
}

/// The controls of the session open now; nothing while none is.
#[derive(Default)]
struct Current(RwLock<Option<Arc<dyn Controls>>>);

impl Current {
    /// `f` on the session's controls. Called from the bus thread: a panic is dropped here, logged by the
    /// panic hook.
    fn with(&self, f: impl FnOnce(&dyn Controls)) {
        if let Some(c) = self.0.read().unwrap_or_else(|p| p.into_inner()).as_deref() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(c)));
        }
    }
}

impl Controls for Current {
    fn play(&self) {
        self.with(|c| c.play());
    }
    fn pause(&self) {
        self.with(|c| c.pause());
    }
    fn toggle(&self) {
        self.with(|c| c.toggle());
    }
    fn next(&self) {
        self.with(|c| c.next());
    }
    fn previous(&self) {
        self.with(|c| c.previous());
    }
    fn seek(&self, ms: i64) {
        self.with(|c| c.seek(ms));
    }
    fn like(&self) {
        self.with(|c| c.like());
    }
    fn now(&self) -> Now {
        let mut now = Now::default();
        self.with(|c| now = c.now());
        now
    }
}

/// The process's media controls: one bus name (`org.mpris.MediaPlayer2.<name>`), for whichever session is
/// open.
pub struct Mpris {
    current: Arc<Current>,
    served: bus::Served,
}

impl Mpris {
    /// `desktop_entry`: the app's .desktop file without `.desktop`, empty for one without (the terminal's).
    /// Errors without a session bus.
    pub fn start(desktop_entry: &str) -> Result<Mpris, String> {
        let current = Arc::new(Current::default());
        Ok(Mpris { served: bus::Served::start(desktop_entry, current.clone())?, current })
    }

    /// Media keys drive `controls` from now on; None while no session is open.
    pub fn serve(&self, controls: Option<Arc<dyn Controls>>) {
        *self.current.0.write().unwrap_or_else(|p| p.into_inner()) = controls;
        self.changed();
    }

    /// The song or the playback changed: emits PropertiesChanged for status and metadata.
    pub fn changed(&self) {
        self.served.changed();
    }

    /// The position jumped: emits Seeked.
    pub fn seeked(&self) {
        self.served.seeked();
    }
}

#[cfg(test)]
mod current_tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Presses(Mutex<u32>);

    impl Controls for Presses {
        fn play(&self) {
            *self.0.lock().unwrap() += 1;
        }
        fn pause(&self) {}
        fn toggle(&self) {}
        fn next(&self) {}
        fn previous(&self) {}
        fn seek(&self, _: i64) {}
        fn now(&self) -> Now {
            Now { playing: true, ..Now::default() }
        }
    }

    #[test]
    fn keys_reach_the_session_open_now() {
        let current = Current::default();
        current.play();
        assert!(!current.now().playing, "no session");
        let (old, new) = (Arc::new(Presses::default()), Arc::new(Presses::default()));
        *current.0.write().unwrap() = Some(old.clone());
        current.play();
        *current.0.write().unwrap() = Some(new.clone());
        current.play();
        current.play();
        assert_eq!((*old.0.lock().unwrap(), *new.0.lock().unwrap()), (1, 2));
        assert!(current.now().playing);
    }

    struct Broken;

    impl Controls for Broken {
        fn play(&self) {
            panic!("a client's bug");
        }
        fn pause(&self) {}
        fn toggle(&self) {}
        fn next(&self) {}
        fn previous(&self) {}
        fn seek(&self, _: i64) {}
        fn now(&self) -> Now {
            panic!("a client's bug");
        }
    }

    #[test]
    fn a_panic_in_the_session_stays_out_of_the_systems_callback() {
        let current = Current::default();
        *current.0.write().unwrap() = Some(Arc::new(Broken));
        current.play();
        assert_eq!(current.now(), Now::default());
    }

    #[test]
    fn a_song_whose_details_are_on_their_way_still_plays() {
        assert_eq!(Now { playing: true, index: None, ..Now::default() }.status(), Status::Playing);
        assert_eq!(Now { loaded: true, ..Now::default() }.status(), Status::Paused);
        assert_eq!(Now::default().status(), Status::Stopped);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use futures_lite::future::block_on;
    use zbus::names::BusName;

    #[derive(Default)]
    struct Asked(Mutex<Vec<String>>);

    impl Controls for Asked {
        fn play(&self) {}
        fn pause(&self) {}
        fn toggle(&self) {
            self.0.lock().unwrap().push("toggle".into());
        }
        fn next(&self) {}
        fn previous(&self) {}
        fn seek(&self, _: i64) {}
        fn now(&self) -> Now {
            Now { playing: true, loaded: true, index: Some(2), ..Now::default() }
        }
    }

    #[test]
    #[ignore = "needs a D-Bus session bus"]
    fn owns_its_name_on_the_session_bus() {
        let client = block_on(zbus::Connection::session()).unwrap();
        let asked = Arc::new(Asked::default());
        let m = Mpris::start("").unwrap();
        m.serve(Some(asked.clone()));
        let to = BusName::try_from(format!("org.mpris.MediaPlayer2.nori.instance{}", std::process::id())).unwrap();
        block_on(client.call_method(Some(to), "/org/mpris/MediaPlayer2", Some("org.mpris.MediaPlayer2.Player"), "PlayPause", &())).unwrap();
        assert_eq!(*asked.0.lock().unwrap(), ["toggle"]);
    }
}
