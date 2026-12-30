//! M6.1433: the sound streams of a transport stream that come in after its pictures. A recording whose programme moves its
//! streams on the way (another programme map table, of another version, gives them other PIDs; ISO/IEC 13818-1 2.4.4.8) is read
//! as its first video stream, so its pictures end where the streams moved, and the reader counts the sound of the moved ones
//! as another stream. A timeline made of it had an audio track of that sound, silent all through its title. Encore CS6 makes
//! one track of such a file, and its title ends at the change too (docs/encore-behavior.md 9.111).
//!
//! Where a stream starts in the file says it, not its times: a recording's clock may start anew at the change.

use std::path::Path;

use craft_media::mpegts::{Codec, File, Kind};

/// Whether the sound stream `stream` of the file at `path` (numbered as `audio_stream_count` counts them) starts after the
/// last of its pictures: none of it is heard with them. Only a transport stream's can; where the table at its head lists every
/// sound stream the reader counts, none does (its index, which reads all of the file, is not looked at then). The answer is
/// remembered while the file stays as it is.
#[must_use]
pub fn starts_after_the_pictures(path: &Path, stream: usize) -> bool {
    static KNOWN: crate::Answers<(), Vec<usize>> = crate::Answers::new();
    KNOWN
        .of(path, (), || late_streams(path))
        .is_some_and(|late| late.contains(&stream))
}

/// The remembered fact of [`late_streams`], where it took the index: the streams' numbers.
const FACT: &str = "late sound";

/// The sound streams of `path` that start after its pictures, in order; `None` when its index cannot be had (now: a window that
/// does not wait for it asks again once it is made).
fn late_streams(path: &Path) -> Option<Vec<usize>> {
    if !crate::ts_probe::looks_like_ts(path) {
        return Some(Vec::new());
    }
    let count = crate::audio_stream_count(path);
    let listed = crate::undecoded::head_order(path);
    if count < 2 || listed.is_some_and(|listed| listed.len() >= count) {
        return Some(Vec::new());
    }
    let told = crate::media_cache::fact(FACT, path).and_then(|told| {
        let numbers = told.split(',').filter(|number| !number.is_empty());
        numbers
            .map(|number| number.parse().ok())
            .collect::<Option<Vec<usize>>>()
    });
    if told.is_some() {
        return told;
    }
    let late = late_by_the_index(path)?;
    let told: Vec<String> = late.iter().map(ToString::to_string).collect();
    crate::media_cache::remember(FACT, path, &told.join(","));
    Some(late)
}

/// [`late_streams`] by the index of `path`.
fn late_by_the_index(path: &Path) -> Option<Vec<usize>> {
    let (source, file) = crate::ts_index::opened(path)?;
    // (Where reading each begins: a stream's units are in the file's order.)
    let place = |stream: usize, unit: usize| crate::ts_clock::place(&source, &file, (stream, unit));
    let Some(last_picture) = video(&file).and_then(|video| {
        let units = file.streams.get(video)?.units.len();
        place(video, units.checked_sub(1)?)
    }) else {
        return Some(Vec::new());
    };
    let first_of = |number: Option<usize>| place(number?, 0);
    let order = crate::undecoded::in_order(path, &file)
        .into_iter()
        .enumerate();
    let late =
        order.filter(|(_, number)| first_of(*number).is_some_and(|first| first > last_picture));
    Some(late.map(|(stream, _)| stream).collect())
}

/// The video stream of `file` the reader shows (as `crate::leading` finds it).
pub(crate) fn video(file: &File) -> Option<usize> {
    file.find(Kind::Video, |codec| {
        matches!(codec, Codec::Mpeg2Video | Codec::H264)
    })
    .or_else(|| file.find(Kind::Video, |_| true))
}
