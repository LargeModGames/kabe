//! The playing track of the system: what a media player says about itself.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::{Duration, Instant};

/// What a media player plays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Media {
    /// The title of the track. It is empty when no player has a track.
    pub title: String,
    /// The artists of the track, with a comma between two.
    pub artist: String,
    /// The album of the track.
    pub album: String,
    /// The player plays, and is not paused.
    pub playing: bool,
    /// How far the track is, in seconds.
    pub position: f32,
    /// How long the track is, in seconds. It is 0 when the player does not say.
    pub length: f32,
    /// The address of the cover of the track: a `file://` or an `https://` address. It is
    /// empty on Windows, where the cover comes from the media session itself.
    pub art: String,
    /// The line of the lyrics that is sung now. It is empty while kabe knows no lyrics.
    pub line: String,
    /// The line of the lyrics after [`Media::line`].
    pub next: String,
}

/// The cover of a track as pixels.
#[derive(Debug, PartialEq)]
pub struct Cover {
    /// The width and the height in pixels.
    pub size: [u32; 2],
    /// Four bytes for each pixel (red, green, blue, alpha), row by row from the top.
    pub pixels: Vec<u8>,
}

/// The names of the parts of a line of text that the playing track fills, as in
/// `{media.title}`.
pub const NAMES: [&str; 7] = [
    "title", "artist", "album", "position", "length", "line", "next",
];

/// The start of a part of a line of text that the playing track fills.
const PART: &str = "{media.";

impl Media {
    /// The `media` uniform: the position and the length in seconds, 1 while the player plays,
    /// and 1 while a player has a track.
    #[must_use]
    pub fn uniform(&self) -> [f32; 4] {
        let flag = |on: bool| f32::from(u8::from(on));
        [
            self.position,
            self.length,
            flag(self.playing),
            flag(!self.title.is_empty()),
        ]
    }

    fn value(&self, name: &str) -> Option<String> {
        let clock = |seconds: f32| {
            let seconds = seconds.max(0.0) as u32;
            format!("{}:{:02}", seconds / 60, seconds % 60)
        };
        Some(match name {
            "title" => self.title.clone(),
            "artist" => self.artist.clone(),
            "album" => self.album.clone(),
            "position" => clock(self.position),
            "length" => clock(self.length),
            "line" => self.line.clone(),
            "next" => self.next.clone(),
            _ => return None,
        })
    }

    /// `text` with each part such as `{media.title}` filled. The error is the name of a part
    /// that does not exist.
    pub fn fill<'a>(&self, text: &'a str) -> Result<String, &'a str> {
        let mut filled = String::new();
        let mut rest = text;
        while let Some((before, part)) = rest.split_once(PART) {
            let (name, after) = part.split_once('}').ok_or(part)?;
            filled.push_str(before);
            filled.push_str(&self.value(name).ok_or(name)?);
            rest = after;
        }
        filled.push_str(rest);
        Ok(filled)
    }
}

/// `text` has a part that the playing track fills.
#[must_use]
pub fn wanted(text: &str) -> bool {
    text.contains(PART)
}

/// What the reader saw last, and when.
static SEEN: Mutex<Option<(Media, Instant)>> = Mutex::new(None);

/// What plays at this moment. The first call starts the reader, so a wallpaper that shows no
/// track costs nothing.
#[must_use]
pub fn now() -> Media {
    static START: Once = Once::new();
    START.call_once(|| {
        #[cfg(any(target_os = "linux", windows))]
        {
            #[cfg(target_os = "linux")]
            std::thread::spawn(mpris::watch);
            #[cfg(windows)]
            std::thread::spawn(smtc::watch);
            // The first look takes a moment. A still has one frame only, so wait for it.
            let limit = Instant::now() + Duration::from_millis(500);
            while SEEN.lock().is_ok_and(|seen| seen.is_none()) && Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    });
    let seen = SEEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((media, at)) = &*seen else {
        return Media::default();
    };
    ahead(media, at.elapsed())
}

/// A wallpaper shows the cover, so the reader loads it.
static WANT_COVER: AtomicBool = AtomicBool::new(false);

/// The cover that the reader loaded last. The outer `None` says that it has loaded none yet.
static COVER: Mutex<Option<Option<Arc<Cover>>>> = Mutex::new(None);

/// The cover of the track that plays, when its player gives one and kabe could load it. The
/// first call makes the reader load covers, so a wallpaper that shows none loads none.
#[must_use]
pub fn cover() -> Option<Arc<Cover>> {
    static FIRST: Once = Once::new();
    WANT_COVER.store(true, Ordering::Relaxed);
    let _ = now();
    FIRST.call_once(|| {
        // A still has one frame only, so give the first cover a moment to load.
        #[cfg(any(target_os = "linux", windows))]
        {
            let limit = Instant::now() + Duration::from_millis(1500);
            while COVER.lock().is_ok_and(|cover| cover.is_none()) && Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    });
    let cover = COVER.lock().unwrap_or_else(PoisonError::into_inner);
    cover.clone().flatten()
}

/// `media` after `elapsed`: a track that plays moves on between two looks at the player.
fn ahead(media: &Media, elapsed: Duration) -> Media {
    let mut media = media.clone();
    if media.playing {
        media.position += elapsed.as_secs_f32();
        if media.length > 0.0 {
            media.position = media.position.min(media.length);
        }
    }
    media
}

/// A cover is at most this wide and this high. A larger one is made smaller.
const COVER_SIDE: u32 = 512;

/// A cover file is at most this large.
const COVER_BYTES: u64 = 16 << 20;

fn see(media: Media) {
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    *seen = Some((media, Instant::now()));
}

/// The cover in the bytes of a JPEG, PNG or WebP file.
fn decoded(bytes: &[u8]) -> Option<Cover> {
    let picture = image::load_from_memory(bytes).ok()?;
    let picture = picture.thumbnail(COVER_SIDE, COVER_SIDE).into_rgba8();
    Some(Cover {
        size: [picture.width(), picture.height()],
        pixels: picture.into_raw(),
    })
}

/// The reader of Linux: the players on the session bus (MPRIS).
#[cfg(target_os = "linux")]
mod mpris {
    use std::collections::HashMap;
    use std::time::Duration;

    use zbus::{Connection, OwnedVariant, Variant};

    use std::io::Read;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, PoisonError};

    use super::{COVER, COVER_BYTES, Cover, Media, WANT_COVER, decoded, see};

    const PLAYER: &str = "org.mpris.MediaPlayer2.";

    /// Looks at the players once a second, for as long as the program runs.
    pub fn watch() {
        // The address of the cover that is loaded, or that could not be loaded.
        let mut loaded = None;
        // The loader of the covers, started with the first cover. A download can take
        // seconds, and the track must not wait for it.
        let mut loader: Option<Sender<String>> = None;
        loop {
            if let Ok(connection) = zbus::block_on(Connection::session()) {
                while let Ok(media) = zbus::block_on(read(&connection)) {
                    let art = media.art.clone();
                    see(media);
                    if WANT_COVER.load(Ordering::Relaxed) && loaded.as_ref() != Some(&art) {
                        // The old cover stays on the screen while the new one loads.
                        let loader = loader.get_or_insert_with(|| {
                            let (send, receive) = mpsc::channel();
                            std::thread::spawn(move || {
                                covers(&receive, load, |cover| {
                                    let cover = cover.map(Arc::new);
                                    *COVER.lock().unwrap_or_else(PoisonError::into_inner) =
                                        Some(cover);
                                });
                            });
                            send
                        });
                        let _ = loader.send(art.clone());
                        loaded = Some(art);
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            // No session bus, or it went away.
            see(Media::default());
            std::thread::sleep(Duration::from_secs(5));
        }
    }

    /// Loads the cover of each address that comes, and stores it. A cover whose track has
    /// ended while it loaded is not stored: the newest address is loaded in its place.
    pub fn covers(
        addresses: &Receiver<String>,
        load: impl Fn(&str) -> Option<Cover>,
        mut store: impl FnMut(Option<Cover>),
    ) {
        let newest = |mut art| {
            while let Ok(newer) = addresses.try_recv() {
                art = newer;
            }
            art
        };
        while let Ok(mut art) = addresses.recv() {
            loop {
                art = newest(art);
                let cover = load(&art);
                match addresses.try_recv() {
                    Ok(newer) => art = newer,
                    Err(_) => {
                        store(cover);
                        break;
                    }
                }
            }
        }
    }

    /// The cover at `art`, an address of a file or of the web.
    fn load(art: &str) -> Option<Cover> {
        let bytes = match art.split_once("://")? {
            ("file", path) => {
                let mut bytes = Vec::new();
                let file = std::fs::File::open(unescaped(path)).ok()?;
                file.take(COVER_BYTES).read_to_end(&mut bytes).ok()?;
                bytes
            }
            ("http" | "https", _) => {
                let config = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(8)))
                    .build();
                let mut answer = ureq::Agent::new_with_config(config).get(art).call().ok()?;
                let body = answer.body_mut().with_config().limit(COVER_BYTES);
                body.read_to_vec().ok()?
            }
            _ => return None,
        };
        decoded(&bytes)
    }

    /// The path of a `file://` address: each `%41` is the byte that it names.
    pub fn unescaped(path: &str) -> std::path::PathBuf {
        use std::os::unix::ffi::OsStringExt;
        let mut bytes = Vec::new();
        let mut rest = path.as_bytes();
        while let [first, after @ ..] = rest {
            let hex = after.get(..2).and_then(|hex| std::str::from_utf8(hex).ok());
            match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                Some(byte) if *first == b'%' => {
                    bytes.push(byte);
                    rest = &after[2..];
                }
                _ => {
                    bytes.push(*first);
                    rest = after;
                }
            }
        }
        std::ffi::OsString::from_vec(bytes).into()
    }

    /// The player that plays, or else the first one that has a track.
    async fn read(connection: &Connection) -> zbus::Result<Media> {
        let bus = "org.freedesktop.DBus";
        let names = connection
            .call_method(
                Some(bus),
                "/org/freedesktop/DBus",
                Some(bus),
                "ListNames",
                &(),
            )
            .await?;
        let names: Vec<String> = names.body().deserialize()?;
        let mut paused = None;
        for name in names.iter().filter(|name| name.starts_with(PLAYER)) {
            let properties = connection.call_method(
                Some(name.as_str()),
                "/org/mpris/MediaPlayer2",
                Some("org.freedesktop.DBus.Properties"),
                "GetAll",
                &("org.mpris.MediaPlayer2.Player"),
            );
            // A player that goes away between the two calls is no error of the bus.
            let Ok(properties) = properties.await else {
                continue;
            };
            let Ok(properties) = properties.body().deserialize() else {
                continue;
            };
            let media = media(&properties);
            if media.playing {
                return Ok(media);
            }
            if paused.is_none() && !media.title.is_empty() {
                paused = Some(media);
            }
        }
        Ok(paused.unwrap_or_default())
    }

    /// What the properties of one player say.
    pub fn media(properties: &HashMap<String, OwnedVariant>) -> Media {
        let property = |name: &str| properties.get(name).map(|value| &**value);
        let tag = |name: &str| match property("Metadata").map(plain) {
            Some(Variant::Dict(tags)) => tags
                .iter()
                .find(|(key, _)| text(key) == name)
                .map(|(_, value)| value),
            _ => None,
        };
        // MPRIS counts in microseconds.
        let seconds = |value: Option<&Variant<'_>>| (value.map_or(0.0, number) / 1e6) as f32;
        Media {
            title: tag("xesam:title").map(text).unwrap_or_default(),
            artist: tag("xesam:artist").map(text).unwrap_or_default(),
            album: tag("xesam:album").map(text).unwrap_or_default(),
            playing: property("PlaybackStatus").map(text).as_deref() == Some("Playing"),
            position: seconds(property("Position")),
            length: seconds(tag("mpris:length")),
            art: tag("mpris:artUrl").map(text).unwrap_or_default(),
            ..Media::default()
        }
    }

    /// The value in a variant of a variant.
    fn plain<'a, 'v>(value: &'a Variant<'v>) -> &'a Variant<'v> {
        match value {
            Variant::Variant(inner) => plain(inner),
            value => value,
        }
    }

    /// A text, or the texts of a list with a comma between two.
    fn text(value: &Variant<'_>) -> String {
        match plain(value) {
            Variant::Str(text) => text.to_string(),
            Variant::Array(list) => list.iter().map(text).collect::<Vec<_>>().join(", "),
            _ => String::new(),
        }
    }

    fn number(value: &Variant<'_>) -> f64 {
        match *plain(value) {
            Variant::I64(number) => number as f64,
            Variant::U64(number) => number as f64,
            Variant::I32(number) => number.into(),
            Variant::U32(number) => number.into(),
            Variant::F64(number) => number,
            _ => 0.0,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_properties_of_a_player_are_a_track() {
            let tags: HashMap<&str, Variant<'_>> = HashMap::from([
                ("xesam:title", "Windowlicker".into()),
                ("xesam:artist", vec!["Aphex Twin", "Guest"].into()),
                ("xesam:album", "Windowlicker EP".into()),
                ("mpris:length", 366_000_000_i64.into()),
                ("mpris:artUrl", "file:///tmp/a%20b.png".into()),
            ]);
            let owned = |value: Variant<'_>| OwnedVariant::try_from(value).unwrap();
            let properties = HashMap::from([
                ("Metadata".to_string(), owned(tags.into())),
                ("PlaybackStatus".to_string(), owned("Playing".into())),
                ("Position".to_string(), owned(61_500_000_i64.into())),
            ]);
            let expected = Media {
                title: "Windowlicker".to_string(),
                artist: "Aphex Twin, Guest".to_string(),
                album: "Windowlicker EP".to_string(),
                playing: true,
                position: 61.5,
                length: 366.0,
                art: "file:///tmp/a%20b.png".to_string(),
                ..Media::default()
            };
            assert_eq!(media(&properties), expected);
            assert_eq!(media(&HashMap::new()), Media::default());
        }

        #[test]
        fn only_the_cover_of_the_newest_track_is_stored() {
            let (send, receive) = mpsc::channel();
            send.send("a".to_string()).unwrap();
            send.send("b".to_string()).unwrap();
            // "c" comes while "b" loads. The last sender goes when "c" loads, which ends it.
            let sender = std::cell::RefCell::new(Some(send));
            let loaded = std::cell::RefCell::new(Vec::new());
            let mut stored = Vec::new();
            let load = |art: &str| {
                loaded.borrow_mut().push(art.to_string());
                match art {
                    "b" => sender.borrow().as_ref()?.send("c".to_string()).ok()?,
                    _ => drop(sender.borrow_mut().take()),
                }
                let pixels = art.as_bytes().to_vec();
                Some(Cover {
                    size: [1, 1],
                    pixels,
                })
            };
            covers(&receive, load, |cover| stored.push(cover.unwrap().pixels));
            assert_eq!(*loaded.borrow(), ["b", "c"]);
            assert_eq!(stored, [b"c".to_vec()]);
        }

        #[test]
        fn the_path_of_a_file_address_has_its_real_letters() {
            let path = |text| unescaped(text).to_string_lossy().into_owned();
            assert_eq!(path("/tmp/a%20b%C3%A9.png"), "/tmp/a b\u{e9}.png");
            assert_eq!(path("/tmp/100%.png"), "/tmp/100%.png");
            assert_eq!(path("/tmp/%zz%4"), "/tmp/%zz%4");
        }
    }
}

/// The reader of Windows: the media sessions of the system, the players that the media
/// controls of Windows show.
#[cfg(windows)]
mod smtc {
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, PoisonError};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
    use windows::core::Result;

    use super::{COVER, COVER_BYTES, Cover, Media, WANT_COVER, ahead, decoded, see};

    /// Windows counts time in steps of 100 ns, from the year 1601.
    const STEPS_PER_SECOND: i64 = 10_000_000;

    /// The seconds from the start of 1601 to the start of 1970.
    const SECONDS_TO_1970: i64 = 11_644_473_600;

    /// Looks at the sessions once a second, for as long as the program runs.
    pub fn watch() {
        // The track whose cover is loaded, and if its session gave a cover then.
        let mut loaded = None;
        loop {
            if let Ok(manager) = Manager::RequestAsync().and_then(|request| request.join()) {
                while let Ok((media, thumbnail)) = read(&manager) {
                    let track = (
                        media.title.clone(),
                        media.artist.clone(),
                        media.album.clone(),
                        thumbnail.is_some(),
                    );
                    see(media);
                    if WANT_COVER.load(Ordering::Relaxed) && loaded.as_ref() != Some(&track) {
                        // The old cover stays on the screen while the new one loads.
                        let cover = thumbnail.and_then(|thumbnail| load(&thumbnail));
                        let cover = cover.map(Arc::new);
                        *COVER.lock().unwrap_or_else(PoisonError::into_inner) = Some(cover);
                        loaded = Some(track);
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            // No session manager, or it went away.
            see(Media::default());
            std::thread::sleep(Duration::from_secs(5));
        }
    }

    /// The session that plays, or else the first one that has a track, with its cover.
    fn read(manager: &Manager) -> Result<(Media, Option<IRandomAccessStreamReference>)> {
        let mut paused = None;
        for session in &manager.GetSessions()? {
            // A session that ends between two calls is no error of the manager.
            let Ok(found) = media(&session) else {
                continue;
            };
            if found.0.playing {
                return Ok(found);
            }
            if paused.is_none() && !found.0.title.is_empty() {
                paused = Some(found);
            }
        }
        Ok(paused.unwrap_or_default())
    }

    /// What one session plays, and its cover.
    fn media(session: &Session) -> Result<(Media, Option<IRandomAccessStreamReference>)> {
        let properties = session.TryGetMediaPropertiesAsync()?.join()?;
        let timeline = session.GetTimelineProperties()?;
        let start = timeline.StartTime()?.Duration;
        let seconds = |steps: i64| (steps - start) as f32 / STEPS_PER_SECOND as f32;
        let media = Media {
            title: properties.Title()?.to_string(),
            artist: properties.Artist()?.to_string(),
            album: properties.AlbumTitle()?.to_string(),
            playing: session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing,
            position: seconds(timeline.Position()?.Duration),
            length: seconds(timeline.EndTime()?.Duration).max(0.0),
            ..Media::default()
        };
        // The position is that of the moment when the player last said it.
        let updated = timeline.LastUpdatedTime()?.UniversalTime;
        let media = ahead(&media, since(updated, now()));
        Ok((media, properties.Thumbnail().ok()))
    }

    /// The time of Windows at this moment.
    fn now() -> i64 {
        let unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let steps = i64::try_from(unix.as_nanos() / 100).unwrap_or(i64::MAX);
        steps.saturating_add(SECONDS_TO_1970 * STEPS_PER_SECOND)
    }

    /// The time from `updated` to `now`, two times of Windows. A player that gives no time
    /// gives 0.
    pub fn since(updated: i64, now: i64) -> Duration {
        if updated <= 0 {
            return Duration::ZERO;
        }
        let steps = u64::try_from(now.saturating_sub(updated)).unwrap_or(0);
        Duration::from_nanos(steps.saturating_mul(100))
    }

    /// The cover in a thumbnail of a session.
    fn load(thumbnail: &IRandomAccessStreamReference) -> Option<Cover> {
        let stream = thumbnail.OpenReadAsync().ok()?.join().ok()?;
        let size = u32::try_from(stream.Size().ok()?.min(COVER_BYTES)).ok()?;
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        let read = reader.LoadAsync(size).ok()?.join().ok()?;
        let mut bytes = vec![0; read as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        decoded(&bytes)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_time_since_an_update_counts_from_the_player() {
            let second = STEPS_PER_SECOND;
            assert_eq!(since(5 * second, 7 * second), Duration::from_secs(2));
            assert_eq!(since(0, 7 * second), Duration::ZERO);
            assert_eq!(since(9 * second, 7 * second), Duration::ZERO);
            // 2026-01-01 in the time of Windows, as `DateTime` gives it.
            let year = 134_116_992_000_000_000;
            assert!(now() > year);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Media {
        Media {
            title: "100% {live}".to_string(),
            artist: "A, B".to_string(),
            album: "C".to_string(),
            playing: true,
            position: 61.5,
            length: 366.0,
            art: String::new(),
            line: "la la".to_string(),
            next: String::new(),
        }
    }

    #[test]
    fn a_line_takes_the_parts_of_the_track() {
        let track = track();
        assert_eq!(
            track.fill("{media.artist} / {media.title} {x}").unwrap(),
            "A, B / 100% {live} {x}"
        );
        assert_eq!(
            track.fill("{media.position} of {media.length}").unwrap(),
            "1:01 of 6:06"
        );
        assert_eq!(track.fill("> {media.line}{media.next}").unwrap(), "> la la");
        assert_eq!(track.fill("{media.nope}"), Err("nope"));
        assert_eq!(track.fill("{media.title"), Err("title"));
        assert!(wanted("a {media.title}") && !wanted("{title}"));
        for name in NAMES {
            assert!(track.value(name).is_some());
        }
    }

    #[test]
    fn a_playing_track_moves_on_to_its_end_and_a_paused_one_stands() {
        let mut track = track();
        assert_eq!(ahead(&track, Duration::from_secs(2)).position, 63.5);
        assert_eq!(ahead(&track, Duration::from_secs(900)).position, 366.0);
        assert_eq!(track.uniform(), [61.5, 366.0, 1.0, 1.0]);
        track.playing = false;
        assert_eq!(ahead(&track, Duration::from_secs(2)).position, 61.5);
        assert_eq!(Media::default().uniform(), [0.0; 4]);
    }
}
