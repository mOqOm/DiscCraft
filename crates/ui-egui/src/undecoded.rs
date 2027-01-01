//! The words for sound DiscCraft has no decoder for (M6.962): DTS, Dolby TrueHD and MLP. M6.1041: and for the subtitles of a
//! video that its timeline did not get.

use crate::i18n::{tl, tlf};
use disccraft_engine::UndecodedMessage;
use serde_json::Value;

/// A refusal in the window's language.
pub(crate) fn words(message: &UndecodedMessage) -> String {
    match message {
        UndecodedMessage::Undecoded { name, kind } => tlf!(
            "{name}: DiscCraft cannot decode {kind} sound",
            name = name,
            kind = kind
        ),
        UndecodedMessage::Mixed { name } => tlf!(
            "{name}: DTS sound goes on the disc as it is, so it cannot be on one track with other sound",
            name = name
        ),
    }
}

/// A command's error `message` for the status bar: in the window's language when it is about such sound.
pub(crate) fn error_words(message: &str) -> String {
    if let Some(message) = disccraft_engine::undecoded_message(message) {
        return words(&message);
    }
    // M6.1533: an edit the engine refused as it would make an error of the project check (the 100th chapter, a link to
    // a chapter that is not there): the check's own words. The status bar said the engine's English ("timeline.addChapter:
    // validation failed: tooManyChapters: timeline 2 has more than 99 chapters").
    if let Some((_, problems)) = message.split_once(": validation failed: ") {
        return tlf!(
            "Not done, as it would make an error: {problems}",
            problems = crate::check_window::refusal_words(problems)
        );
    }
    // M6.1062: a file the media reader could not open, which its error names by its whole path, twice.
    if let Some((path, _)) = message.split_once(": cannot be read as media") {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        return tlf!(
            "“{name}” cannot be read: it is damaged, of a kind DiscCraft does not know, or open in another program.",
            name = name
        );
    }
    if let Some((_, rest)) = message.split_once("io error at ")
        && let Some((path, reason)) = rest.split_once(": ")
    {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        return tlf!(
            "“{name}” cannot be opened: {reason}",
            name = name,
            reason = reason
        );
    }
    // M6.1439: work that ended in a panic (a thread of the window's, the player's, the check's): DiscCraft's own error, said
    // as a build says it. And Undo or Redo pressed with nothing to undo or redo.
    if message.starts_with("internal error") || message.ends_with(" stopped unexpectedly") {
        return internal_words().to_owned();
    }
    if let Some(words) = limit_words(message) {
        return words;
    }
    // M6.1712: the estimate after an edit, of a disc that leaves the video it converts too little room or none.
    if let Some(words) = crate::check_window::too_long_words(message) {
        return words;
    }
    match message {
        "nothing to undo" => tl!("Nothing to undo").to_owned(),
        "nothing to redo" => tl!("Nothing to redo").to_owned(),
        _ => message.to_owned(),
    }
}

/// M6.1543: a timeline's limits (a ninth audio track, a 33rd subtitle track, a 100th video clip) and **Replace Asset…** of
/// a file of another kind, in the window's language: the status bar said the engine's English, after "invalid project: "
/// for some of them, as if the project were damaged ("invalid project: a timeline holds at most 99 video clips").
fn limit_words(message: &str) -> Option<String> {
    use disccraft_project::{
        MAX_AUDIO_TRACKS, MAX_SLIDES, MAX_SOUNDS, MAX_SUBTITLE_TRACKS, MAX_TIMELINE_CLIPS,
    };
    let message = message.strip_prefix("invalid project: ").unwrap_or(message);
    if message == format!("a timeline holds at most {MAX_AUDIO_TRACKS} audio tracks") {
        return Some(tlf!(
            "A timeline holds at most {n} audio tracks.",
            n = MAX_AUDIO_TRACKS
        ));
    }
    if message == format!("a timeline holds at most {MAX_SUBTITLE_TRACKS} subtitle tracks") {
        return Some(tlf!(
            "A timeline holds at most {n} subtitle tracks.",
            n = MAX_SUBTITLE_TRACKS
        ));
    }
    if message == format!("a timeline holds at most {MAX_TIMELINE_CLIPS} video clips") {
        return Some(tlf!(
            "A timeline holds at most {n} video clips.",
            n = MAX_TIMELINE_CLIPS
        ));
    }
    // M6.1573: a slideshow's, of one slide or sound more, or of all that is chosen for a new one.
    if let Some(rest) =
        message.strip_prefix(&format!("a slideshow holds at most {MAX_SLIDES} slides"))
    {
        return Some(match chosen(rest) {
            Some(count) => tlf!(
                "A slideshow holds at most {n} slides, and {count} pictures are chosen. No slideshow was made.",
                n = MAX_SLIDES,
                count = count
            ),
            None => tlf!("A slideshow holds at most {n} slides.", n = MAX_SLIDES),
        });
    }
    if let Some(rest) =
        message.strip_prefix(&format!("a slideshow holds at most {MAX_SOUNDS} sounds"))
    {
        return Some(match chosen(rest) {
            Some(count) => tlf!(
                "A slideshow holds at most {n} sounds, and {count} are chosen. No slideshow was made.",
                n = MAX_SOUNDS,
                count = count
            ),
            None => tlf!("A slideshow holds at most {n} sounds.", n = MAX_SOUNDS),
        });
    }
    (message == "the new file must be the same kind of media").then(|| {
        tl!("The new file must be of the asset's kind: a video for a video, a sound for a sound, a picture for a picture.")
            .to_owned()
    })
}

/// How many are chosen, by the end of the engine's message (": 120 are chosen").
fn chosen(rest: &str) -> Option<&str> {
    rest.strip_prefix(": ")?.strip_suffix(" are chosen")
}

/// M6.1439: what is said of an error of DiscCraft's own (a panic caught, a thread that ended without an answer).
pub(crate) fn internal_words() -> &'static str {
    tl!(
        "DiscCraft met an error of its own. Please report it with the log files (Help ▸ Reveal Log Files…)."
    )
}

/// What to say of a command's `answer` about the sound of a video it put on a timeline: what was left out (M6.962;
/// M6.1531: the streams past a timeline's 8 audio tracks), and what goes on the disc as it is (M6.1040); about its
/// subtitles that were left out (M6.1041); and of a file that holds several programmes, that it does (M6.1151).
pub(crate) fn source_words(answer: &Value) -> Option<String> {
    let kinds = |name: &str| {
        let kinds = answer.get(name)?.as_array()?.iter();
        let kinds: Vec<&str> = kinds.filter_map(Value::as_str).collect();
        (!kinds.is_empty()).then(|| kinds.join(" / "))
    };
    let mut words: Vec<String> = Vec::new();
    let files = answer.get("programs").and_then(Value::as_array);
    for file in files.into_iter().flatten() {
        words.push(tlf!(
            "“{name}” holds {count} programs: the one with the largest picture is used",
            name = file.get("name").and_then(Value::as_str).unwrap_or_default(),
            count = file
                .get("count")
                .and_then(Value::as_u64)
                .unwrap_or_default()
        ));
    }
    if let Some(kinds) = kinds("soundLeftOut") {
        words.push(tlf!(
            "The video's {kinds} sound was left out: DiscCraft cannot decode it",
            kinds = kinds
        ));
    }
    if let Some(kinds) = kinds("soundAsItIs") {
        words.push(tlf!(
            "The video's {kinds} sound goes on the disc as it is; DiscCraft does not play it",
            kinds = kinds
        ));
    }
    if answer.get("soundNotJoined").is_some() {
        words.push(
            tl!("The clip's sound was left out: DTS and other sound cannot be on one track")
                .to_string(),
        );
    }
    // (Numbered as an audio track's Sound Stream menu numbers them: Stream 1 is the file's first.)
    let past = answer.get("soundStreamsLeftOut").and_then(Value::as_array);
    let past: Vec<String> = past
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .map(|stream| stream.saturating_add(1).to_string())
        .collect();
    if !past.is_empty() {
        words.push(tlf!(
            "Sound streams {streams} of the video left out: a timeline has at most 8 audio tracks",
            streams = past.join(", ")
        ));
    }
    words.extend(subtitle_words(answer));
    (!words.is_empty()).then(|| words.join(" / "))
}

/// What to say of the subtitle tracks of a video that its timeline did not get, by a command's `answer` (M6.1041), and of
/// the characters of the others that have no text (M6.1126). (The import of a Blu-ray names its streams itself, as text.)
pub(crate) fn subtitle_words(answer: &Value) -> Option<String> {
    let tracks = answer.get("subtitlesLeftOut").and_then(Value::as_array);
    let tracks = tracks.map_or(&[][..], Vec::as_slice);
    let of = |reason: &str| -> Vec<String> {
        let tracks = tracks.iter().filter(|track| {
            let why = track.get("why").and_then(Value::as_str);
            why == Some(reason)
        });
        tracks
            .filter_map(|track| {
                let format = track.get("format")?.as_str()?;
                let format = if format == "text" {
                    tl!("text")
                } else {
                    format
                };
                Some(match track.get("language").and_then(Value::as_str) {
                    Some(language) => format!("{format} ({language})"),
                    None => format.to_owned(),
                })
            })
            .collect()
    };
    let mut words = Vec::new();
    let unread = of("format");
    if !unread.is_empty() {
        words.push(tlf!(
            "Subtitles of the video left out: {tracks}. DiscCraft cannot read them",
            tracks = unread.join(", ")
        ));
    }
    let nothing = of("nothing");
    if !nothing.is_empty() {
        words.push(tlf!(
            "Subtitles of the video left out: {tracks}. They are empty or damaged",
            tracks = nothing.join(", ")
        ));
    }
    let past = of("full").len();
    if past > 0 {
        words.push(tlf!(
            "{n} subtitle tracks of the video left out: a timeline has at most 32",
            n = past
        ));
    }
    if let Some(unread) = answer.get("unreadCharacters").and_then(Value::as_u64) {
        words.push(tlf!(
            "Characters of the video's subtitles that have no text: {n}. Each is written as 〓",
            n = unread
        ));
    }
    (!words.is_empty()).then(|| words.join(" / "))
}

/// What to say where a DTS track is to be played.
pub(crate) fn not_heard_words() -> String {
    tl!("This track's DTS sound is not heard here: it goes on the disc as it is").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, set_current};

    const GONE: &str =
        "unsupported: probe D:\\b\\a.mov: io error at D:\\b\\a.mov: gone (os error 2)";
    const UNREADABLE: &str =
        "unsupported: probe D:\\b\\a.mov: decode error: D:\\b\\a.mov: cannot be read as media";

    #[test]
    fn the_words_are_in_the_windows_language() {
        let mixed = UndecodedMessage::Mixed {
            name: "a.dts".to_owned(),
        };
        let undecoded = UndecodedMessage::Undecoded {
            name: "a.thd".to_owned(),
            kind: "Dolby TrueHD".to_owned(),
        };
        let answer = serde_json::json!({ "soundLeftOut": ["DTS", "Dolby TrueHD"] });
        let as_it_is = serde_json::json!({ "soundAsItIs": ["DTS"], "soundNotJoined": true });
        let of_a_channel =
            serde_json::json!({ "asset": 1, "programs": [{ "name": "day.ts", "count": 3 }] });
        let track = |format: &str, why: &str| serde_json::json!({ "format": format, "language": "fra", "why": why });
        let subtitles = serde_json::json!({ "subtitlesLeftOut": [
            track("WebVTT", "format"), track("text", "nothing"), track("PGS", "full"), track("PGS", "full"),
        ] });
        let unread = serde_json::json!({ "unreadCharacters": 12 });
        let past_room = serde_json::json!({ "soundStreamsLeftOut": [8, 9] });
        let of_a_blu_ray = serde_json::json!({ "subtitlesLeftOut": ["PID 0x1200 (jpn)"] });
        assert_eq!(source_words(&of_a_blu_ray), None);
        for (language, is_ascii) in [(Language::Ja, false), (Language::En, true)] {
            set_current(language);
            for (text, named) in [
                (words(&mixed), "a.dts"),
                (words(&undecoded), "a.thd"),
                (source_words(&answer).unwrap_or_default(), "DTS / Dolby"),
                (source_words(&as_it_is).unwrap_or_default(), " / "),
                (
                    source_words(&of_a_channel)
                        .unwrap_or_default()
                        .replace(['“', '”'], ""),
                    "day.ts",
                ),
                (not_heard_words(), "DTS"),
                (error_words(UNREADABLE).replace(['“', '”'], ""), "a.mov"),
                (
                    error_words(GONE).replace(['“', '”'], ""),
                    "gone (os error 2)",
                ),
                (source_words(&subtitles).unwrap_or_default(), "WebVTT (fra)"),
                (source_words(&subtitles).unwrap_or_default(), "2 "),
                (
                    source_words(&unread).unwrap_or_default().replace('〓', ""),
                    "12",
                ),
                // M6.1531: the sound streams past a timeline's 8 audio tracks, as the Sound Stream menu numbers them.
                (source_words(&past_room).unwrap_or_default(), " 9, 10"),
                (source_words(&past_room).unwrap_or_default(), " 8 "),
            ] {
                assert!(
                    text.contains(named) && text.is_ascii() == is_ascii,
                    "{text}"
                );
            }
        }
        set_current(Language::En);
        assert_eq!(
            error_words("asset 3 does not exist"),
            "asset 3 does not exist"
        );
        // M6.1439: an error of DiscCraft's own, and Undo or Redo with nothing to do, in the window's language.
        set_current(Language::Ja);
        for message in [
            "internal error while writing files",
            "internal error while writing the PSD",
            "internal error while reading subtitles",
            "the check of the project stopped unexpectedly",
            "the player stopped unexpectedly",
        ] {
            assert_eq!(error_words(message), internal_words(), "{message}");
        }
        assert!(!internal_words().is_ascii());
        assert_eq!(error_words("nothing to undo"), tl!("Nothing to undo"));
        assert_eq!(error_words("nothing to redo"), tl!("Nothing to redo"));
        assert!(!error_words("nothing to undo").is_ascii());
        set_current(Language::En);
        assert_eq!(source_words(&serde_json::json!({ "timeline": 3 })), None);
    }

    /// M6.1543: a timeline's limits and Replace Asset… of a file of another kind are said in the window's language, as the
    /// engine refuses them (the status bar said its English, some after "invalid project: ").
    #[test]
    fn a_timelines_limits_are_told_in_the_windows_words() {
        let dir = disccraft_test_support::TempDir::new("limit-words").unwrap();
        let sound = dir.join("sound.wav");
        let samples: u32 = 4_800;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + samples * 2).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16_u32.to_le_bytes());
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(48_000_u32.to_le_bytes());
        bytes.extend(96_000_u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend((samples * 2).to_le_bytes());
        bytes.resize(bytes.len() + (samples * 2) as usize, 0);
        std::fs::write(&sound, bytes).unwrap();
        let srt = dir.join("words.srt");
        std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nOne\n").unwrap();
        let mut session = disccraft_engine::Session::new();
        let id = |made: Result<Value, String>, key: &str| {
            made.ok()
                .and_then(|made| made.get(key).and_then(Value::as_u64))
                .unwrap()
        };
        let timeline = id(
            session.execute("timeline.create", &serde_json::json!({})),
            "timeline",
        );
        let path = |path: &std::path::Path| serde_json::json!({ "path": path });
        let audio = id(session.execute("asset.import", &path(&sound)), "asset");
        let subtitles = id(session.execute("asset.import", &path(&srt)), "asset");
        let add = |session: &mut disccraft_engine::Session, command: &str, asset: u64| {
            let params = serde_json::json!({ "timeline": timeline, "asset": asset });
            session.execute(command, &params)
        };
        let mut refused = Vec::new();
        for (command, asset) in [
            ("timeline.addAudioTrack", audio),
            ("timeline.addSubtitleTrack", subtitles),
        ] {
            let error = (0..40)
                .find_map(|_| add(&mut session, command, asset).err())
                .unwrap();
            refused.push(error);
        }
        let replaced = serde_json::json!({ "asset": audio, "path": srt });
        refused.push(session.execute("asset.setPath", &replaced).unwrap_err());
        // (A 100th video clip, as the project refuses it.)
        refused.push("invalid project: a timeline holds at most 99 video clips".to_owned());
        // M6.1573: a new slideshow of more sounds than it holds, one sound more in a full one, and the same of slides (as
        // the engine's `a_new_slideshow_has_all_of_105_sounds` has them).
        refused.push("a slideshow holds at most 999 sounds: 1005 are chosen".to_owned());
        refused.push("invalid project: a slideshow holds at most 999 sounds".to_owned());
        refused.push("a slideshow holds at most 2000 slides: 2001 are chosen".to_owned());
        refused.push("invalid project: a slideshow holds at most 2000 slides".to_owned());
        set_current(Language::En);
        let said: Vec<String> = refused.iter().map(|error| error_words(error)).collect();
        assert_eq!(
            said,
            [
                "A timeline holds at most 8 audio tracks.",
                "A timeline holds at most 32 subtitle tracks.",
                "The new file must be of the asset's kind: a video for a video, a sound for a sound, a picture for a picture.",
                "A timeline holds at most 99 video clips.",
                "A slideshow holds at most 999 sounds, and 1005 are chosen. No slideshow was made.",
                "A slideshow holds at most 999 sounds.",
                "A slideshow holds at most 2000 slides, and 2001 pictures are chosen. No slideshow was made.",
                "A slideshow holds at most 2000 slides.",
            ],
            "{refused:?}"
        );
        set_current(Language::Ja);
        for (error, text) in refused.iter().map(|error| (error, error_words(error))) {
            assert!(
                !text.is_ascii() && !text.contains("invalid project"),
                "{error}: {text}"
            );
        }
        set_current(Language::En);
    }

    /// M6.1533: an edit the engine refuses as it would make an error of the project check (a link to a chapter the
    /// timeline does not have, the 100th chapter) is said in the Check Project window's words, in the window's
    /// language: the status bar said the engine's English ("timeline.addChapter: validation failed: tooManyChapters:
    /// timeline 2 has more than 99 chapters").
    #[test]
    fn an_edit_refused_is_told_in_the_checks_words() {
        let mut session = disccraft_engine::Session::new();
        let timeline = session
            .execute("timeline.create", &serde_json::json!({}))
            .ok()
            .and_then(|made| made.get("timeline").and_then(Value::as_u64))
            .unwrap();
        let target = serde_json::json!({ "timeline": timeline, "chapter": 5 });
        let refused = session
            .execute(
                "timeline.setEndAction",
                &serde_json::json!({ "timeline": timeline, "target": target }),
            )
            .unwrap_err();
        assert!(
            refused.contains(": validation failed: missingTarget: "),
            "{refused}"
        );
        let two = "timeline.addChapter: validation failed: tooManyChapters: timeline 2 has more than 99 \
                   chapters; someOtherCode: its words; and more";
        set_current(Language::En);
        assert_eq!(
            error_words(&refused),
            "Not done, as it would make an error: A link goes to an item that no longer exists."
        );
        assert_eq!(
            error_words(two),
            "Not done, as it would make an error: There are more than 99 chapters. its words; and more"
        );
        set_current(Language::Ja);
        for text in [error_words(&refused), error_words(two)] {
            assert!(
                !text.contains("validation failed")
                    && !text.contains("missingTarget")
                    && !text.contains("99 chapters")
                    && !text.is_ascii(),
                "{text}"
            );
        }
        set_current(Language::En);
    }
}
