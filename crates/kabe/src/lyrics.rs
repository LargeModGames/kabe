//! The timed lyrics of the playing track, from LRCLIB (`lrclib.net`).

use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::media::{self, Media};

/// The names of the parts of a line of text that the lyrics fill.
pub const NAMES: [&str; 2] = ["line", "next"];

/// The lines of a song, each with the second at which it is sung, in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lyrics(Vec<(f32, String)>);

impl Lyrics {
    /// The lines of an LRC text such as `[01:02.50]words`. A line can have more than one
    /// time, and a line with no time is skipped.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut lines = Vec::new();
        for line in text.lines() {
            let mut rest = line.trim();
            let mut times = Vec::new();
            while let Some((time, after)) = rest
                .strip_prefix('[')
                .and_then(|inner| inner.split_once(']'))
            {
                let Some(seconds) = seconds(time) else {
                    break;
                };
                times.push(seconds);
                rest = after;
            }
            for time in times {
                lines.push((time, rest.trim().to_string()));
            }
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self(lines)
    }

    /// The line that is sung at `position`, and the line after it.
    #[must_use]
    pub fn at(&self, position: f32) -> (&str, &str) {
        let index = self.0.partition_point(|(time, _)| *time <= position);
        let line = |index: usize| self.0.get(index).map_or("", |(_, text)| text.as_str());
        (index.checked_sub(1).map_or("", line), line(index))
    }
}

/// The seconds of a time such as `01:02.50`.
fn seconds(time: &str) -> Option<f32> {
    let (minutes, seconds) = time.split_once(':')?;
    let minutes: u32 = minutes.parse().ok()?;
    let seconds: f32 = seconds.parse().ok()?;
    Some(minutes as f32 * 60.0 + seconds)
}

/// `text` has a part that the lyrics fill.
#[must_use]
pub fn wanted(text: &str) -> bool {
    NAMES
        .iter()
        .any(|name| text.contains(&format!("{{media.{name}}}")))
}

/// A track as LRCLIB knows it: its title and its artists.
type Track = (String, String);

/// The track whose lyrics were looked up last, and its lyrics if LRCLIB has synced ones.
static FOUND: Mutex<Option<(Track, Option<Arc<Lyrics>>)>> = Mutex::new(None);

/// Puts the line that is sung now and the next one into `media`. The first call starts the
/// loader, so a wallpaper that shows no lyrics asks LRCLIB nothing.
pub fn fill(media: &mut Media) {
    static START: Once = Once::new();
    START.call_once(|| {
        std::thread::spawn(load);
        // A still has one frame only, so give the first lyrics a moment to load.
        let limit = Instant::now() + Duration::from_millis(1500);
        while !media.title.is_empty()
            && FOUND.lock().is_ok_and(|found| found.is_none())
            && Instant::now() < limit
        {
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let found = FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(((title, artist), Some(lyrics))) = &*found else {
        return;
    };
    if *title != media.title || *artist != media.artist {
        return;
    }
    let (line, next) = lyrics.at(media.position);
    media.line = line.to_string();
    media.next = next.to_string();
}

/// A track that LRCLIB could not be asked about is asked again after this time.
const RETRY: Duration = Duration::from_secs(30);

/// Looks up the lyrics of each new track, for as long as the program runs.
fn load() {
    let mut failed: Option<(Track, Instant)> = None;
    loop {
        let media = media::now();
        let track = (media.title, media.artist);
        let known = FOUND
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|(found, _)| *found == track);
        let waits = failed
            .as_ref()
            .is_some_and(|(old, at)| *old == track && at.elapsed() < RETRY);
        if !track.0.is_empty() && !known && !waits {
            match ask(&track.0, &track.1, media.length) {
                Ok(lyrics) => {
                    let lyrics = lyrics.map(Arc::new);
                    *FOUND.lock().unwrap_or_else(PoisonError::into_inner) = Some((track, lyrics));
                    failed = None;
                }
                Err(()) => failed = Some((track, Instant::now())),
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// One record of LRCLIB.
#[derive(Debug, Deserialize)]
struct Record {
    #[serde(rename = "syncedLyrics")]
    synced: Option<String>,
    duration: Option<f32>,
}

/// An answer of LRCLIB is at most this large.
const ANSWER_BYTES: u64 = 4 << 20;

/// The synced lyrics of a track. `Ok(None)` says that LRCLIB has none, and the error says
/// that it could not be asked.
fn ask(title: &str, artist: &str, length: f32) -> Result<Option<Lyrics>, ()> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .user_agent(concat!("kabe/", env!("CARGO_PKG_VERSION")))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let read = |request: ureq::RequestBuilder<ureq::typestate::WithoutBody>| match request.call() {
        Ok(mut answer) => {
            let body = answer.body_mut().with_config().limit(ANSWER_BYTES);
            body.read_to_vec().map(Some).map_err(|_| ())
        }
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(_) => Err(()),
    };
    // LRCLIB keeps a track under its first artist, and a player joins all of them.
    let mut artists = vec![artist];
    if let Some((first, _)) = artist.split_once(", ") {
        artists.push(first);
    }
    for artist in &artists {
        let mut request = agent
            .get("https://lrclib.net/api/get")
            .query("track_name", title)
            .query("artist_name", *artist);
        if length > 0.0 {
            request = request.query("duration", (length.round() as u32).to_string());
        }
        let found = read(request)?.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        if let Some(lyrics) = found.and_then(|record| synced(record, length)) {
            return Ok(Some(lyrics));
        }
    }
    for artist in &artists {
        let request = agent
            .get("https://lrclib.net/api/search")
            .query("track_name", title)
            .query("artist_name", *artist);
        let records: Vec<Record> = read(request)?
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        if let Some(lyrics) = records
            .into_iter()
            .find_map(|record| synced(record, length))
        {
            return Ok(Some(lyrics));
        }
    }
    Ok(None)
}

/// The lyrics of `record` when it has synced ones for a track of about `length` seconds.
fn synced(record: Record, length: f32) -> Option<Lyrics> {
    let near = |duration: f32| length <= 0.0 || (duration - length).abs() <= 3.0;
    if !record.duration.is_none_or(near) {
        return None;
    }
    let lyrics = Lyrics::parse(&record.synced?);
    (!lyrics.0.is_empty()).then_some(lyrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_lrc_text_is_lines_in_the_order_of_their_times() {
        let lyrics = Lyrics::parse(
            "[ar:Someone]\n[00:12.50]First\r\n[00:20.00][01:00.00] Again \nno time\n[00:30.00]\n",
        );
        assert_eq!(
            lyrics.0,
            [
                (12.5, "First".to_string()),
                (20.0, "Again".to_string()),
                (30.0, String::new()),
                (60.0, "Again".to_string()),
            ]
        );
    }

    #[test]
    fn the_line_at_a_position_is_the_last_that_has_begun() {
        let lyrics = Lyrics::parse("[00:10.00]One\n[00:20.00]Two");
        assert_eq!(lyrics.at(0.0), ("", "One"));
        assert_eq!(lyrics.at(10.0), ("One", "Two"));
        assert_eq!(lyrics.at(25.0), ("Two", ""));
        assert_eq!(Lyrics::default().at(5.0), ("", ""));
    }

    #[test]
    fn a_record_counts_only_with_synced_lyrics_of_about_the_same_length() {
        let record = |synced: Option<&str>, duration| Record {
            synced: synced.map(str::to_string),
            duration,
        };
        let text = Some("[00:01.00]Hi");
        assert!(synced(record(text, Some(200.0)), 202.0).is_some());
        assert!(synced(record(text, Some(200.0)), 210.0).is_none());
        assert!(synced(record(text, None), 210.0).is_some());
        assert!(synced(record(text, Some(200.0)), 0.0).is_some());
        assert!(synced(record(None, Some(200.0)), 200.0).is_none());
        assert!(synced(record(Some("plain words"), Some(200.0)), 200.0).is_none());
    }

    #[test]
    fn a_line_wants_lyrics_only_for_their_parts() {
        assert!(wanted("{media.line}") && wanted("> {media.next}"));
        assert!(!wanted("{media.title} {media.length}"));
    }
}
