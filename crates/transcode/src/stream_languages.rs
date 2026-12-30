//! The languages a video file names for its sound streams (M6.421): a Matroska file's audio tracks (`LanguageBCP47`,
//! else `Language`), an MP4 / QuickTime file's sound tracks (`mdhd`), a transport stream's audio streams (the PMT's
//! ISO 639 language descriptor, M6.423: a `.m2ts` / `.mts` / `.ts`). A timeline made of the file gives each audio
//! track the language of its stream, so the disc names it (a DVD's audio stream attributes, a Blu-ray's stream
//! table) as the file did.
//!
//! M6.1416: a transport stream's are read from the programme map table at its head, not from its index, which reads all of
//! the file (1.8 seconds for a 30-minute recording, on the window's thread, each time a timeline was made of it).
//!
//! Matroska's `Language` is `eng` when a file does not say, and an MP4's `mdhd` is often left at its default too
//! (`und`, or `eng` from a QuickTime writer), so a file whose sound streams all name English, or none, is taken to
//! say nothing: only languages that tell the streams apart, or name something else, are kept.

use std::path::Path;

use craft_media::isobmff;
use craft_media::matroska::{Demuxer, OpenOptions, TrackKind};

/// The language codes `path` gives its sound streams, in the order of its sound streams (as `audio_stream_count`
/// counts them): ISO 639-2 or BCP 47 as the file has them (`jpn`, `en-US`). `None` for a stream the file names no
/// language for; empty when it names none, is not a Matroska or MP4 / QuickTime file, or lists its sound tracks
/// otherwise than the media reader does. Only the file's headers are read.
///
/// M6.1660: kept while the file stays as it is ([`crate::Answers::of_read`]): the window asks it of a video whenever it
/// tells what the video is (`asset.probe`) and makes a timeline of it, and each time read the file's headers (some 25
/// readings of a transport stream, on the window's thread).
#[must_use]
pub fn audio_stream_languages(path: &Path) -> Vec<Option<String>> {
    static KNOWN: crate::Answers<(), Vec<Option<String>>> = crate::Answers::new();
    KNOWN
        .of_read(path, (), || languages_now(path))
        .unwrap_or_default()
}

/// [`audio_stream_languages`] from the file; `None` when its first bytes cannot be read.
fn languages_now(path: &Path) -> Option<Vec<Option<String>>> {
    let mut head = [0u8; 8];
    let read = crate::read_trouble::open_file(path)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut head))
        .is_ok();
    if !read {
        return None;
    }
    let named = if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        matroska(path).unwrap_or_default()
    } else if matches!(
        head.get(4..),
        Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip")
    ) {
        mp4(path).unwrap_or_default()
    } else if crate::ts_probe::looks_like_ts(path) {
        // (From the index only where the head does not list the streams as the media reader does.)
        let count = crate::audio_stream_count(path);
        head_languages(path)
            .filter(|named| named.len() == count)
            .or_else(|| transport_stream(path))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let languages = telling(named);
    // The streams must be the ones the media reader lists, one for one.
    if languages.is_empty() || languages.len() != crate::audio_stream_count(path) {
        return Some(Vec::new());
    }
    Some(languages)
}

/// `named` with the languages that say nothing taken out: `und` and empty ones always, and English when every
/// stream is English (a file's default).
fn telling(named: Vec<String>) -> Vec<Option<String>> {
    let undetermined = |code: &str| code.is_empty() || code.eq_ignore_ascii_case("und");
    let english = |code: &str| {
        code.eq_ignore_ascii_case("eng")
            || code.eq_ignore_ascii_case("en")
            || code.to_ascii_lowercase().starts_with("en-")
    };
    let all_english = named
        .iter()
        .filter(|code| !undetermined(code))
        .all(|code| english(code));
    let languages: Vec<Option<String>> = named
        .into_iter()
        .map(|code| (!undetermined(&code) && !(all_english && english(&code))).then_some(code))
        .collect();
    if languages.iter().all(Option::is_none) {
        return Vec::new();
    }
    languages
}

fn matroska(path: &Path) -> Option<Vec<String>> {
    let source = crate::read_trouble::open_file(path).ok()?;
    let options = OpenOptions {
        index: false,
        verify_crc: false,
        index_limit: None,
    };
    let demuxer = Demuxer::with_options(source, options).ok()?;
    Some(
        demuxer
            .tracks()
            .iter()
            .filter(|track| track.kind == TrackKind::Audio)
            .map(|track| {
                track
                    .language_bcp47
                    .clone()
                    .filter(|tag| !tag.trim().is_empty())
                    .unwrap_or_else(|| track.language.clone())
            })
            .collect(),
    )
}

/// A transport stream's audio streams' languages, in the order the stream's index lists them (its programme's),
/// from the index DiscCraft keeps of the file (`crate::ts_index`). M6.1040: without those the media reader does not list
/// (with them, the languages of a file with DTS or Dolby TrueHD were none), then those DiscCraft lists ([`crate::listed`]).
/// M6.1477: remembered of the file, as an edit the window puts off cannot wait for an index gone since.
fn transport_stream(path: &Path) -> Option<Vec<String>> {
    /// The remembered fact: the codes, one for each stream.
    const FACT: &str = "index languages";
    if let Some(told) = crate::media_cache::fact(FACT, path) {
        return Some(match told.is_empty() {
            true => Vec::new(),
            false => told.split(',').map(str::to_owned).collect(),
        });
    }
    let named = languages_by_the_index(path)?;
    let is_code = |code: &String| {
        let mut letters = code.chars();
        letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '-')
    };
    // (One stream without a language is told as none, and is as good as none.)
    if named.iter().all(is_code) {
        crate::media_cache::remember(FACT, path, &named.join(","));
    }
    Some(named)
}

/// [`transport_stream`] by the index of `path`.
fn languages_by_the_index(path: &Path) -> Option<Vec<String>> {
    let (_, file) = crate::ts_index::opened(path)?;
    let language = |number: Option<usize>| file.streams.get(number?)?.language.clone();
    let order = crate::undecoded::in_order(path, &file).into_iter();
    Some(order.map(language).map(Option::unwrap_or_default).collect())
}

/// M6.1416: the languages the programme map table at the head of the transport stream `path` names for its sound streams
/// (ISO/IEC 13818-1 2.4.4.8, and 2.6.18 the ISO 639 language descriptor), in the order DiscCraft numbers them
/// (`crate::undecoded::in_order`): those the media reader lists (`crate::ts_sound_pids`), then the ones of its own
/// (`crate::undecoded::listed_sound`). Empty for a stream it names none for; `None` when the head has no table or lists no
/// sound.
fn head_languages(path: &Path) -> Option<Vec<String>> {
    let head = crate::ts_streams::head_of(path)?;
    let (_, streams) = crate::ts_streams::programme_map(&head)?;
    let order = crate::undecoded::head_order(path)?;
    if order.is_empty() {
        return None;
    }
    let language = |pid: u16| {
        let found = streams.iter().find(|(_, one, _)| *one == pid);
        found
            .and_then(|(_, _, descriptors)| iso_639(descriptors))
            .unwrap_or_default()
    };
    Some(order.into_iter().map(language).collect())
}

/// The language the first ISO 639 language descriptor among a stream's `descriptors` names (ISO/IEC 13818-1 2.6.18: tag
/// 10, then three letters and an audio type for each language); `None` when there is none, or it is not three letters.
fn iso_639(descriptors: &[u8]) -> Option<String> {
    /// The ISO 639 language descriptor's tag.
    const ISO_639: u8 = 0x0A;
    let mut at = 0usize;
    while let (Some(&tag), Some(&length)) =
        (descriptors.get(at), descriptors.get(at.checked_add(1)?))
    {
        let start = at.checked_add(2)?;
        let end = start.checked_add(usize::from(length))?;
        if tag == ISO_639 {
            let code = descriptors.get(start..end)?.get(..3)?;
            return code
                .iter()
                .all(u8::is_ascii_alphabetic)
                .then(|| code.iter().map(|&letter| char::from(letter)).collect());
        }
        at = end;
    }
    None
}

fn mp4(path: &Path) -> Option<Vec<String>> {
    let source = crate::read_trouble::open_file(path).ok()?;
    let file = isobmff::open(&source).ok()?;
    Some(
        file.tracks
            .iter()
            .filter(|track| track.kind == isobmff::TrackKind::Audio)
            .map(|track| track.language.clone())
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::telling;

    /// M6.1416: a transport stream's languages are read from the programme map table at its head, as its index has them,
    /// without reading all of the file to make the index (1.8 seconds for a 30-minute recording, on the window's thread,
    /// each time a timeline was made of it).
    #[test]
    fn a_transport_streams_languages_are_read_from_its_head() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            return;
        };
        let dir = disccraft_test_support::TempDir::new("ts-languages").unwrap();
        let path = dir.join("two.ts");
        let made = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi"])
            .args([
                "-i",
                "testsrc2=size=320x240:rate=25:duration=1",
                "-f",
                "lavfi",
            ])
            .args(["-i", "sine=sample_rate=48000:duration=1"])
            .args(["-map", "0:v", "-map", "1:a", "-map", "1:a"])
            .args(["-c:v", "mpeg2video", "-c:a", "ac3"])
            .args([
                "-metadata:s:a:0",
                "language=jpn",
                "-metadata:s:a:1",
                "language=fra",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success());
        let languages = super::audio_stream_languages(&path);
        assert_eq!(languages, [Some("jpn".to_owned()), Some("fra".to_owned())]);
        assert!(!crate::ts_index::is_made(&path), "the whole file was read");
        // As the index has them.
        assert_eq!(super::transport_stream(&path).map(telling), Some(languages));
    }

    fn named(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|code| (*code).to_owned()).collect()
    }

    /// M6.421: languages that tell streams apart are kept; a file's defaults are not.
    #[test]
    fn only_languages_a_file_meant_are_kept() {
        assert_eq!(
            telling(named(&["jpn", "eng"])),
            [Some("jpn".to_owned()), Some("eng".to_owned())]
        );
        assert_eq!(
            telling(named(&["jpn", "und"])),
            [Some("jpn".to_owned()), None]
        );
        assert!(
            telling(named(&["eng", "eng"])).is_empty(),
            "Matroska's default"
        );
        assert!(telling(named(&["eng"])).is_empty());
        assert!(telling(named(&["und", ""])).is_empty());
        assert_eq!(telling(named(&["fra"])), [Some("fra".to_owned())]);
        assert_eq!(
            telling(named(&["en-US", "ja-JP"])),
            [Some("en-US".to_owned()), Some("ja-JP".to_owned())]
        );
    }
}
