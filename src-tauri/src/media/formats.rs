//! Reads what yt-dlp found (`-J`) and picks what to offer. All of it is
//! untrusted. The fields are described at
//! https://github.com/yt-dlp/yt-dlp#output-template

use serde_json::Value;

use crate::downloads::{Choice, Found, GrabError, Offer};

/// `small` is this many lines or fewer.
const SMALL: u32 = 480;
const LONGEST_TITLE: usize = 1000;

/// A lookup and, for each offer in it, what to pass to `yt-dlp -f`.
#[derive(Debug)]
pub struct Looked {
    pub found: Found,
    selectors: Vec<String>,
}

impl Looked {
    /// The selector for a choice. A site that has dropped the smaller file
    /// gives its best one instead.
    pub fn selector(&self, choice: Choice) -> Result<&str, GrabError> {
        let position = |wanted| {
            let offers = &self.found.choices;
            offers.iter().position(|offer| offer.choice == wanted)
        };
        let at = match position(choice) {
            Some(at) => Some(at),
            None if choice == Choice::Small => position(Choice::Best),
            None => None,
        };
        at.and_then(|at| self.selectors.get(at))
            .map(String::as_str)
            .ok_or(GrabError::NoVideo)
    }
}

#[derive(Clone, Copy)]
struct Format<'a> {
    id: &'a str,
    picture: bool,
    sound: bool,
    /// Plays almost everywhere: H.264 picture, AAC sound, in MP4.
    plays: bool,
    side: Option<u32>,
    bytes: Option<u64>,
    /// yt-dlp lists formats from worst to best.
    rank: usize,
}

fn read(value: &Value, rank: usize) -> Option<Format<'_>> {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    let number = |key: &str| value.get(key).and_then(Value::as_f64);

    // It goes into `-f`, where other characters would change what it selects.
    let id = text("format_id").filter(|id| {
        id.len() <= 64
            && !id.starts_with('-')
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    })?;
    let ext = text("ext").unwrap_or_default();
    // Storyboards are sheets of still pictures.
    if ext == "mhtml" {
        return None;
    }
    let (video, audio) = (text("vcodec"), text("acodec"));
    let mp4 = ext == "mp4";
    let (picture, sound) = (video != Some("none"), audio != Some("none"));
    let h264 = video.is_some_and(|codec| codec.starts_with("avc") || codec.starts_with("h264"));
    let aac = audio.is_some_and(|codec| codec.starts_with("mp4a.40") || codec == "aac");
    let plays = match (video, audio) {
        // Facebook names no codecs for its whole MP4 files, which are H.264
        // and AAC (real run, yt-dlp 2026.12.12).
        (None, None) => mp4,
        _ => (!picture || (mp4 && h264)) && (!sound || aac),
    };
    let side = match (number("width"), number("height")) {
        (Some(width), Some(height)) => Some(width.min(height) as u32),
        (_, height) => height.map(|height| height as u32),
    };
    Some(Format {
        id,
        picture,
        sound,
        plays,
        side,
        bytes: number("filesize")
            .or_else(|| number("filesize_approx"))
            .map(|bytes| bytes as u64),
        rank,
    })
}

/// A picture, with the sound to join to it when it has none.
struct Pair<'a> {
    picture: Format<'a>,
    sound: Option<Format<'a>>,
}

impl Pair<'_> {
    fn plays(&self) -> bool {
        self.picture.plays && self.sound.is_none_or(|sound| sound.plays)
    }

    /// Bigger is better. One that needs no joining wins a tie.
    fn score(&self) -> (bool, u32, bool, usize) {
        let side = self.picture.side.unwrap_or(0);
        (self.plays(), side, self.sound.is_none(), self.picture.rank)
    }

    fn offer(&self, choice: Choice) -> (Offer, String) {
        let (id, bytes) = (self.picture.id, self.picture.bytes);
        let (selector, total_bytes) = match self.sound {
            Some(sound) => (
                format!("{id}+{}", sound.id),
                bytes.zip(sound.bytes).map(|(a, b)| a.saturating_add(b)),
            ),
            None => (id.to_string(), bytes),
        };
        let offer = Offer {
            choice,
            height: self.picture.side,
            total_bytes,
        };
        (offer, selector)
    }
}

fn offers(formats: &[Format]) -> Vec<(Offer, String)> {
    let audio = formats
        .iter()
        .filter(|format| format.sound && !format.picture)
        .max_by_key(|format| (format.plays, format.rank));
    let pairs: Vec<Pair> = formats
        .iter()
        .filter(|format| format.picture)
        .map(|picture| Pair {
            picture: *picture,
            sound: audio.copied().filter(|_| !picture.sound),
        })
        .collect();

    let mut offers = Vec::new();
    let Some(best) = pairs.iter().max_by_key(|pair| pair.score()) else {
        return offers;
    };
    offers.push(best.offer(Choice::Best));
    let small = pairs
        .iter()
        .filter(|pair| pair.plays() && pair.picture.side.is_some_and(|side| side <= SMALL))
        .max_by_key(|pair| pair.score());
    if let Some(small) = small.map(|pair| pair.offer(Choice::Small))
        && small.1 != offers[0].1
    {
        offers.push(small);
    }

    // M4A without converting: AAC on its own, or taken out of the smallest
    // video that has it, whose size is then not the size of the result.
    let alone = audio.filter(|audio| audio.plays);
    let inside = pairs
        .iter()
        .filter(|pair| pair.sound.is_none() && pair.picture.sound && pair.plays())
        .min_by_key(|pair| (pair.picture.side.unwrap_or(u32::MAX), pair.picture.rank));
    let sound = alone
        .map(|audio| (audio.id, audio.bytes))
        .or_else(|| inside.map(|pair| (pair.picture.id, None)));
    if let Some((id, total_bytes)) = sound {
        let offer = Offer {
            choice: Choice::Sound,
            height: None,
            total_bytes,
        };
        offers.push((offer, id.to_string()));
    }
    offers
}

/// `in_playlist` comes from the link: yt-dlp is told to take the one video.
pub fn parse(json: &[u8], in_playlist: bool) -> Result<Looked, GrabError> {
    let info: Value = serde_json::from_slice(json).map_err(|_| GrabError::VideoHelper)?;
    let text = |key: &str| info.get(key).and_then(Value::as_str);
    // A link that is only a playlist.
    if text("_type") == Some("playlist") {
        return Err(GrabError::NoVideo);
    }
    if matches!(text("live_status"), Some("is_live" | "is_upcoming")) {
        return Err(GrabError::LiveVideo);
    }
    // Some sites have one file and describe it at the top level.
    let list = match info.get("formats").and_then(Value::as_array) {
        Some(list) => list.as_slice(),
        None => std::slice::from_ref(&info),
    };
    let formats: Vec<Format> = list
        .iter()
        .enumerate()
        .filter_map(|(rank, value)| read(value, rank))
        .collect();
    let (choices, selectors): (Vec<_>, Vec<_>) = offers(&formats).into_iter().unzip();
    if choices.is_empty() {
        return Err(GrabError::NoVideo);
    }
    Ok(Looked {
        found: Found {
            title: text("title")
                .unwrap_or_default()
                .chars()
                .take(LONGEST_TITLE)
                .collect(),
            seconds: info
                .get("duration")
                .and_then(Value::as_f64)
                .map(|seconds| seconds.round() as u64),
            in_playlist,
            choices,
        },
        selectors,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Choice, GrabError, parse};

    fn looked(formats: Value) -> super::Looked {
        let info = json!({ "title": "t", "duration": 61.6, "formats": formats });
        parse(info.to_string().as_bytes(), false).unwrap()
    }

    fn summary(looked: &super::Looked) -> Vec<(Choice, Option<u32>, Option<u64>, &str)> {
        let offers = looked.found.choices.iter();
        offers
            .map(|o| {
                let selector = looked.selector(o.choice).unwrap();
                (o.choice, o.height, o.total_bytes, selector)
            })
            .collect()
    }

    // The three shapes below are cut down from real lookups with yt-dlp
    // 2026.12.12, except YouTube's, which follows its README.

    #[test]
    fn separate_picture_and_sound_are_joined() {
        let found = looked(json!([
            { "format_id": "sb0", "ext": "mhtml", "vcodec": "none", "acodec": "none" },
            { "format_id": "139", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.5", "filesize": 10 },
            { "format_id": "140", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2", "filesize": 20 },
            { "format_id": "251", "ext": "webm", "vcodec": "none", "acodec": "opus", "filesize": 30 },
            { "format_id": "18", "ext": "mp4", "vcodec": "avc1.42", "acodec": "mp4a.40.2", "width": 640, "height": 360, "filesize_approx": 50 },
            { "format_id": "135", "ext": "mp4", "vcodec": "avc1.4d", "acodec": "none", "width": 854, "height": 480, "filesize": 60 },
            { "format_id": "137", "ext": "mp4", "vcodec": "avc1.64", "acodec": "none", "width": 1920, "height": 1080, "filesize": 400 },
            { "format_id": "313", "ext": "webm", "vcodec": "vp9", "acodec": "none", "width": 3840, "height": 2160, "filesize": 900 },
        ]));
        assert_eq!(
            summary(&found),
            [
                (Choice::Best, Some(1080), Some(420), "137+140"),
                (Choice::Small, Some(480), Some(80), "135+140"),
                (Choice::Sound, None, Some(20), "140"),
            ]
        );
        assert_eq!(found.found.seconds, Some(62));
    }

    #[test]
    fn a_site_with_whole_files_only() {
        // TikTok: an upright video, its own names for H.264, and MP3 sound.
        let found = looked(json!([
            { "format_id": "audio", "ext": "mp3", "vcodec": "none", "acodec": "mp3" },
            { "format_id": "download", "ext": "mp4", "vcodec": "h264", "acodec": "aac" },
            { "format_id": "bytevc1_720p", "ext": "mp4", "vcodec": "h265", "acodec": "aac", "width": 720, "height": 1280, "filesize": 50 },
            { "format_id": "h264_720p", "ext": "mp4", "vcodec": "h264", "acodec": "aac", "width": 720, "height": 1280, "filesize": 80 },
        ]));
        assert_eq!(
            summary(&found),
            [
                (Choice::Best, Some(720), Some(80), "h264_720p"),
                (Choice::Sound, None, None, "h264_720p"),
            ]
        );
    }

    #[test]
    fn whole_files_without_codec_names() {
        // Facebook.
        let found = looked(json!([
            { "format_id": "1a", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.5" },
            { "format_id": "sd", "ext": "mp4" },
            { "format_id": "hd", "ext": "mp4" },
            { "format_id": "2v", "ext": "mp4", "vcodec": "vp09.00", "acodec": "none", "width": 1920, "height": 1080 },
        ]));
        assert_eq!(
            summary(&found),
            [
                (Choice::Best, None, None, "hd"),
                (Choice::Sound, None, None, "1a"),
            ]
        );
    }

    #[test]
    fn a_site_without_h264_still_gives_its_best() {
        let found = looked(json!([
            { "format_id": "251", "ext": "webm", "vcodec": "none", "acodec": "opus" },
            { "format_id": "247", "ext": "webm", "vcodec": "vp9", "acodec": "none", "width": 1280, "height": 720 },
        ]));
        assert_eq!(
            summary(&found),
            [(Choice::Best, Some(720), None, "247+251")]
        );
        assert_eq!(found.selector(Choice::Small), Ok("247+251"));
        assert_eq!(found.selector(Choice::Sound), Err(GrabError::NoVideo));
    }

    #[test]
    fn what_cannot_be_fetched_says_why() {
        let error = |info: Value| parse(info.to_string().as_bytes(), false).unwrap_err();
        assert_eq!(error(json!({ "_type": "playlist" })), GrabError::NoVideo);
        assert_eq!(
            error(json!({ "live_status": "is_live" })),
            GrabError::LiveVideo
        );
        assert_eq!(error(json!({ "formats": [] })), GrabError::NoVideo);
        // An id that would select something else is not used.
        let odd = json!({ "formats": [{ "format_id": "best/worst", "ext": "mp4" }] });
        assert_eq!(error(odd), GrabError::NoVideo);
        assert_eq!(parse(b"null x", false).unwrap_err(), GrabError::VideoHelper);
    }
}
